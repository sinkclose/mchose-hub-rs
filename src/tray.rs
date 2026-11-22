use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use egui::ViewportCommand;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
const ITEM: &str = "org.kde.StatusNotifierItem";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const ICON_SIZES: [usize; 4] = [24, 32, 48, 64];

const MENU_OPEN: i32 = 1;
const MENU_SEPARATOR: i32 = 2;
const MENU_QUIT: i32 = 3;

type Pixmap = (i32, i32, Vec<u8>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BatteryStatus {
    pub model: Option<String>,
    pub percent: Option<u8>,
    pub charging: bool,
}

/// Link between the always-running background threads and the window, which
/// is destroyed when it is closed to the tray and created again on demand.
pub struct Shell {
    ctx: Mutex<Option<egui::Context>>,
    open_tx: Mutex<Sender<()>>,
    tray_ready: AtomicBool,
}

impl Shell {
    pub fn new() -> (Arc<Self>, Receiver<()>) {
        let (open_tx, open_rx) = mpsc::channel();
        let shell = Arc::new(Self {
            ctx: Mutex::new(None),
            open_tx: Mutex::new(open_tx),
            tray_ready: AtomicBool::new(false),
        });
        (shell, open_rx)
    }

    pub fn attach(&self, ctx: egui::Context) {
        *self.ctx.lock().unwrap() = Some(ctx);
    }

    pub fn detach(&self) {
        *self.ctx.lock().unwrap() = None;
    }

    pub fn repaint(&self) {
        if let Some(ctx) = &*self.ctx.lock().unwrap() {
            ctx.request_repaint();
        }
    }

    pub fn tray_ready(&self) -> bool {
        self.tray_ready.load(Ordering::Relaxed)
    }

    /// Raise the window if it exists, otherwise ask the main loop to create it.
    fn open(&self) {
        if let Some(ctx) = &*self.ctx.lock().unwrap() {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            ctx.request_repaint();
        } else {
            let _ = self.open_tx.lock().unwrap().send(());
        }
    }
}

struct Notifier {
    shell: Arc<Shell>,
    battery: BatteryStatus,
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Notifier {
    #[zbus(property)]
    fn category(&self) -> &str {
        "Hardware"
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        "mchose-hub-rs"
    }

    #[zbus(property)]
    fn title(&self) -> String {
        let model = self.battery.model.as_deref().unwrap_or("MCHOSE Hub");
        match self.battery.percent {
            Some(percent) => format!("{model} · {percent}%"),
            None => model.to_owned(),
        }
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'static> {
        ObjectPath::from_static_str_unchecked(MENU_PATH)
    }

    #[zbus(property)]
    fn icon_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<Pixmap> {
        ICON_SIZES
            .map(|size| digits_pixmap(&self.battery, size))
            .to_vec()
    }

    #[zbus(property)]
    fn tool_tip(&self) -> (String, Vec<Pixmap>, String, String) {
        let detail = match (self.battery.percent, self.battery.charging) {
            (Some(_), true) => "Батарея заряжается",
            (Some(_), false) => "Заряд батареи клавиатуры",
            (None, _) if self.battery.model.is_some() => "Заряд батареи недоступен",
            (None, _) => "Клавиатура не подключена",
        };
        (String::new(), Vec::new(), self.title(), crate::i18n::tr(detail).into_owned())
    }

    fn activate(&self, _x: i32, _y: i32) {
        self.shell.open();
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {
        self.shell.open();
    }

    fn context_menu(&self, _x: i32, _y: i32) {}

    fn scroll(&self, _delta: i32, _orientation: &str) {}
}

/// Minimal `com.canonical.dbusmenu` server: "Open" and "Quit" entries.
struct Menu {
    shell: Arc<Shell>,
}

type Props = HashMap<String, OwnedValue>;

fn owned<'a>(value: impl Into<Value<'a>>) -> OwnedValue {
    OwnedValue::try_from(value.into()).expect("plain values hold no file descriptors")
}

fn item_props(id: i32) -> Props {
    let mut props = Props::new();
    match id {
        0 => {
            props.insert("children-display".into(), owned("submenu"));
        }
        MENU_OPEN => {
            props.insert("label".into(), owned(crate::i18n::tr("Открыть MCHOSE Hub").into_owned()));
            props.insert("icon-name".into(), owned("input-keyboard"));
        }
        MENU_SEPARATOR => {
            props.insert("type".into(), owned("separator"));
        }
        MENU_QUIT => {
            props.insert("label".into(), owned(crate::i18n::tr("Закрыть").into_owned()));
            props.insert("icon-name".into(), owned("application-exit"));
        }
        _ => {}
    }
    props
}

fn filtered(mut props: Props, wanted: &[String]) -> Props {
    if !wanted.is_empty() {
        props.retain(|name, _| wanted.contains(name));
    }
    props
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    fn get_layout(
        &self,
        parent_id: i32,
        _recursion_depth: i32,
        property_names: Vec<String>,
    ) -> (u32, (i32, Props, Vec<OwnedValue>)) {
        let children = if parent_id == 0 {
            [MENU_OPEN, MENU_SEPARATOR, MENU_QUIT]
                .into_iter()
                .map(|id| {
                    owned(Value::new((
                        id,
                        filtered(item_props(id), &property_names),
                        Vec::<OwnedValue>::new(),
                    )))
                })
                .collect()
        } else {
            Vec::new()
        };
        (
            1,
            (
                parent_id,
                filtered(item_props(parent_id), &property_names),
                children,
            ),
        )
    }

    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        property_names: Vec<String>,
    ) -> Vec<(i32, Props)> {
        ids.into_iter()
            .map(|id| (id, filtered(item_props(id), &property_names)))
            .collect()
    }

    fn get_property(&self, id: i32, name: &str) -> zbus::fdo::Result<OwnedValue> {
        item_props(id)
            .remove(name)
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs(format!("нет свойства {name}")))
    }

    fn event(&self, id: i32, event_id: &str, _data: Value<'_>, _timestamp: u32) {
        if event_id != "clicked" {
            return;
        }
        match id {
            MENU_OPEN => self.shell.open(),
            MENU_QUIT => std::process::exit(0),
            _ => {}
        }
    }

    fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> {
        for (id, event_id, _, _) in events {
            self.event(id, &event_id, Value::from(0i32), 0);
        }
        Vec::new()
    }

    fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }
}

pub fn spawn(shell: Arc<Shell>) -> Sender<BatteryStatus> {
    let (tx, rx) = mpsc::channel();
    let _ = thread::Builder::new()
        .name("mchose-tray".into())
        .spawn(move || {
            if let Err(error) = run(shell, rx) {
                eprintln!("MCHOSE tray: {error}");
            }
        });
    tx
}

fn run(shell: Arc<Shell>, rx: Receiver<BatteryStatus>) -> zbus::Result<()> {
    let connection = Connection::session()?;
    let service = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
    connection.request_name(service.as_str())?;
    connection.object_server().at(
        MENU_PATH,
        Menu {
            shell: shell.clone(),
        },
    )?;
    connection.object_server().at(
        ITEM_PATH,
        Notifier {
            shell: shell.clone(),
            battery: BatteryStatus::default(),
        },
    )?;
    let item = connection
        .object_server()
        .interface::<_, Notifier>(ITEM_PATH)?;
    let dbus = zbus::blocking::fdo::DBusProxy::new(&connection)?;
    let watcher = Proxy::new(&connection, WATCHER, "/StatusNotifierWatcher", WATCHER)?;
    let name = zbus::names::BusName::try_from(WATCHER)?;
    let mut registered_with = None;

    loop {
        let owner = dbus.get_name_owner(name.clone()).ok();
        if owner != registered_with {
            registered_with = owner.filter(|_| {
                watcher
                    .call::<_, _, ()>("RegisterStatusNotifierItem", &(service.as_str(),))
                    .is_ok()
            });
            shell
                .tray_ready
                .store(registered_with.is_some(), Ordering::Relaxed);
        }
        let mut battery = match rx.recv_timeout(Duration::from_secs(4)) {
            Ok(battery) => battery,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        while let Ok(newer) = rx.try_recv() {
            battery = newer;
        }
        {
            let mut notifier = item.get_mut();
            if battery == notifier.battery {
                continue;
            }
            notifier.battery = battery;
        }
        for signal in ["NewIcon", "NewTitle", "NewToolTip"] {
            connection.emit_signal(None::<&str>, ITEM_PATH, ITEM, signal, &())?;
        }
    }
}

/// Digits-only tray badge: bold white numerals with a soft dark halo so they
/// stay readable on both light and dark panels.
fn digits_pixmap(battery: &BatteryStatus, size: usize) -> Pixmap {
    const DIGITS: [[u8; 7]; 11] = [
        [6, 9, 9, 9, 9, 9, 6],
        [2, 6, 2, 2, 2, 2, 7],
        [6, 9, 1, 2, 4, 8, 15],
        [14, 1, 1, 6, 1, 1, 14],
        [2, 6, 10, 10, 15, 2, 2],
        [15, 8, 8, 14, 1, 1, 14],
        [6, 8, 8, 14, 9, 9, 6],
        [15, 1, 2, 2, 4, 4, 4],
        [6, 9, 9, 6, 9, 9, 6],
        [6, 9, 9, 7, 1, 1, 6],
        [0, 0, 0, 15, 0, 0, 0],
    ];
    const SAMPLES: usize = 4;
    let glyphs: Vec<usize> = match battery.percent {
        Some(percent) => percent
            .to_string()
            .bytes()
            .map(|digit| usize::from(digit - b'0'))
            .collect(),
        None => vec![10],
    };
    let columns = (glyphs.len() * 5 - 1) as f32;
    let extent = size as f32;
    let scale = (extent * 0.96 / columns).min(extent * 0.9 / 7.0);
    let x0 = (extent - columns * scale) / 2.0;
    let y0 = (extent - 7.0 * scale) / 2.0;
    let inside = |x: f32, y: f32| {
        let (gx, gy) = ((x - x0) / scale, (y - y0) / scale);
        if gx < 0.0 || gy < 0.0 || gy >= 7.0 {
            return false;
        }
        let (column, row) = (gx as usize, gy as usize);
        let (index, within) = (column / 5, column % 5);
        within < 4
            && glyphs
                .get(index)
                .is_some_and(|glyph| DIGITS[*glyph][row] & (8 >> within) != 0)
    };
    let mut fill = vec![0.0f32; size * size];
    for py in 0..size {
        for px in 0..size {
            let mut hits = 0;
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let x = px as f32 + (sx as f32 + 0.5) / SAMPLES as f32;
                    let y = py as f32 + (sy as f32 + 0.5) / SAMPLES as f32;
                    hits += usize::from(inside(x, y));
                }
            }
            fill[py * size + px] = hits as f32 / (SAMPLES * SAMPLES) as f32;
        }
    }
    let radius = (size / 24).max(1) as isize;
    let ink = if battery.percent.is_some_and(|level| level <= 15) {
        [255.0, 138.0, 128.0]
    } else {
        [255.0, 255.0, 255.0]
    };
    let mut pixels = vec![0u8; size * size * 4];
    for py in 0..size {
        for px in 0..size {
            let mut halo = 0.0f32;
            for dy in -radius..=radius {
                for dx in -radius..=radius {
                    let (x, y) = (px as isize + dx, py as isize + dy);
                    if (0..size as isize).contains(&x) && (0..size as isize).contains(&y) {
                        halo = halo.max(fill[y as usize * size + x as usize]);
                    }
                }
            }
            let cover = fill[py * size + px];
            let halo = halo * 0.8;
            let alpha = cover + halo * (1.0 - cover);
            if alpha <= 0.0 {
                continue;
            }
            let offset = (py * size + px) * 4;
            pixels[offset] = (alpha * 255.0).round() as u8;
            for channel in 0..3 {
                pixels[offset + 1 + channel] = (ink[channel] * cover / alpha).round() as u8;
            }
        }
    }
    (size as i32, size as i32, pixels)
}
