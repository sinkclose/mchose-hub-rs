use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use egui::{
    self, Align, Align2, Color32, Frame, Layout, Margin, ScrollArea, TextureHandle, Ui, Vec2,
};

use crate::calibration::{Calibration, Restore, Stage, Tint, CHECK_COLOR};
use crate::catalog::{CatalogStatus, PresetKey};
use crate::color::{ColorCorrection, GAIN_RANGE, GAMMA_RANGE};
use crate::device::{
    by_effect_has_color, usb_revision_label, LightingChange, PerformanceSettings, PollingRate,
    SleepTimer, ZoneLight,
    BY_LIGHT_EFFECTS,
};
use crate::i18n;
use crate::permissions;
use crate::protocol::{Family, FrameLog};
use crate::theme::{
    self, Mode, Palette, Type, WindowClass, SPACE_12, SPACE_16, SPACE_24, SPACE_4, SPACE_8,
};
use crate::widgets::{self as m3, ButtonKind, CardVariant, Icon, SliderSize};
use crate::worker::{DeviceRow, Evt, Job, Snapshot, StatusDto};

const ZONES: [&str; 3] = ["main", "side", "side2"];
const ZONE_LABELS: [&str; 3] = ["Основная", "Боковая", "Боковая 2"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    Device,
    Lighting,
    Profiles,
    Diagnostics,
}

impl View {
    const ALL: [(Self, &'static str, Icon); 4] = [
        (Self::Device, "Устройство", Icon::Keyboard),
        (Self::Lighting, "Подсветка", Icon::Bulb),
        (Self::Profiles, "Профили", Icon::Layers),
        (Self::Diagnostics, "Диагностика", Icon::Activity),
    ];

    fn label(self) -> &'static str {
        Self::ALL.iter().find(|item| item.0 == self).unwrap().1
    }

    fn description(self) -> &'static str {
        match self {
            Self::Device => "Подключите клавиатуру, проверьте заряд и настройте производительность.",
            Self::Lighting => "Настройте эффекты подсветки и цвета отдельных клавиш. Изменения отправляются на клавиатуру только после применения.",
            Self::Profiles => "Сохраняйте настройки и переключайтесь между готовыми наборами.",
            Self::Diagnostics => "Проверьте доступ к клавиатуре, ответы устройства и журнал обмена HID.",
        }
    }
}

struct LightingForm {
    effect: u32,
    enabled: bool,
    brightness: u32,
    speed: u32,
    direction: u32,
    color_index: u32,
    color: [u8; 3],
    edited: bool,
}

impl From<&ZoneLight> for LightingForm {
    fn from(zone: &ZoneLight) -> Self {
        Self {
            effect: zone.effect,
            enabled: zone.enabled,
            brightness: zone.brightness,
            speed: zone.speed,
            direction: zone.direction,
            color_index: zone.color_index,
            color: parse_rgb(&zone.color).unwrap_or([255; 3]),
            edited: false,
        }
    }
}

struct Toast {
    message: String,
    error: bool,
    shown: Instant,
    expires: Instant,
}

pub struct App {
    tx: Sender<Job>,
    rx: Receiver<Evt>,
    status: Option<StatusDto>,
    device: Option<Box<Snapshot>>,
    catalog: Option<CatalogStatus>,
    lighting_form: HashMap<String, LightingForm>,
    performance_draft: PerformanceSettings,
    zone: Option<&'static str>,
    layer: u8,
    key_color: [u8; 3],
    key_colors: Vec<String>,
    selected_keys: BTreeSet<u32>,
    profile_names: BTreeMap<u8, String>,
    new_profile_name: String,
    log: Vec<FrameLog>,
    images: HashMap<String, Option<TextureHandle>>,
    g75_photo: Option<TextureHandle>,
    busy: bool,
    toast: Option<Toast>,
    view: View,
    mode: Mode,
    auto_attempt: Option<String>,
    catalog_attempted: bool,
    sync_pending: bool,
    lighting_pending: Option<&'static str>,
    advanced_open: bool,
    disclosure_closing: bool,
    correction: ColorCorrection,
    correction_open: bool,
    keys_requested: bool,
    calibration: Option<Calibration>,
    scrolled: bool,
}

impl App {
    pub fn new(ctx: &egui::Context, tx: Sender<Job>, rx: Receiver<Evt>) -> Self {
        let mode = if ctx.style().visuals.dark_mode {
            Mode::Dark
        } else {
            Mode::Light
        };
        theme::apply(ctx, mode);
        let mut app = Self::with_channels(ctx, mode, tx, rx);
        app.correction = ColorCorrection::load();
        app.send(Job::Scan);
        app
    }

    /// Prepare the app for a freshly created window: textures belong to the
    /// previous egui context and must be reloaded.
    pub fn attach(&mut self, ctx: &egui::Context) {
        theme::apply(ctx, self.mode);
        self.g75_photo = load_texture(ctx, "g75-pro", include_bytes!("../assets/g75-pro.png"));
        self.images.clear();
        let image = self
            .device
            .as_ref()
            .and_then(|device| device.model.images.first().cloned());
        if let Some(url) = image {
            self.request_image(&url);
        }
        self.scrolled = false;
    }

    /// Keep consuming worker events and auto-connecting while the window is
    /// closed to the tray.
    pub fn background(&mut self, ctx: &egui::Context) {
        self.receive(ctx);
        self.auto_connect();
    }

    fn with_channels(ctx: &egui::Context, mode: Mode, tx: Sender<Job>, rx: Receiver<Evt>) -> Self {
        Self {
            tx,
            rx,
            status: None,
            device: None,
            catalog: None,
            lighting_form: HashMap::new(),
            performance_draft: PerformanceSettings::default(),
            zone: None,
            layer: 0,
            key_color: [137, 214, 197],
            key_colors: Vec::new(),
            selected_keys: BTreeSet::new(),
            profile_names: BTreeMap::new(),
            new_profile_name: String::new(),
            log: Vec::new(),
            images: HashMap::new(),
            g75_photo: load_texture(ctx, "g75-pro", include_bytes!("../assets/g75-pro.png")),
            busy: false,
            toast: None,
            view: View::Device,
            mode,
            auto_attempt: None,
            catalog_attempted: false,
            sync_pending: false,
            lighting_pending: None,
            advanced_open: false,
            disclosure_closing: false,
            correction: ColorCorrection::default(),
            correction_open: false,
            keys_requested: false,
            calibration: None,
            scrolled: false,
        }
    }

    fn send(&mut self, job: Job) -> bool {
        if self.tx.send(job).is_ok() {
            true
        } else {
            self.busy = false;
            self.notify("Рабочий поток недоступен".into(), true);
            false
        }
    }

    fn start(&mut self, job: Job) {
        if !self.busy && self.send(job) {
            self.busy = true;
        }
    }

    fn idle(&self) -> bool {
        !self.busy
    }

    fn notify(&mut self, message: String, error: bool) {
        self.toast = Some(Toast {
            message,
            error,
            shown: Instant::now(),
            expires: Instant::now() + Duration::from_secs(if error { 10 } else { 5 }),
        });
    }

    fn sync(&mut self) {
        if !self.sync_pending && self.device.is_some() && self.send(Job::Sync) {
            self.sync_pending = true;
        }
    }

    fn reset_device_forms(&mut self) {
        self.lighting_form.clear();
        self.lighting_pending = None;
        self.performance_draft = PerformanceSettings::default();
        self.advanced_open = false;
        self.zone = None;
        self.layer = 0;
        self.key_colors.clear();
        self.selected_keys.clear();
        self.profile_names.clear();
        self.new_profile_name.clear();
        self.calibration = None;
        self.keys_requested = false;
    }

    fn update_lighting(&mut self, zones: &[ZoneLight]) {
        for zone in zones {
            let form = self
                .lighting_form
                .entry(zone.zone.clone())
                .or_insert_with(|| zone.into());
            if !form.edited {
                *form = zone.into();
            }
        }
        if self.zone.is_none() {
            self.zone = ZONES
                .into_iter()
                .find(|zone| self.lighting_form.contains_key(*zone));
        }
    }

    fn request_image(&mut self, url: &str) {
        if !self.images.contains_key(url) && self.send(Job::LoadImage(url.to_owned())) {
            self.images.insert(url.to_owned(), None);
        }
    }

    fn uncorrect(&self, color: &str) -> String {
        parse_rgb(color).map_or_else(|| color.to_owned(), |rgb| hex_rgb(self.correction.invert(rgb)))
    }

    fn uncorrect_zones(&self, zones: &mut [ZoneLight]) {
        for zone in zones {
            zone.color = self.uncorrect(&zone.color);
        }
    }

    fn update_device(&mut self, mut snapshot: Box<Snapshot>) {
        self.uncorrect_zones(&mut snapshot.lighting);
        let context_changed = self.device.as_ref().is_none_or(|old| {
            old.identity.path != snapshot.identity.path
                || old.identity.vid != snapshot.identity.vid
                || old.identity.pid != snapshot.identity.pid
                || old.active != snapshot.active
        });
        if context_changed {
            self.reset_device_forms();
        } else if self
            .device
            .as_ref()
            .is_some_and(|old| old.preset_key != snapshot.preset_key)
        {
            self.layer = 0;
            self.key_colors.clear();
            self.keys_requested = false;
            self.selected_keys.clear();
        }
        if snapshot.by_profiles.as_ref().is_some_and(|names| {
            names
                .iter()
                .any(|name| name == self.new_profile_name.trim())
        }) {
            self.new_profile_name.clear();
        }
        self.update_lighting(&snapshot.lighting);
        if let Some(url) = snapshot.model.images.first() {
            self.request_image(url);
        }
        self.device = Some(snapshot);
    }

    fn receive(&mut self, ctx: &egui::Context) {
        loop {
            match self.rx.try_recv() {
                Ok(Evt::Status(status)) => {
                    self.catalog = status.catalog.clone();
                    self.status = Some(status);
                }
                Ok(Evt::Device(device)) => self.update_device(device),
                Ok(Evt::Disconnected) => {
                    self.device = None;
                    self.auto_attempt = None;
                    self.reset_device_forms();
                    self.notify("Устройство отключено".into(), false);
                }
                Ok(Evt::SyncDone) => {
                    self.sync_pending = false;
                    if self.view == View::Diagnostics {
                        self.send(Job::ReadLog);
                    }
                }
                Ok(Evt::Lighting(mut zones)) => {
                    self.uncorrect_zones(&mut zones);
                    if let Some(form) = self.lighting_pending.take().and_then(|zone| {
                        self.lighting_form
                            .get_mut(zone)
                            .filter(|_| zones.iter().any(|item| item.zone == zone))
                    }) {
                        form.edited = false;
                    }
                    self.update_lighting(&zones);
                    if let Some(device) = &mut self.device {
                        device.lighting = zones;
                    }
                }
                Ok(Evt::Performance(settings)) => {
                    if let Some(device) = &mut self.device {
                        device.performance = Some(settings);
                    }
                    self.performance_draft = PerformanceSettings::default();
                }
                Ok(Evt::CalibrationBackup(profile)) => {
                    if let Some(wizard) = &mut self.calibration {
                        wizard.backup = Some(profile);
                    }
                }
                Ok(Evt::CalibrationRestored(restored)) => {
                    if restored {
                        self.calibration = None;
                    } else if let Some(wizard) = &mut self.calibration {
                        wizard.restore = Restore::Failed;
                    }
                }
                Ok(Evt::Keys(colors)) => {
                    self.key_colors = colors.iter().map(|color| self.uncorrect(color)).collect();
                }
                Ok(Evt::Log(log)) => self.log = log,
                Ok(Evt::Image { url, bytes }) => {
                    self.images
                        .insert(url.clone(), load_texture(ctx, &url, &bytes));
                }
                Ok(Evt::Catalog(catalog)) => self.catalog = Some(catalog),
                Ok(Evt::Busy(busy)) => {
                    self.busy = busy;
                    if !busy {
                        self.lighting_pending = None;
                        if self
                            .calibration
                            .as_ref()
                            .is_some_and(|wizard| wizard.backup.is_none() && wizard.restore == Restore::Idle)
                        {
                            self.calibration = None;
                        }
                    }
                }
                Ok(Evt::Toast(message)) => self.notify(message, false),
                Ok(Evt::Error(message)) => self.notify(message, true),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if self.busy {
                        self.busy = false;
                        self.notify("Рабочий поток остановился".into(), true);
                    }
                    break;
                }
            }
        }
    }

    fn auto_connect(&mut self) {
        if self.busy || self.device.is_some() {
            return;
        }
        let Some(status) = &self.status else { return };
        let accessible = || status.devices.iter().filter(|row| row.accessible);
        let mut wired = accessible().filter(|row| row.by_wired);
        let mut vendor =
            accessible().filter(|row| row.usage_page.is_some_and(|page| page >= 0xff00));
        let candidate = if let Some(first) = wired.next() {
            Some(first).filter(|_| wired.next().is_none())
        } else if let Some(first) = vendor.next() {
            Some(first).filter(|_| vendor.next().is_none())
        } else {
            let mut all = accessible();
            all.next().filter(|_| all.next().is_none())
        };
        match candidate {
            Some(row) if self.auto_attempt.as_ref() != Some(&row.node) => {
                let node = row.node.clone();
                self.auto_attempt = Some(node.clone());
                self.start(Job::Connect(node));
            }
            None => self.auto_attempt = None,
            _ => {}
        }
    }

    fn top_bar(&mut self, ctx: &egui::Context, p: &Palette, class: WindowClass) -> egui::Rect {
        let margin = class.margin();
        let fill = if self.scrolled {
            p.surface_container
        } else {
            p.surface
        };
        egui::TopBottomPanel::top("top_app_bar")
            .exact_height(theme::APP_BAR_HEIGHT)
            .show_separator_line(false)
            .frame(Frame::none().fill(fill).inner_margin(Margin {
                left: margin,
                right: margin,
                top: 0.0,
                bottom: 0.0,
            }))
            .show(ctx, |ui| {
                m3::centered(ui, theme::CONTENT_WIDTH, |ui| {
                    ui.allocate_ui_with_layout(
                        Vec2::new(ui.available_width(), theme::APP_BAR_HEIGHT),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = SPACE_8;
                            if wide_rail(ctx) {
                                let status = if self.device.is_some() {
                                    "Клавиатура подключена"
                                } else {
                                    "Нет подключения"
                                };
                                m3::chip(
                                    ui,
                                    p,
                                    status,
                                    self.device.is_some(),
                                    Some(if self.device.is_some() {
                                        p.primary
                                    } else {
                                        p.outline
                                    }),
                                );
                            } else {
                                ui.label(theme::text(
                                    "MCHOSE Hub",
                                    Type::TitleMedium,
                                    p.on_surface,
                                ));
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let (icon, label) = match self.mode {
                                    Mode::Dark => (Icon::Sun, "Светлая тема"),
                                    Mode::Light => (Icon::Moon, "Тёмная тема"),
                                };
                                if m3::icon_button(ui, p, icon, label).clicked() {
                                    self.mode = self.mode.toggled();
                                    theme::apply(ctx, self.mode);
                                    ctx.request_repaint();
                                }
                                let next = i18n::current().toggled();
                                if m3::text(ui, p, &next.code().to_uppercase(), true)
                                    .on_hover_text(i18n::tr("Язык интерфейса"))
                                    .clicked()
                                {
                                    i18n::set(next);
                                    i18n::save();
                                    ctx.request_repaint();
                                }
                                let idle = self.idle();
                                if ui
                                    .add_enabled_ui(idle, |ui| {
                                        m3::icon_button(ui, p, Icon::Refresh, "Обновить устройства")
                                    })
                                    .inner
                                    .clicked()
                                {
                                    self.auto_attempt = None;
                                    self.send(Job::Scan);
                                    self.sync();
                                }
                            });
                        },
                    );
                });
            })
            .response
            .rect
    }

    fn navigation(&mut self, ctx: &egui::Context, p: &Palette, class: WindowClass) {
        if class == WindowClass::Compact {
            egui::TopBottomPanel::bottom("navigation_bar")
                .exact_height(theme::NAV_BAR_HEIGHT)
                .show_separator_line(false)
                .frame(Frame::none().fill(p.surface_container))
                .show(ctx, |ui| {
                    let width = ui.available_width() / View::ALL.len() as f32;
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    ui.horizontal(|ui| self.destinations(ui, p, Some(width), false));
                });
        } else {
            let expanded = wide_rail(ctx);
            egui::SidePanel::left("navigation_rail")
                .resizable(false)
                .exact_width(if expanded {
                    theme::WIDE_RAIL_WIDTH
                } else {
                    theme::RAIL_WIDTH
                })
                .show_separator_line(false)
                .frame(
                    Frame::none()
                        .fill(p.surface_container)
                        .inner_margin(Margin::symmetric(SPACE_8, SPACE_8)),
                )
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(SPACE_12, SPACE_8);
                    let (brand, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), theme::APP_BAR_HEIGHT - 2.0 * SPACE_8),
                        egui::Sense::hover(),
                    );
                    let brand_x = if expanded { brand.left() + 28.0 } else { brand.center().x };
                    let mark = egui::Rect::from_center_size(
                        egui::pos2(brand_x, brand.center().y),
                        Vec2::splat(40.0),
                    );
                    ui.painter().rect_filled(mark, 14.0, p.primary_container);
                    m3::paint_icon(
                        ui.painter(),
                        mark.shrink(SPACE_8),
                        Icon::Keyboard,
                        p.on_primary_container,
                    );
                    if expanded {
                        ui.painter().text(
                            egui::pos2(mark.right() + SPACE_12, mark.center().y),
                            Align2::LEFT_CENTER,
                            "MCHOSE Hub",
                            Type::TitleMedium.font(),
                            p.on_surface,
                        );
                    }
                    ui.add_space(SPACE_4);
                    ui.add_space(SPACE_16);
                    if expanded {
                        self.destinations(ui, p, None, true);
                    } else {
                        ui.vertical_centered(|ui| self.destinations(ui, p, None, false));
                    }
                });
        }
    }

    fn destinations(&mut self, ui: &mut Ui, p: &Palette, bar_width: Option<f32>, expanded: bool) {
        for (view, label, icon) in View::ALL {
            let selected = self.view == view;
            let response = match bar_width {
                Some(width) => m3::bar_item(ui, p, icon, label, selected, width),
                None if expanded => m3::expanded_rail_item(ui, p, icon, label, selected),
                None => m3::rail_item(ui, p, icon, label, selected),
            };
            if response.clicked() && !selected {
                self.view = view;
                if view == View::Diagnostics {
                    self.send(Job::ReadLog);
                }
            }
        }
    }

    fn disconnected(&mut self, ui: &mut Ui, p: &Palette) {
        if m3::empty_state(
            ui,
            p,
            Icon::Plug,
            "Клавиатура не подключена",
            "Подключите клавиатуру и выберите её на экране «Устройство».",
            Some("Открыть «Устройство»"),
        ) {
            self.view = View::Device;
        }
    }

    fn page_intro(&self, ui: &mut Ui, p: &Palette, class: WindowClass) {
        ui.scope(|ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = SPACE_8;
            let role = if class == WindowClass::Expanded {
                Type::DisplayMediumEmphasized
            } else {
                Type::HeadlineLargeEmphasized
            };
            ui.label(theme::text(self.view.label(), role, p.on_surface));
            ui.scope(|ui| {
                ui.set_max_width(ui.available_width().min(640.0));
                m3::supporting_text(ui, p, self.view.description());
            });
        });
    }

    // ------------------------------------------------------------ device

    fn device_view(&mut self, ui: &mut Ui, p: &Palette) {
        self.permission_banner(ui, p);
        if let Some(device) = &self.device {
            self.device_hero(ui, p, device);
            let battery = device
                .base
                .as_ref()
                .and_then(|base| base.battery)
                .filter(|value| *value <= 100);
            Frame::none()
                .fill(p.secondary_container)
                .rounding(theme::RADIUS_XXL)
                .inner_margin(Margin::same(SPACE_16))
                .show(ui, |ui| Self::battery_tile(ui, p, device, battery));
        }
        if self.device.as_ref().is_some_and(|device| {
            device.family == Family::By && device.identity.name == "MCHOSE G75 Pro"
        }) {
            self.advanced_options(ui, p);
        }
        self.device_list(ui, p);
        self.catalog_card(ui, p);
    }

    fn permission_banner(&mut self, ui: &mut Ui, p: &Palette) {
        let Some(report) = self
            .status
            .as_ref()
            .map(|status| &status.permission)
            .filter(|report| report.needs_action)
        else {
            return;
        };
        let idle = !self.busy;
        let ink = p.on_error_container;
        let mut action = None;
        let mut copied = false;
        let mut shown = BTreeSet::new();
        Frame::none()
            .fill(p.error_container)
            .rounding(theme::RADIUS_MD)
            .inner_margin(Margin::same(SPACE_16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = SPACE_8;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = SPACE_16;
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::hover());
                    m3::paint_icon(ui.painter(), rect, Icon::Warning, ink);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = SPACE_4;
                        ui.label(theme::text("Нет доступа к hidraw", Type::TitleMedium, ink));
                        ui.label(theme::text(
                            "Linux ограничил доступ к устройству. Установите правило udev, \
                             чтобы приложение могло управлять клавиатурой.",
                            Type::BodyMedium,
                            ink,
                        ));
                        if !report.pkexec_available {
                            ui.label(theme::text(
                                "pkexec отсутствует в системе — скопируйте правило и установите его вручную.",
                                Type::BodyMedium,
                                ink,
                            ));
                        }
                    });
                });
                for blocked in report.devices.iter().filter(|d| !d.accessible) {
                    if !shown.insert((blocked.vid, blocked.pid)) {
                        continue;
                    }
                    let rule = permissions::rule_text(blocked.vid, blocked.pid, &blocked.name);
                    let open_id = ui.id().with(("udev-rule", blocked.vid, blocked.pid));
                    let mut open = ui.data(|data| data.get_temp::<bool>(open_id)).unwrap_or(false);
                    m3::divider_color(ui, ink.gamma_multiply(0.2));
                    ui.label(theme::text(&blocked.name, Type::TitleSmall, ink));
                    m3::actions(ui, |ui| {
                            if report.pkexec_available && m3::filled(ui, p, "Установить правило", idle)
                                .clicked()
                            {
                                action = Some(Job::InstallRule {
                                    vid: blocked.vid,
                                    pid: blocked.pid,
                                    name: blocked.name.clone(),
                                });
                            }
                            let label = if open { "Скрыть правило" } else { "Показать правило" };
                            if m3::text(ui, p, label, true).clicked() {
                                open = !open;
                            }
                    });
                    let progress = theme::motion_progress(ui.ctx(), open_id.with("motion"), open, theme::MOTION_SPATIAL);
                    m3::reveal(ui, open_id.with("body"), open, progress, None, |ui| {
                        Frame::none()
                            .fill(p.surface)
                            .rounding(theme::RADIUS_SM)
                            .inner_margin(Margin {
                                left: SPACE_16,
                                right: SPACE_4,
                                top: SPACE_4,
                                bottom: SPACE_4,
                            })
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                    if m3::icon_button(ui, p, Icon::Copy, "Копировать правило").clicked() {
                                        ui.output_mut(|output| output.copied_text = rule.clone());
                                        copied = true;
                                    }
                                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                        ui.add_space(SPACE_12);
                                        ui.label(theme::text(&blocked.rule_path, Type::BodySmall, p.on_surface_variant));
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(&rule).monospace().color(p.on_surface),
                                            )
                                            .wrap(),
                                        );
                                    });
                                });
                            });
                    });
                    ui.data_mut(|data| data.insert_temp(open_id, open));
                }
            });
        if copied {
            self.notify("Правило скопировано в буфер обмена".into(), false);
        }
        if let Some(job) = action {
            self.start(job);
        }
    }

    fn device_hero(&self, ui: &mut Ui, p: &Palette, device: &Snapshot) {
        Frame::none()
            .fill(p.surface_container_low)
            .rounding(theme::RADIUS_XXL)
            .inner_margin(Margin::same(SPACE_16))
            .show(ui, |ui| {
                let width = ui.available_width();
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = SPACE_24;
                if width >= 700.0 {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = SPACE_24;
                        let left = (width * 0.44).clamp(288.0, 410.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(left, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(left);
                                ui.spacing_mut().item_spacing.y = SPACE_16;
                                m3::chip(ui, p, "Подключено", true, Some(p.tertiary));
                                ui.add(
                                    egui::Label::new(theme::text(
                                        &device.model.name,
                                        Type::HeadlineLargeEmphasized,
                                        p.on_surface,
                                    ))
                                    .wrap(),
                                );
                                self.device_summary(ui, p, device);
                            },
                        );
                        let art_width = ui.available_width().max(1.0);
                        self.device_art(ui, p, device, Vec2::new(art_width, 200.0));
                    });
                } else {
                    m3::chip(ui, p, "Подключено", true, Some(p.tertiary));
                    ui.add(
                        egui::Label::new(theme::text(
                            &device.model.name,
                            Type::HeadlineLargeEmphasized,
                            p.on_surface,
                        ))
                        .wrap(),
                    );
                    self.device_summary(ui, p, device);
                    let height = (width * 0.46).clamp(100.0, 180.0);
                    self.device_art(ui, p, device, Vec2::new(width, height));
                }
            });
    }

    fn device_summary(&self, ui: &mut Ui, p: &Palette, device: &Snapshot) {
        ui.spacing_mut().item_spacing.y = SPACE_4;
        let connection = match device
            .base
            .as_ref()
            .and_then(|base| base.connection.as_deref())
        {
            Some("wired") => "USB",
            Some("wireless") if device.family == Family::By => "2,4 ГГц",
            Some("wireless") => "Беспроводное",
            _ => "Подключено",
        };
        let detail = |ui: &mut Ui, label, value: &str| {
            ui.spacing_mut().item_spacing.y = SPACE_4;
            ui.label(theme::text(label, Type::LabelMedium, p.on_surface_variant));
            ui.add(
                egui::Label::new(theme::text(value, Type::TitleMedium, p.on_surface)).truncate(),
            )
            .on_hover_text(i18n::tr(value));
        };
        let (version_label, version) = if let Some(fw) = &device.firmware {
            ("Прошивка", fw.fw_label.clone())
        } else if let Some(revision) = device.identity.usb_revision {
            let label = if device.family == Family::By && device.identity.pid == 0x2001 {
                "Ревизия донгла"
            } else {
                "Ревизия USB"
            };
            (label, usb_revision_label(revision))
        } else {
            ("Прошивка", "Нет данных".to_owned())
        };
        ui.columns(2, |columns| {
            detail(&mut columns[0], "Подключение", connection);
            detail(&mut columns[1], version_label, &version);
        });
    }

    fn battery_tile(ui: &mut Ui, p: &Palette, device: &Snapshot, battery: Option<u8>) {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = SPACE_8;
        ui.label(theme::text(
            "Заряд батареи",
            Type::LabelMedium,
            p.on_secondary_container,
        ));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = SPACE_16;
            ui.label(theme::text(
                battery.map_or_else(|| "Нет данных".into(), |level| format!("{level}%")),
                if battery.is_some() {
                    Type::HeadlineLargeEmphasized
                } else {
                    Type::TitleMedium
                },
                p.on_secondary_container,
            ));
            if device
                .base
                .as_ref()
                .is_some_and(|base| base.charging == Some(true))
            {
                m3::list_status(ui, Icon::Battery, "Заряжается", p.on_secondary_container);
            }
        });
        if let Some(battery) = battery {
            let (track, response) = ui.allocate_exact_size(
                Vec2::new(ui.available_width(), SPACE_12),
                egui::Sense::hover(),
            );
            let target = f32::from(battery) / 100.0;
            let level = theme::spring(
                ui.ctx(),
                response.id.with(&device.identity.path),
                target,
                theme::SPRING_DEFAULT_SPATIAL,
            )
            .clamp(0.0, 1.0);
            let edge = track.left() + track.width() * level;
            let gap = if level > 0.0 && level < 1.0 { SPACE_8 } else { 0.0 };
            if level > 0.0 {
                let fill = track.with_max_x((edge - gap / 2.0).max(track.left()));
                ui.painter().rect_filled(fill, theme::RADIUS_FULL, p.secondary);
            }
            if level < 1.0 {
                let rest = track.with_min_x((edge + gap / 2.0).min(track.right()));
                ui.painter().rect_filled(
                    rest,
                    theme::RADIUS_FULL,
                    p.on_secondary_container.gamma_multiply(0.16),
                );
            }
        }
    }

    fn device_art(&self, ui: &mut Ui, p: &Palette, device: &Snapshot, viewport: Vec2) {
        let texture = if device.identity.name == "MCHOSE G75 Pro" {
            self.g75_photo.as_ref()
        } else {
            device
                .model
                .images
                .first()
                .and_then(|url| self.images.get(url))
                .and_then(Option::as_ref)
        };
        let viewport = Vec2::new(viewport.x.max(1.0), viewport.y.max(1.0));
        let (rect, _) = ui.allocate_exact_size(viewport, egui::Sense::hover());
        let painter = ui.painter();
        if let Some(texture) = texture {
            let size = texture.size_vec2();
            let footprint = (viewport - Vec2::splat(2.0 * SPACE_8)).max(Vec2::splat(1.0));
            let scale = (footprint.x / size.x).min(footprint.y / size.y).max(0.0);
            painter.image(
                texture.id(),
                egui::Rect::from_center_size(rect.center(), size * scale),
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            m3::paint_icon(
                painter,
                egui::Rect::from_center_size(rect.center(), Vec2::splat(72.0)),
                Icon::Keyboard,
                p.tertiary,
            );
        }
    }

    fn device_list(&mut self, ui: &mut Ui, p: &Palette) {
        let idle = self.idle();
        let mut connect = None;
        let mut scan = false;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = SPACE_12;
            let summary = self.status.as_ref().map(|status| {
                format!("Обнаружено: {}", status.devices.len())
            });
            m3::card_header(ui, p, "Подключение", summary.as_deref(), |ui| {
                scan = m3::button_icon(
                    ui,
                    p,
                    "Найти устройства",
                    Some(Icon::Refresh),
                    ButtonKind::Tonal,
                    idle,
                )
                .clicked();
            });
            match &self.status {
                None => {
                    m3::card(ui, p, CardVariant::Filled, |ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            m3::supporting_text(ui, p, "Поиск устройств…");
                        });
                    });
                }
                Some(status) if status.devices.is_empty() => {
                    m3::card(ui, p, CardVariant::Filled, |ui| {
                        ui.label(theme::text("Устройства не найдены", Type::TitleMedium, p.on_surface));
                        m3::supporting_text(ui, p, "Подключите клавиатуру кабелем или через радиоприёмник и повторите поиск.");
                    });
                }
                Some(status) => {
                    ui.spacing_mut().item_spacing.y = theme::SPACE_2;
                    for (index, row) in status.devices.iter().enumerate() {
                        let connected = self
                            .device
                            .as_ref()
                            .is_some_and(|dev| dev.identity.path == format!("/dev/{}", row.node));
                        let rounding = m3::segment_rounding(index == 0, index + 1 == status.devices.len());
                        if device_row(ui, p, row, rounding, connected, idle) {
                            connect = Some(row.node.clone());
                        }
                    }
                }
            }
        });
        if scan {
            self.auto_attempt = None;
            self.send(Job::Scan);
        }
        if let Some(node) = connect {
            self.start(Job::Connect(node));
        }
    }

    fn catalog_card(&mut self, ui: &mut Ui, p: &Palette) {
        let idle = self.idle();
        let refresh = m3::card(ui, p, CardVariant::Outlined, |ui| {
            ui.spacing_mut().item_spacing.y = SPACE_16;
            let mut refresh = false;
            let status = match &self.catalog {
                Some(catalog) if catalog.offline => "Данные из локального кеша",
                Some(_) => "Данные загружены",
                None => "Данные ещё не загружены",
            };
            m3::card_header(ui, p, "Каталог MCHOSE", Some(status), |ui| {
                refresh = m3::button_icon(
                    ui,
                    p,
                    "Обновить каталог",
                    Some(Icon::Refresh),
                    ButtonKind::Tonal,
                    idle,
                )
                .clicked();
            });
            m3::divider(ui, p);
            if let Some(catalog) = &self.catalog {
                ui.spacing_mut().item_spacing.x = SPACE_24;
                ui.columns(3, |columns| {
                    metric(&mut columns[0], p, "Модели", catalog.models);
                    metric(&mut columns[1], p, "Пресеты", catalog.presets);
                    metric(&mut columns[2], p, "Прошивки", catalog.firmware_entries);
                });
            } else {
                m3::supporting_text(
                    ui,
                    p,
                    "Обновите каталог, чтобы загрузить пресеты для устройств.",
                );
            }
            if let Some(device) = &self.device {
                match &device.preset_key {
                    Some(key) => {
                        m3::divider(ui, p);
                        let label = if device.preset_cached {
                            "Пресет устройства"
                        } else {
                            "Пресет недоступен"
                        };
                        kv_row(ui, p, label, key);
                    }
                    None if device.family != Family::By => {
                        m3::divider(ui, p);
                        kv_row(ui, p, "Пресет устройства", "Не найден");
                    }
                    None => {}
                }
            }
            refresh
        });
        if refresh {
            self.catalog_attempted = true;
            self.start(Job::RefreshCatalog);
        }
    }

    fn advanced_options(&mut self, ui: &mut Ui, p: &Palette) {
        let current = self.device.as_ref().and_then(|device| device.performance);
        let idle = self.idle();
        let mut apply = false;
        self.disclosure_closing = m3::disclosure_card(
            ui,
            p,
            "Расширенные настройки",
            "Сон и скорость отклика",
            &mut self.advanced_open,
            |ui| {
                ui.add_space(SPACE_12);
                let Some(current) = current else {
                    m3::supporting_text(
                        ui,
                        p,
                        "Не удалось считать параметры. Нажмите «Обновить» в верхней панели.",
                    );
                    return;
                };
                ui.add_enabled_ui(idle, |ui| {
                    performance_rows(ui, p, current, &mut self.performance_draft);
                });
                let edited = self.performance_draft != PerformanceSettings::default();
                m3::actions(ui, |ui| {
                    apply = m3::filled(ui, p, "Применить", edited && idle).clicked();
                    if m3::text(ui, p, "Отменить изменения", edited && idle).clicked()
                    {
                        self.performance_draft = PerformanceSettings::default();
                    }
                });
            },
        );
        if apply {
            self.start(Job::ApplyPerformance(self.performance_draft));
        }
    }

    // ------------------------------------------------------------ lighting

    fn lighting_view(&mut self, ui: &mut Ui, p: &Palette) {
        let Some(device) = &self.device else {
            return self.disconnected(ui, p);
        };
        let by = device.family == Family::By;
        let idle = self.idle();
        let ready = device.base.is_some() && idle;
        let correction = self.correction;
        let bg = m3::card_fill(p, CardVariant::Filled);
        let keyboard_bg = m3::card_fill(p, CardVariant::Outlined);
        let keys_available = !device.keys.is_empty() && device.key_layers > 0;
        let layers = device.key_layers.clamp(1, usize::from(u8::MAX)) as u8;
        let layer = self.layer.min(layers - 1);
        let available: Vec<_> = ZONES
            .into_iter()
            .zip(ZONE_LABELS)
            .filter(|(zone, _)| self.lighting_form.contains_key(*zone))
            .collect();
        let mut lighting_job = None;
        let mut key_job = None;
        let mut read_job = None;

        let zone = if available.is_empty() {
            m3::empty_state(
                ui,
                p,
                Icon::Bulb,
                "Подсветка недоступна",
                "Не удалось считать параметры подсветки с устройства.",
                None,
            );
            None
        } else {
            let labels: Vec<_> = available.iter().map(|(_, label)| *label).collect();
            let index = available
                .iter()
                .position(|(zone, _)| Some(*zone) == self.zone)
                .unwrap_or(0);
            let index = if labels.len() > 1 {
                m3::card(ui, p, CardVariant::Filled, |ui| {
                    let title = theme::text("Зона подсветки", Type::TitleMedium, p.on_surface);
                    let select = |ui: &mut Ui| {
                        m3::connected_group(ui, p, &labels, index, m3::GroupSelection::Checkmark)
                            .unwrap_or(index)
                    };
                    if ui.available_width() >= 640.0 {
                        ui.horizontal(|ui| {
                            ui.set_min_height(48.0);
                            ui.spacing_mut().item_spacing.x = SPACE_24;
                            ui.label(title);
                            ui.with_layout(Layout::right_to_left(Align::Center), select)
                                .inner
                        })
                        .inner
                    } else {
                        ui.label(title);
                        select(ui)
                    }
                })
            } else {
                index
            };
            let zone = available[index].0;
            self.zone = Some(zone);
            Some(zone)
        };
        let keys_mode = !by
            || zone.is_none_or(|zone| self.lighting_form.get(zone).is_none_or(|form| form.effect == 21));

        if let Some(form) = zone.and_then(|zone| self.lighting_form.get_mut(zone)) {
            let toggled = m3::card(ui, p, CardVariant::Outlined, |ui| {
                ui.add_enabled_ui(idle, |ui| {
                    m3::switch_row(
                        ui,
                        p,
                        "Подсветка",
                        Some(if form.enabled {
                            "Включена"
                        } else {
                            "Включите, чтобы настроить эффекты и цвет"
                        }),
                        &mut form.enabled,
                    )
                    .changed()
                })
                .inner
            });
            form.edited |= toggled;
        }


        if let Some(zone) = zone {
            let saved = device.lighting.iter().find(|item| item.zone == zone);
            let profile = device.active;
            let selected = self.selected_keys.len();
            let form = self.lighting_form.get_mut(zone).unwrap();
            let mut changed = false;
            let mut key_action = KeyAction::None;
            lighting_panels(ui, p, |ui, index| {
                ui.add_enabled_ui(form.enabled && idle, |ui| match index {
                    0 => {
                        panel_title(ui, p, "Эффекты");
                        changed |= effect_picker(ui, p, form, by, bg);
                    }
                    1 => {
                        panel_title(ui, p, "Скорость и яркость");
                        changed |= tuning_controls(ui, p, form, by);
                    }
                    _ => {
                        changed |= color_panel(
                            ui,
                            p,
                            form,
                            by,
                            keys_mode && keys_available,
                            &mut self.key_color,
                            selected,
                            ready,
                            &mut key_action,
                        );
                    }
                });
            });
            form.edited |= changed;

            let mut revert = false;
            let change = m3::card(ui, p, CardVariant::Filled, |ui| {
                let status = if self.lighting_pending == Some(zone) {
                    "Применяем настройки…"
                } else if device.base.is_none() {
                    "Нет ответа от клавиатуры. Попробуйте обновить подключение."
                } else if form.edited {
                    "Есть неприменённые изменения."
                } else {
                    "Настройки получены с клавиатуры."
                };
                let mut buttons = |ui: &mut Ui, form: &LightingForm| {
                    let apply = m3::filled(ui, p, "Применить", ready && form.edited).clicked();
                    if m3::text(
                        ui,
                        p,
                        "Отменить изменения",
                        idle && form.edited && saved.is_some(),
                    )
                    .clicked()
                    {
                        revert = true;
                    }
                    apply
                };
                let apply = if ui.available_width() >= 640.0 {
                    ui.horizontal(|ui| {
                        ui.set_min_height(48.0);
                        ui.label(theme::text(status, Type::BodyMedium, p.on_surface_variant));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = SPACE_8;
                            buttons(ui, form)
                        })
                        .inner
                    })
                    .inner
                } else {
                    m3::supporting_text(ui, p, status);
                    m3::actions(ui, |ui| buttons(ui, form))
                };
                apply.then(|| LightingChange {
                    zone: zone.to_owned(),
                    effect: form.effect,
                    enabled: form.enabled,
                    brightness: form.brightness,
                    speed: form.speed,
                    direction: form.direction,
                    color_index: form.color_index,
                    color: hex_rgb(correction.apply(form.color)),
                })
            });
            if let Some(saved) = saved.filter(|_| revert) {
                *form = saved.into();
            }
            if let Some(change) = change {
                lighting_job = Some((profile, change, zone));
            }
        if keys_available {
            let view = KeyboardView {
                keys: &device.keys,
                physical: by && device.identity.name == "MCHOSE G75 Pro",
                layers,
                layered: !by,
                idle,
                interactive: keys_mode
                    && idle
                    && self
                        .lighting_form
                        .get(zone)
                        .is_none_or(|form| form.enabled),
                by,
                bg: keyboard_bg,
            };
            let before = self.layer;
            let mut next = layer;
            let enable = keyboard_card(
                ui,
                p,
                &view,
                &mut next,
                &self.key_colors,
                &mut self.selected_keys,
            );
            if next != before {
                self.layer = next;
                self.selected_keys.clear();
                self.key_colors.clear();
                self.keys_requested = false;
            }
            if enable {
                if let Some(form) = self.lighting_form.get_mut(zone) {
                    form.effect = 21;
                    form.edited = true;
                }
            }
        }

            match key_action {
                KeyAction::Apply => {
                    let color = hex_rgb(correction.apply(self.key_color));
                    let entries = self
                        .selected_keys
                        .iter()
                        .map(|&index| (index, color.clone()))
                        .collect();
                    key_job = Some(Job::SetKeys { layer, entries });
                }
                KeyAction::Read => {
                    let count = device
                        .keys
                        .iter()
                        .filter(|key| key.index < 128)
                        .map(|key| key.index as usize + 1)
                        .max()
                        .unwrap_or(0);
                    read_job = Some(Job::ReadKeys { layer, count });
                }
                KeyAction::None => {}
            }
        }
        if keys_available
            && by
            && ready
            && !self.keys_requested
            && self.key_colors.is_empty()
            && read_job.is_none()
        {
            let count = device
                .keys
                .iter()
                .filter(|key| key.index < 128)
                .map(|key| key.index as usize + 1)
                .max()
                .unwrap_or(0);
            self.keys_requested = true;
            read_job = Some(Job::ReadKeys { layer, count });
        }

        self.correction_card(ui, p);
        if let Some((profile, change, zone)) = lighting_job {
            self.start(Job::ApplyLighting { profile, change });
            if self.busy {
                self.lighting_pending = Some(zone);
            }
        } else if let Some(job) = key_job.or(read_job) {
            self.start(job);
        }
    }

    fn correction_card(&mut self, ui: &mut Ui, p: &Palette) {
        let picked = self.key_color;
        let idle = self.idle();
        let can_calibrate = self.device.as_ref().is_some_and(|device| {
            device.family == Family::By && device.identity.name == "MCHOSE G75 Pro"
        });
        if self.calibration.is_some() {
            self.correction_open = true;
        }
        let mut changed = false;
        let mut start = false;
        let mut action = None;
        let correction = &mut self.correction;
        let calibration = &self.calibration;
        self.disclosure_closing = m3::disclosure_card(
            ui,
            p,
            "Коррекция цвета",
            "Баланс RGB и гамма для светодиодов этой клавиатуры",
            &mut self.correction_open,
            |ui| {
                m3::divider(ui, p);
                if let Some(wizard) = calibration {
                    action = calibration_ui(ui, p, wizard, idle);
                    return;
                }
                m3::supporting_text(
                    ui,
                    p,
                    "Поправка применяется ко всем цветам при записи, к клавишам и к эффектам. \
                     Подберите значения вручную или запустите подбор: клавиатура покажет несколько \
                     цветов, а вы скажете, правильно ли они выглядят.",
                );
                let (min, max) = GAIN_RANGE;
                let (gamma_min, gamma_max) = GAMMA_RANGE;
                for (label, gain, gamma) in [
                    ("Красный", &mut correction.red, &mut correction.gamma_red),
                    ("Зелёный", &mut correction.green, &mut correction.gamma_green),
                    ("Синий", &mut correction.blue, &mut correction.gamma_blue),
                ] {
                    changed |= m3::Slider::new(&format!("{label}, усиление"), gain, min, max, "%")
                        .size(SliderSize::Small)
                        .centered(100)
                        .show(ui, p)
                        .changed();
                    changed |= m3::Slider::new(
                        &format!("{label}, гамма (100% без изменений)"),
                        gamma,
                        gamma_min,
                        gamma_max,
                        "%",
                    )
                    .size(SliderSize::Small)
                    .centered(100)
                    .show(ui, p)
                    .changed();
                }
                m3::divider(ui, p);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = SPACE_12;
                    for (label, rgb) in [("Выбрано", picked), ("Уйдёт на клавиатуру", correction.apply(picked))] {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(32.0), egui::Sense::hover());
                        ui.painter().circle_filled(rect.center(), 16.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
                        ui.painter().circle_stroke(rect.center(), 15.5, egui::Stroke::new(1.0, p.outline_variant));
                        ui.label(theme::text(format!("{label} {}", hex_rgb(rgb)), Type::BodyMedium, p.on_surface_variant));
                    }
                });
                m3::actions(ui, |ui| {
                    start = m3::tonal(ui, p, "Подобрать автоматически", can_calibrate && idle).clicked();
                    if m3::text(ui, p, "Сбросить", !correction.is_identity()).clicked() {
                        *correction = ColorCorrection::default();
                        changed = true;
                    }
                });
            },
        );
        if changed {
            self.correction.save();
        }
        if start {
            let wizard = Calibration::new(self.correction);
            let color = hex_rgb(wizard.sent());
            self.calibration = Some(wizard);
            self.start(Job::CalibrationStart { color });
        }
        let Some(action) = action else { return };
        let Some(wizard) = &mut self.calibration else { return };
        let job = match action {
            CalibAction::Tint(tint) => {
                wizard.tint(tint);
                Job::CalibrationShow(hex_rgb(wizard.sent()))
            }
            CalibAction::Next => {
                wizard.advance();
                Job::CalibrationShow(hex_rgb(wizard.sent()))
            }
            CalibAction::Refine => {
                wizard.back_to_grey();
                Job::CalibrationShow(hex_rgb(wizard.sent()))
            }
            CalibAction::Finish | CalibAction::Cancel | CalibAction::Retry => {
                if action == CalibAction::Finish {
                    self.correction = wizard.working;
                    self.correction.save();
                }
                let Some(backup) = wizard.backup.clone() else {
                    self.calibration = None;
                    return;
                };
                wizard.restore = Restore::Running;
                Job::CalibrationRestore(backup)
            }
            CalibAction::Dismiss => {
                self.calibration = None;
                return;
            }
        };
        self.start(job);
    }

    // ------------------------------------------------------------ profiles

    fn profiles_view(&mut self, ui: &mut Ui, p: &Palette) {
        let Some(device) = &self.device else {
            return self.disconnected(ui, p);
        };
        if device.family == Family::By {
            let Some(names) = device.by_profiles.clone() else {
                m3::empty_state(
                    ui,
                    p,
                    Icon::Layers,
                    "Профили недоступны",
                    "Профили подсветки этой модели пока не поддерживаются.",
                    None,
                );
                return;
            };
            self.by_profiles_view(ui, p, &names);
            return;
        }
        if device.base.is_none() {
            m3::empty_state(
                ui,
                p,
                Icon::Layers,
                "Профили недоступны",
                "Не удалось считать список профилей с устройства.",
                None,
            );
            return;
        }
        let profiles = &device.profiles;
        let idle = !self.busy;
        let bg = p.surface_container_low;
        let mut job = None;
        let mut order = Vec::new();
        for index in profiles
            .order
            .iter()
            .copied()
            .take(profiles.length as usize)
            .chain([profiles.active])
        {
            if !order.contains(&index) {
                order.push(index);
            }
        }
        let row_count = order.len();
        m3::card(ui, p, CardVariant::Outlined, |ui| {
            m3::card_header(
                ui,
                p,
                "Профили клавиатуры",
                Some("Активный профиль используется сейчас. Сохранение имени не переключает профиль."),
                |_| {},
            );
            let wide = ui.available_width() >= 760.0;
            for (position, index) in order.into_iter().enumerate() {
                if position != 0 {
                    ui.add_space(theme::SPACE_2);
                }
                let current = profiles
                    .names
                    .get(index as usize)
                    .map_or("", String::as_str);
                let name = self
                    .profile_names
                    .entry(index)
                    .or_insert_with(|| current.to_owned());
                let active = index == profiles.active;
                let mut rename = false;
                let mut activate = false;
                Frame::none()
                    .fill(p.surface_container_low)
                    .rounding(m3::segment_rounding(position == 0, position + 1 == row_count))
                    .inner_margin(Margin::symmetric(SPACE_16, SPACE_12))
                    .show(ui, |ui| {
                        m3::field_clearance(ui);
                        let mut row_actions = |ui: &mut Ui, name: &str| {
                            ui.spacing_mut().item_spacing.x = SPACE_8;
                            if active {
                                m3::chip(ui, p, "Активный профиль", true, Some(p.primary));
                            } else {
                                activate = m3::outline(ui, p, "Активировать", idle).clicked();
                            }
                            rename = m3::tonal(
                                ui,
                                p,
                                "Сохранить имя",
                                idle && name.trim() != current,
                            )
                            .clicked();
                        };
                        ui.horizontal(|ui| {
                            ui.set_min_height(56.0);
                            ui.spacing_mut().item_spacing.x = SPACE_16;
                            let (avatar_bg, avatar_fg) = if active {
                                (p.primary_container, p.on_primary_container)
                            } else {
                                (p.surface_container_highest, p.on_surface_variant)
                            };
                            m3::avatar_text(ui, avatar_bg, avatar_fg, &(index as u16 + 1).to_string());
                            let width = if wide {
                                (ui.available_width() * 0.42).clamp(200.0, 300.0)
                            } else {
                                ui.available_width()
                            };
                            m3::text_field(ui, p, ("name", index), name, "Имя профиля", width, bg);
                            if wide {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    row_actions(ui, name)
                                });
                            }
                        });
                        if !wide {
                            m3::actions(ui, |ui| row_actions(ui, name));
                        }
                    });
                if rename {
                    job = Some(Job::RenameProfile {
                        profile: device.active,
                        slot: index as usize,
                        name: name.trim().to_owned(),
                    });
                }
                if activate {
                    job = Some(Job::SwitchProfile(index));
                }
            }
        });
        if let Some(job) = job {
            self.start(job);
        }
    }

    fn by_profiles_view(&mut self, ui: &mut Ui, p: &Palette, names: &[String]) {
        let idle = !self.busy;
        let new_bg = m3::card_fill(p, CardVariant::Filled);
        let row_bg = p.surface_container_low;
        let mut action = None;
        m3::card(ui, p, CardVariant::Filled, |ui| {
            m3::card_header(
                ui,
                p,
                "Новый профиль",
                Some("Сохраните текущую подсветку, чтобы быстро вернуться к ней. Профили хранятся на этом компьютере."),
                |_| {},
            );
            let wide = ui.available_width() >= 580.0;
            m3::field_clearance(ui);
            let full = names.len() >= 16;
            let mut save = |ui: &mut Ui, name: &str| {
                if m3::button_icon(
                    ui,
                    p,
                    "Сохранить профиль",
                    Some(Icon::Add),
                    ButtonKind::Filled,
                    idle && !name.is_empty() && !full,
                )
                .clicked()
                {
                    action = Some(Job::SaveByProfile(name.to_owned()));
                }
            };
            ui.horizontal(|ui| {
                ui.set_min_height(56.0);
                ui.spacing_mut().item_spacing.x = SPACE_16;
                let width = if wide { 320.0 } else { ui.available_width() };
                m3::text_field(
                    ui,
                    p,
                    "new-by-profile",
                    &mut self.new_profile_name,
                    "Имя профиля",
                    width,
                    new_bg,
                );
                if wide {
                    save(ui, self.new_profile_name.trim());
                }
            });
            if !wide {
                m3::actions(ui, |ui| save(ui, self.new_profile_name.trim()));
            }
            if full {
                ui.label(theme::text(
                    "Достигнут предел в 16 профилей.",
                    Type::BodySmall,
                    p.error,
                ));
            }
        });
        m3::card(ui, p, CardVariant::Outlined, |ui| {
            let count = format!(
                "{} из 16. «Применить» заменит текущую подсветку сохранённой.",
                names.len()
            );
            m3::card_header(ui, p, "Сохранённые профили", Some(&count), |_| {});
            if names.is_empty() {
                ui.label(theme::text(
                    "Сохранённых профилей пока нет.",
                    Type::BodyMedium,
                    p.on_surface_variant,
                ));
                return;
            }
            let wide = ui.available_width() >= 740.0;
            for (index, stored) in names.iter().enumerate() {
                if index != 0 {
                    ui.add_space(theme::SPACE_2);
                }
                let name = self
                    .profile_names
                    .entry(index as u8)
                    .or_insert_with(|| stored.clone());
                Frame::none()
                    .fill(p.surface_container_low)
                    .rounding(m3::segment_rounding(index == 0, index + 1 == names.len()))
                    .inner_margin(Margin::symmetric(SPACE_16, SPACE_12))
                    .show(ui, |ui| {
                        m3::field_clearance(ui);
                        let mut row_actions = |ui: &mut Ui, name: &str| {
                            ui.spacing_mut().item_spacing.x = SPACE_8;
                            if m3::outline(ui, p, "Применить", idle).clicked() {
                                action = Some(Job::ApplyByProfile(index));
                            }
                            if m3::tonal(
                                ui,
                                p,
                                "Переименовать",
                                idle && !name.is_empty() && name != stored,
                            )
                            .clicked()
                            {
                                action = Some(Job::RenameByProfile {
                                    index,
                                    name: name.to_owned(),
                                });
                            }
                        };
                        ui.horizontal(|ui| {
                            ui.set_min_height(56.0);
                            ui.spacing_mut().item_spacing.x = SPACE_16;
                            m3::avatar_text(
                                ui,
                                p.secondary_container,
                                p.on_secondary_container,
                                &(index + 1).to_string(),
                            );
                            let width = if wide {
                                (ui.available_width() * 0.42).clamp(200.0, 300.0)
                            } else {
                                ui.available_width()
                            };
                            m3::text_field(
                                ui,
                                p,
                                ("by-profile", index),
                                name,
                                "Имя профиля",
                                width,
                                row_bg,
                            );
                            if wide {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    row_actions(ui, name.trim())
                                });
                            }
                        });
                        if !wide {
                            m3::actions(ui, |ui| row_actions(ui, name.trim()));
                        }
                    });
            }
        });
        if let Some(job) = action {
            if matches!(job, Job::ApplyByProfile(_)) {
                self.key_colors.clear();
                self.keys_requested = false;
                for form in self.lighting_form.values_mut() {
                    form.edited = false;
                }
            }
            self.start(job);
        }
    }

    // ------------------------------------------------------------ diagnostics

    fn transport_card(&self, ui: &mut Ui, p: &Palette, height: f32) {
        m3::card_min_height(ui, p, CardVariant::Filled, height, |ui| {
            let path = self
                .device
                .as_ref()
                .map(|device| format!("{} · {}", device.family.label(), device.identity.path));
            m3::card_header(ui, p, "Транспорт", path.as_deref(), |_| {});
            ui.spacing_mut().item_spacing.y = 0.0;
            let Some(device) = &self.device else {
                ui.label(theme::text(
                    "Клавиатура не подключена.",
                    Type::BodyMedium,
                    p.on_surface_variant,
                ));
                return;
            };
            let answer = |ok: bool, missing: &'static str| {
                if ok {
                    "ответ получен"
                } else {
                    missing
                }
            };
            if device.family == Family::By {
                status_row(ui, p, "Идентификатор модели", true, "ответ получен");
                let battery = device.base.as_ref().and_then(|base| base.battery).is_some();
                status_row(ui, p, "Батарея", battery, answer(battery, "нет ответа"));
            } else {
                let firmware = device.firmware.is_some();
                status_row(ui, p, "Прошивка", firmware, answer(firmware, "нет данных"));
                let base = device.base.is_some();
                status_row(ui, p, "Базовое состояние", base, answer(base, "нет данных"));
            }
        });
    }

    fn access_card(&self, ui: &mut Ui, p: &Palette, height: f32) {
        m3::card_min_height(ui, p, CardVariant::Filled, height, |ui| {
            let pkexec = self.status.as_ref().map(|status| {
                if status.permission.pkexec_available {
                    "pkexec доступен"
                } else {
                    "pkexec не найден"
                }
            });
            m3::card_header(ui, p, "Доступ к устройству", pkexec, |_| {});
            ui.spacing_mut().item_spacing.y = 0.0;
            let Some(status) = &self.status else {
                m3::supporting_text(ui, p, "Ожидаем результат поиска устройств.");
                return;
            };
            if status.permission.devices.is_empty() {
                m3::supporting_text(ui, p, "Нет устройств для проверки прав доступа.");
            }
            for row in &status.permission.devices {
                let access = if row.accessible {
                    "доступен"
                } else {
                    "недоступен"
                };
                let installed = if row.rule_installed {
                    "правило установлено"
                } else {
                    "правила нет"
                };
                status_row(
                    ui,
                    p,
                    &row.node,
                    row.accessible,
                    &format!("{access} · {installed}"),
                )
                .on_hover_text(&row.rule_path);
            }
        });
    }

    fn diagnostics_view(&mut self, ui: &mut Ui, p: &Palette) {
        if ui.available_width() >= 760.0 {
            let width = (ui.available_width() - SPACE_24) / 2.0;
            let height = m3::measure(ui, width, |ui| self.transport_card(ui, p, 0.0))
                .max(m3::measure(ui, width, |ui| self.access_card(ui, p, 0.0)));
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.x = SPACE_24;
                ui.columns(2, |columns| {
                    self.transport_card(&mut columns[0], p, height);
                    self.access_card(&mut columns[1], p, height);
                });
            });
        } else {
            self.transport_card(ui, p, 0.0);
            self.access_card(ui, p, 0.0);
        }
        let mut refresh = false;
        m3::card(ui, p, CardVariant::Outlined, |ui| {
            let count = format!(
                "Последние кадры: {}. Новые записи показаны первыми.",
                self.log.len()
            );
            m3::card_header(ui, p, "Журнал HID", Some(&count), |ui| {
                refresh = m3::button_icon(
                    ui,
                    p,
                    "Обновить журнал",
                    Some(Icon::Refresh),
                    ButtonKind::Outlined,
                    true,
                )
                .clicked();
            });
            if self.log.is_empty() {
                ui.label(theme::text(
                    "Кадров пока нет. Выполните любое действие с клавиатурой.",
                    Type::BodyMedium,
                    p.on_surface_variant,
                ));
                return;
            }
            ScrollArea::vertical()
                .id_salt("frames")
                .max_height(360.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = theme::SPACE_2;
                    let frame_count = self.log.len();
                    for (index, frame) in self.log.iter().rev().enumerate() {
                        Frame::none()
                            .fill(p.surface_container_low)
                            .rounding(m3::segment_rounding(index == 0, index + 1 == frame_count))
                            .inner_margin(Margin::symmetric(SPACE_16, SPACE_12))
                            .show(ui, |ui| {
                                let content_width = ui.available_width();
                                ui.set_width(content_width);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = SPACE_12;
                                    m3::chip(ui, p, frame.dir, true, None);
                                    ui.monospace(format!(
                                        "0x{:04X} · +0x{:04X}",
                                        frame.command, frame.offset
                                    ));
                                    ui.label(theme::text(
                                        format!("{} {}", frame.at_ms, i18n::tr("мс")),
                                        Type::LabelMedium,
                                        p.on_surface_variant,
                                    ));
                                });
                                let sample = ui.painter().layout_no_wrap(
                                    "00 ".into(),
                                    egui::FontId::monospace(12.5),
                                    p.on_surface,
                                );
                                let per_line = (((content_width / sample.size().x).floor()
                                    as usize)
                                    / 4
                                    * 4)
                                    .clamp(4, 32);
                                let bytes = frame
                                    .bytes
                                    .chunks(per_line)
                                    .map(|chunk| {
                                        chunk
                                            .iter()
                                            .map(|byte| format!("{byte:02X}"))
                                            .collect::<Vec<_>>()
                                            .join(" ")
                                    })
                                    .collect::<Vec<_>>()
                                    .join("\n");
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(bytes).monospace().color(p.on_surface),
                                    )
                                    .wrap()
                                    .selectable(true),
                                );
                            });
                    }
                });
        });
        if refresh {
            self.send(Job::ReadLog);
        }
    }

    // ------------------------------------------------------------ overlays

    fn snackbar(&mut self, ctx: &egui::Context, p: &Palette, class: WindowClass) {
        let Some(toast) = &self.toast else { return };
        let remaining = toast.expires.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            self.toast = None;
            return;
        }
        let fade = Duration::from_secs_f32(theme::motion_duration(ctx, 0.15));
        let age = toast.shown.elapsed();
        let opacity = if fade.is_zero() {
            1.0
        } else {
            (age.as_secs_f32() / fade.as_secs_f32())
                .min(remaining.as_secs_f32() / fade.as_secs_f32())
                .clamp(0.0, 1.0)
        };
        if fade.is_zero() {
            ctx.request_repaint_after(remaining);
        } else if age < fade || remaining < fade {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(remaining - fade);
        }
        let bottom = if class == WindowClass::Compact {
            theme::NAV_BAR_HEIGHT + SPACE_16
        } else {
            SPACE_24
        };
        let width = (ctx.screen_rect().width() - class.margin() * 2.0).min(560.0);
        let error_color = Palette::for_mode(self.mode.toggled()).error;
        let mut dismiss = false;
        egui::Area::new(egui::Id::new("snackbar"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, [0.0, -bottom])
            .show(ctx, |ui| {
                ui.set_opacity(opacity);
                Frame::none()
                    .fill(p.inverse_surface)
                    .rounding(theme::RADIUS_XS)
                    .shadow(theme::elevation(3))
                    .inner_margin(Margin {
                        left: SPACE_16,
                        right: SPACE_4,
                        top: 0.0,
                        bottom: 0.0,
                    })
                    .show(ui, |ui| {
                        ui.set_width(width - SPACE_16 - SPACE_4);
                        ui.horizontal(|ui| {
                            ui.set_min_height(48.0);
                            ui.spacing_mut().item_spacing.x = SPACE_12;
                            if toast.error {
                                let (rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::hover());
                                m3::paint_icon(ui.painter(), rect, Icon::Warning, error_color);
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                dismiss = m3::icon_button_colored(
                                    ui,
                                    p,
                                    Icon::Close,
                                    "Закрыть сообщение",
                                    p.inverse_on_surface,
                                )
                                .clicked();
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    ui.add(
                                        egui::Label::new(theme::text(
                                            &toast.message,
                                            Type::BodyMedium,
                                            p.inverse_on_surface,
                                        ))
                                        .wrap(),
                                    );
                                });
                            });
                        });
                    });
            });
        if dismiss {
            if let Some(toast) = &mut self.toast {
                toast.expires = toast.expires.min(Instant::now() + fade);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CalibAction {
    Tint(Tint),
    Next,
    Refine,
    Finish,
    Cancel,
    Retry,
    Dismiss,
}

fn calibration_ui(ui: &mut Ui, p: &Palette, wizard: &Calibration, idle: bool) -> Option<CalibAction> {
    let mut action = None;
    match wizard.restore {
        Restore::Running => {
            m3::supporting_text(ui, p, "Возвращаем прежнюю подсветку…");
            m3::indeterminate_progress(ui, p, ui.available_width());
            return None;
        }
        Restore::Failed => {
            m3::supporting_text(
                ui,
                p,
                "Не удалось вернуть прежнюю подсветку. Клавиатура может остаться в цвете калибровки.",
            );
            m3::actions(ui, |ui| {
                if m3::filled(ui, p, "Повторить", idle).clicked() {
                    action = Some(CalibAction::Retry);
                }
                if m3::text(ui, p, "Закрыть", idle).clicked() {
                    action = Some(CalibAction::Dismiss);
                }
            });
            return action;
        }
        Restore::Idle => {}
    }
    let ready = wizard.backup.is_some() && idle;
    let (step, text) = match wizard.stage {
        Stage::White => (
            1,
            "Все клавиши горят белым. Если у белого заметен оттенок, выберите его. Если белый нейтральный, нажмите «Нейтральный».",
        ),
        Stage::Grey => (
            2,
            "Клавиши горят средним серым. Снова выберите оттенок, если он заметен, или нажмите «Нейтральный».",
        ),
        Stage::Check => (
            3,
            "Клавиши показывают розовый. Он должен быть розовым, без фиолетового или красного уклона.",
        ),
    };
    ui.label(theme::text(format!("Шаг {step} из 3"), Type::TitleSmall, p.on_surface));
    m3::supporting_text(ui, p, text);
    let target = wizard.target();
    let sent = wizard.sent();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = SPACE_12;
        for (label, rgb) in [("Эталон", target), ("Уйдёт на клавиатуру", sent)] {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(32.0), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), 16.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
            ui.painter().circle_stroke(rect.center(), 15.5, egui::Stroke::new(1.0, p.outline_variant));
            ui.label(theme::text(format!("{label} {}", hex_rgb(rgb)), Type::BodyMedium, p.on_surface_variant));
        }
    });
    if !ready {
        m3::indeterminate_progress(ui, p, ui.available_width());
    }
    if wizard.stage == Stage::Check {
        debug_assert_eq!(wizard.target(), CHECK_COLOR);
        m3::actions(ui, |ui| {
            if m3::filled(ui, p, "Всё верно, сохранить", ready).clicked() {
                action = Some(CalibAction::Finish);
            }
            if m3::tonal(ui, p, "Подстроить серый ещё", ready).clicked() {
                action = Some(CalibAction::Refine);
            }
            if m3::text(ui, p, "Отмена", idle).clicked() {
                action = Some(CalibAction::Cancel);
            }
        });
        return action;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(SPACE_8);
        for tint in Tint::ALL {
            if m3::tonal(ui, p, tint.label(), ready).clicked() {
                action = Some(CalibAction::Tint(tint));
            }
        }
    });
    m3::actions(ui, |ui| {
        if m3::filled(ui, p, "Нейтральный", ready).clicked() {
            action = Some(CalibAction::Next);
        }
        if m3::text(ui, p, "Отмена и вернуть подсветку", idle).clicked() {
            action = Some(CalibAction::Cancel);
        }
    });
    action
}

fn panel_title(ui: &mut Ui, p: &Palette, title: &str) {
    ui.label(theme::text(title, Type::TitleMedium, p.on_surface));
}

/// One primary effects pane and a secondary pane combining adjustments and colour.
fn lighting_panels(ui: &mut Ui, p: &Palette, mut body: impl FnMut(&mut Ui, usize)) {
    let width = ui.available_width();
    let combined = |ui: &mut Ui, body: &mut dyn FnMut(&mut Ui, usize)| {
        body(ui, 1);
        m3::divider(ui, p);
        body(ui, 2);
    };
    if width < 740.0 {
        m3::card(ui, p, CardVariant::Filled, |ui| body(ui, 0));
        m3::card(ui, p, CardVariant::Filled, |ui| combined(ui, &mut body));
        return;
    }
    let gap = SPACE_24;
    let left = ((width - gap) * 0.54).floor();
    let right = (width - gap - left).max(1.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.allocate_ui_with_layout(Vec2::new(left, 0.0), Layout::top_down(Align::Min), |ui| {
            m3::card(ui, p, CardVariant::Filled, |ui| body(ui, 0));
        });
        ui.allocate_ui_with_layout(Vec2::new(right, 0.0), Layout::top_down(Align::Min), |ui| {
            m3::card(ui, p, CardVariant::Filled, |ui| combined(ui, &mut body));
        });
    });
}

fn effect_picker(ui: &mut Ui, p: &Palette, form: &mut LightingForm, by: bool, bg: Color32) -> bool {
    let mut edited = false;
    if by {
        let gap = SPACE_8;
        let width = ui.available_width();
        let min_chip = BY_LIGHT_EFFECTS
            .iter()
            .filter(|&&(effect, _)| effect != 21)
            .map(|&(_, label)| {
                ui.painter()
                    .layout_no_wrap(
                        i18n::tr(label).into_owned(),
                        Type::LabelLarge.font(),
                        p.on_surface,
                    )
                    .size()
                    .x
            })
            .fold(0.0, f32::max)
            + SPACE_16;
        let columns = (((width + gap) / (min_chip + gap)).floor() as usize).clamp(1, 3);
        let chip = ((width - gap * (columns - 1) as f32) / columns as f32).floor().max(1.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(gap, theme::SPACE_4);
            for &(effect, label) in BY_LIGHT_EFFECTS {
                let wide = if effect == 21 { width } else { chip };
                if m3::filter_chip(ui, p, label, form.effect == effect, wide).clicked()
                    && form.effect != effect
                {
                    form.effect = effect;
                    edited = true;
                }
            }
        });
        return edited;
    }
    m3::field_clearance(ui);
    let label = format!("Эффект {}", form.effect);
    let width = ui.available_width();
    m3::dropdown(ui, p, "effect", "Эффект", &label, width, bg, |ui| {
        for effect in 200..=225 {
            if m3::menu_item(ui, p, &format!("Эффект {effect}"), form.effect == effect).clicked()
                && form.effect != effect
            {
                form.effect = effect;
                edited = true;
            }
        }
    });
    edited
}

fn tuning_controls(ui: &mut Ui, p: &Palette, form: &mut LightingForm, by: bool) -> bool {
    let mut edited = false;
    let (min_brightness, max_brightness, unit) = if by { (1, 9, "") } else { (0, 100, "%") };
    let brightness = !by || !matches!(form.effect, 15 | 17 | 21);
    let speed = !by || !matches!(form.effect, 1 | 15 | 17 | 21);
    if brightness {
        edited |= m3::Slider::new(
            "Яркость",
            &mut form.brightness,
            min_brightness,
            max_brightness,
            unit,
        )
        .icon(Icon::Sun)
        .show(ui, p)
        .changed();
    }
    if speed {
        edited |= m3::slider(ui, p, "Скорость", &mut form.speed, u32::from(by), 4, "").changed();
    }
    if !brightness && !speed {
        m3::supporting_text(ui, p, "У этого эффекта нет настройки скорости и яркости.");
    }
    edited
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum KeyAction {
    None,
    Apply,
    Read,
}

#[allow(clippy::too_many_arguments)]
fn color_panel(
    ui: &mut Ui,
    p: &Palette,
    form: &mut LightingForm,
    by: bool,
    keys: bool,
    key_color: &mut [u8; 3],
    selected: usize,
    ready: bool,
    action: &mut KeyAction,
) -> bool {
    let mut edited = false;
    let key_section = |ui: &mut Ui, key_color: &mut [u8; 3], action: &mut KeyAction| {
        m3::color_picker(ui, p, "key-color", key_color);
        ui.label(theme::text(hex_rgb(*key_color), Type::BodyMedium, p.on_surface_variant));
        m3::supporting_text(
            ui,
            p,
            if selected == 0 {
                "Выберите клавиши на раскладке, чтобы записать цвет."
            } else {
                "Цвет будет записан только на выбранные клавиши."
            },
        );
        m3::actions(ui, |ui| {
            if m3::filled(ui, p, "Применить к выбранным", selected > 0 && ready).clicked() {
                *action = KeyAction::Apply;
            }
            if m3::button_icon(ui, p, "Считать цвета", Some(Icon::Download), ButtonKind::Text, ready)
                .clicked()
            {
                *action = KeyAction::Read;
            }
        });
    };
    if by && keys {
        panel_title(ui, p, "Цвет клавиш");
        key_section(ui, key_color, action);
    } else if !by || by_effect_has_color(form.effect) {
        panel_title(ui, p, "Цвет");
        edited |= color_controls(ui, p, form, by);
        if keys {
            m3::divider(ui, p);
            panel_title(ui, p, "Цвет клавиш");
            key_section(ui, key_color, action);
        }
    } else {
        panel_title(ui, p, "Цвет");
        m3::supporting_text(ui, p, "У этого эффекта нет настройки цвета.");
    }
    edited
}

struct KeyboardView<'a> {
    keys: &'a [PresetKey],
    physical: bool,
    layers: u8,
    layered: bool,
    idle: bool,
    interactive: bool,
    by: bool,
    bg: Color32,
}

/// Keyboard preview and key selection. Returns true when the user asks to
/// switch to the per-key colour effect.
fn keyboard_card(
    ui: &mut Ui,
    p: &Palette,
    view: &KeyboardView,
    layer: &mut u8,
    colors: &[String],
    selected: &mut BTreeSet<u32>,
) -> bool {
    let mut enable = false;
    let all: BTreeSet<u32> = if view.physical {
        G75_ROWS
            .iter()
            .flat_map(|row| row.iter().map(|key| key.0))
            .collect()
    } else {
        view.keys
            .iter()
            .filter(|key| key.index < 128)
            .map(|key| key.index)
            .collect()
    };
    m3::card(ui, p, CardVariant::Outlined, |ui| {
        let hint = if view.interactive {
            "Зажмите кнопку мыши и проведите по клавишам, чтобы выбрать несколько."
        } else if view.by {
            "Сохранённые цвета клавиш. Чтобы менять их по отдельности, включите режим «Цвета отдельных клавиш»."
        } else {
            "Включите подсветку, чтобы красить клавиши."
        };
        m3::card_header(ui, p, "Клавиатура", Some(hint), |ui| {
            if view.layered {
                ui.add_enabled_ui(view.idle, |ui| {
                    let current = *layer;
                    m3::dropdown(
                        ui,
                        p,
                        "key-layer",
                        "Слой",
                        &format!("Слой {}", current + 1),
                        136.0,
                        view.bg,
                        |ui| {
                            for index in 0..view.layers {
                                if m3::menu_item(ui, p, &format!("Слой {}", index + 1), index == current)
                                    .clicked()
                                {
                                    *layer = index;
                                }
                            }
                        },
                    );
                });
            } else if view.by && !view.interactive && view.idle {
                enable = m3::tonal(ui, p, "Включить режим", true).clicked();
            }
        });
        if view.interactive {
            ui.scope(|ui| {
                ui.spacing_mut().interact_size.y = 40.0;
                ui.horizontal_wrapped(|ui| {
                    let count = selected.len();
                    m3::chip(ui, p, &format!("Выбрано: {count}"), count > 0, None);
                    if m3::text(ui, p, "Выбрать все", count < all.len()).clicked() {
                        selected.extend(all.iter().copied());
                    }
                    if m3::text(ui, p, "Снять выделение", count != 0).clicked() {
                        selected.clear();
                    }
                });
            });
        }
        m3::divider(ui, p);
        let mut preview = BTreeSet::new();
        let shown = if view.interactive { &mut *selected } else { &mut preview };
        if view.physical {
            if view.interactive {
                let viewport = ui.available_width();
                if viewport < 660.0 {
                    m3::supporting_text(ui, p, "Прокрутите раскладку вправо, чтобы увидеть остальные клавиши.");
                    ui.scope(|ui| {
                        ui.spacing_mut().scroll.floating = false;
                        ui.set_max_width(viewport);
                        ScrollArea::horizontal()
                            .id_salt("g75-keyboard")
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                render_g75(ui, p, 660.0, colors, shown, true);
                            });
                    });
                } else {
                    render_g75(ui, p, viewport, colors, shown, true);
                }
            } else {
                let width = ui.available_width();
                render_g75(ui, p, width, colors, shown, false);
            }
        } else {
            let mut displayed = BTreeSet::new();
            let mut hits = KeyHits::default();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(SPACE_4);
                for key in view
                    .keys
                    .iter()
                    .filter(|key| key.index < 128 && displayed.insert(key.index))
                {
                    render_key(
                        ui,
                        p,
                        &key.name,
                        key.index,
                        56.0,
                        colors,
                        shown,
                        &mut hits,
                        view.interactive,
                    );
                }
            });
            if view.interactive {
                hits.apply(ui, shown);
            }
        }
    });
    enable
}

fn performance_rows(
    ui: &mut Ui,
    p: &Palette,
    current: PerformanceSettings,
    draft: &mut PerformanceSettings,
) {
    ui.spacing_mut().item_spacing.y = theme::SPACE_2;

    let timer = draft.sleep_timer.or(current.sleep_timer);
    let mut never = timer.is_some_and(|timer| timer.steps() == 0);
    let mut steps = timer
        .filter(|timer| timer.steps() > 0)
        .or(current.sleep_timer.filter(|timer| timer.steps() > 0))
        .map_or(2, SleepTimer::steps);
    let details = if timer.is_some() {
        "Только в беспроводном режиме."
    } else {
        "Текущее время сна неизвестно."
    };
    let delay_changed = performance_segment(ui, p, true, false, |ui| {
        m3::setting_control(ui, p, "Таймер сна", details, |ui| {
            m3::Slider::new("Таймер сна", &mut steps, 1, SleepTimer::MAX_STEPS, "")
                .size(SliderSize::XSmall)
                .value_text(if never { |_| "\u{2014}".into() } else { sleep_timer_label })
                .inline_value(96.0)
                .enabled(!never)
                .show(ui, p)
                .changed()
        })
    });
    let never_changed = performance_segment(ui, p, false, false, |ui| {
        m3::switch_row(ui, p, "Не переходить в сон", None, &mut never).changed()
    });
    if delay_changed || never_changed {
        draft.sleep_timer = SleepTimer::from_steps(if never { 0 } else { steps })
            .filter(|timer| Some(*timer) != current.sleep_timer);
    }

    performance_segment(ui, p, false, false, |ui| {
        m3::setting_control(
            ui,
            p,
            "Частота опроса",
            "Как часто клавиатура передаёт данные компьютеру.",
            |ui| {
                let rate = draft.polling_rate.or(current.polling_rate);
                let selected = PollingRate::ALL.iter().position(|item| Some(*item) == rate);
                let labels = PollingRate::ALL.map(PollingRate::label);
                if let Some(index) = m3::connected_group(
                    ui,
                    p,
                    &labels,
                    selected.unwrap_or(usize::MAX),
                    m3::GroupSelection::Highlight,
                ) {
                    let rate = Some(PollingRate::ALL[index]);
                    draft.polling_rate = rate.filter(|_| rate != current.polling_rate);
                }
            },
        );
    });

    performance_segment(ui, p, false, true, |ui| {
        let latency = draft.ultra_low_latency.or(current.ultra_low_latency);
        let mut enabled = latency.unwrap_or_default();
        let details = if latency.is_some() {
            "Режим минимальной задержки ввода"
        } else {
            "Текущее состояние неизвестно."
        };
        if m3::switch_row(ui, p, "Сверхнизкая задержка", Some(details), &mut enabled).changed() {
            draft.ultra_low_latency =
                Some(enabled).filter(|_| Some(enabled) != current.ultra_low_latency);
        }
    });
}

fn performance_segment<R>(
    ui: &mut Ui,
    p: &Palette,
    first: bool,
    last: bool,
    contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    Frame::none()
        .fill(p.surface_container_low)
        .rounding(m3::segment_rounding(first, last))
        .inner_margin(Margin::symmetric(SPACE_16, SPACE_8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            contents(ui)
        })
        .inner
}

fn sleep_timer_label(steps: u32) -> String {
    let minutes = steps / 2;
    if steps % 2 == 0 {
        format!("{minutes} {}", i18n::tr("мин"))
    } else if minutes == 0 {
        format!("30 {}", i18n::tr("с"))
    } else {
        format!("{minutes} {} 30 {}", i18n::tr("мин"), i18n::tr("с"))
    }
}

fn color_controls(ui: &mut Ui, p: &Palette, form: &mut LightingForm, by: bool) -> bool {
    let mut edited = false;
    let mut random = form.color_index == 255;
    let label = if by {
        "Многоцветный режим"
    } else {
        "Случайный цвет"
    };
    if m3::switch_row(ui, p, label, Some("Эффект сам выбирает цвета"), &mut random).changed()
    {
        form.color_index = if random { 255 } else { 0 };
        edited = true;
    }
    ui.add_enabled_ui(!random, |ui| {
        edited |= m3::color_picker(ui, p, "lighting-color", &mut form.color);
        ui.label(theme::text(
            hex_rgb(form.color),
            Type::BodyMedium,
            p.on_surface_variant,
        ));
    });
    edited
}

fn metric(ui: &mut Ui, p: &Palette, label: &str, value: usize) {
    ui.spacing_mut().item_spacing.y = SPACE_4;
    ui.label(theme::text(
        value.to_string(),
        Type::HeadlineMediumEmphasized,
        p.primary,
    ));
    m3::supporting_text(ui, p, label);
}

/// Label / value row (40 dp) used in summary cards.
fn kv_row(ui: &mut Ui, p: &Palette, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.set_min_height(32.0);
        ui.add(
            egui::Label::new(theme::text(label, Type::BodyMedium, p.on_surface_variant)).truncate(),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(egui::Label::new(theme::text(value, Type::LabelLarge, p.on_surface)).truncate())
                .on_hover_text(i18n::tr(value));
        });
    });
}

/// Status row with a leading check / cross icon (40 dp).
fn status_row(ui: &mut Ui, p: &Palette, label: &str, ok: bool, value: &str) -> egui::Response {
    Frame::none()
        .fill(p.surface_container_low)
        .rounding(theme::RADIUS_SM)
        .inner_margin(Margin::symmetric(SPACE_16, SPACE_4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(40.0);
                ui.spacing_mut().item_spacing.x = SPACE_12;
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::hover());
                let (icon, color) = if ok {
                    (Icon::Check, p.tertiary)
                } else {
                    (Icon::Close, p.error)
                };
                m3::paint_icon(ui.painter(), rect, icon, color);
                ui.label(theme::text(label, Type::BodyMedium, p.on_surface));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(theme::text(value, Type::BodyMedium, p.on_surface_variant))
                            .truncate(),
                    );
                });
            });
        })
        .response
}

impl App {
    fn show(&mut self, ctx: &egui::Context) -> f32 {
        self.disclosure_closing = false;
        let p = Palette::for_mode(self.mode);
        let class = WindowClass::from_width(ctx.screen_rect().width());
        self.navigation(ctx, &p, class);
        let bar = self.top_bar(ctx, &p, class);
        let margin = class.margin();
        let chrome_width = if class == WindowClass::Compact {
            0.0
        } else if wide_rail(ctx) {
            theme::WIDE_RAIL_WIDTH
        } else {
            theme::RAIL_WIDTH
        };
        let content_width = (ctx.screen_rect().width() - chrome_width - margin * 2.0)
            .max(0.0)
            .min(theme::CONTENT_WIDTH);
        let overflow = egui::CentralPanel::default()
            .frame(Frame::none().fill(p.surface))
            .show(ctx, |ui| {
                let view = self.view;
                let output = ScrollArea::vertical()
                    .id_salt(view as u8)
                    .auto_shrink([false; 2])
                    .show_viewport(ui, |ui, viewport| {
                        Frame::none()
                            .inner_margin(Margin {
                                left: margin,
                                right: margin,
                                top: margin,
                                bottom: margin,
                            })
                            .show(ui, |ui| {
                                m3::centered(ui, content_width, |ui| {
                                    ui.spacing_mut().item_spacing.y = SPACE_24;
                                    self.page_intro(ui, &p, class);
                                    match view {
                                        View::Device => self.device_view(ui, &p),
                                        View::Lighting => self.lighting_view(ui, &p),
                                        View::Profiles => self.profiles_view(ui, &p),
                                        View::Diagnostics => self.diagnostics_view(ui, &p),
                                    }
                                });
                            });
                        settle_disclosure_scroll(ui, viewport, self.disclosure_closing);
                    });
                self.scrolled = output.state.offset.y > 0.5;
                output.content_size.x - output.inner_rect.width()
            })
            .inner;
        if self.busy {
            egui::Area::new(egui::Id::new("working_progress"))
                .order(egui::Order::Foreground)
                .interactable(false)
                .fixed_pos(egui::pos2(bar.left(), bar.bottom() - 4.0))
                .show(ctx, |ui| m3::indeterminate_progress(ui, &p, bar.width()));
        }
        self.snackbar(ctx, &p, class);
        overflow
    }
}

#[derive(Clone, Copy)]
enum DisclosureScroll {
    Held,
    Settling { from: f32, started: f64 },
}

fn settle_disclosure_scroll(ui: &mut Ui, viewport: egui::Rect, closing: bool) {
    let id = ui.id().with("disclosure-scroll");
    let offset = viewport.top();
    let natural_max = (ui.min_size().y - viewport.height()).max(0.0);
    let duration = theme::motion_duration(ui.ctx(), theme::MOTION_DISCLOSURE);
    if offset <= natural_max + 0.5 || duration == 0.0 {
        ui.data_mut(|data| data.remove::<DisclosureScroll>(id));
        return;
    }
    let previous = ui.data(|data| data.get_temp::<DisclosureScroll>(id));
    let (maximum, state) = if closing {
        // Keep the scroll area from clamping the offset while the card shrinks.
        (offset, DisclosureScroll::Held)
    } else {
        let now = ui.input(|input| input.time);
        let (from, started) = match previous {
            Some(DisclosureScroll::Held) => (offset, now),
            Some(DisclosureScroll::Settling { from, started }) => (from, started),
            None => return,
        };
        let t = ((now - started) as f32 / duration).clamp(0.0, 1.0);
        if t >= 1.0 {
            ui.data_mut(|data| data.remove::<DisclosureScroll>(id));
            ui.ctx().request_repaint();
            return;
        }
        let eased = t * t * (3.0 - 2.0 * t);
        let ceiling = egui::lerp(from..=natural_max, eased);
        (ceiling.min(offset), DisclosureScroll::Settling { from, started })
    };
    ui.expand_to_include_y(ui.min_rect().top() + viewport.height() + maximum);
    ui.data_mut(|data| data.insert_temp(id, state));
    ui.ctx().request_repaint();
}

fn wide_rail(ctx: &egui::Context) -> bool {
    ctx.screen_rect().width() >= 1024.0
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        Palette::for_mode(self.mode)
            .surface
            .to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.receive(ctx);
        self.auto_connect();
        if !self.busy
            && self.device.is_some()
            && !self.catalog_attempted
            && self.catalog.as_ref().is_none_or(CatalogStatus::is_stale)
        {
            self.catalog_attempted = true;
            self.start(Job::RefreshCatalog);
        }
        if std::env::var("MCHOSE_TOGGLE").is_ok() { // TMPDEMO
            let t = ctx.input(|i| i.time);
            let want = ((t / 2.0) as u64) % 2 == 1;
            if want != self.advanced_open { self.advanced_open = want; }
            ctx.request_repaint();
        }
        self.show(ctx);
    }
}

const G75_ROWS: &[&[(u32, f32)]] = &[
    &[
        (0, 1.0),
        (6, 1.0),
        (12, 1.0),
        (18, 1.0),
        (24, 1.0),
        (30, 1.0),
        (36, 1.0),
        (42, 1.0),
        (48, 1.0),
        (54, 1.0),
        (60, 1.0),
        (66, 1.0),
        (72, 1.0),
        (78, 1.0),
        (90, 1.0),
    ],
    &[
        (1, 1.0),
        (7, 1.0),
        (13, 1.0),
        (19, 1.0),
        (25, 1.0),
        (31, 1.0),
        (37, 1.0),
        (43, 1.0),
        (49, 1.0),
        (55, 1.0),
        (61, 1.0),
        (67, 1.0),
        (73, 1.0),
        (79, 2.0),
        (91, 1.0),
    ],
    &[
        (2, 1.5),
        (8, 1.0),
        (14, 1.0),
        (20, 1.0),
        (26, 1.0),
        (32, 1.0),
        (38, 1.0),
        (44, 1.0),
        (50, 1.0),
        (56, 1.0),
        (62, 1.0),
        (68, 1.0),
        (74, 1.0),
        (80, 1.5),
        (92, 1.0),
    ],
    &[
        (3, 1.75),
        (9, 1.0),
        (15, 1.0),
        (21, 1.0),
        (27, 1.0),
        (33, 1.0),
        (39, 1.0),
        (45, 1.0),
        (51, 1.0),
        (57, 1.0),
        (63, 1.0),
        (69, 1.0),
        (81, 2.25),
        (93, 1.0),
    ],
    &[
        (4, 2.25),
        (10, 1.0),
        (16, 1.0),
        (22, 1.0),
        (28, 1.0),
        (34, 1.0),
        (40, 1.0),
        (46, 1.0),
        (52, 1.0),
        (58, 1.0),
        (64, 1.0),
        (82, 1.75),
        (88, 1.0),
        (94, 1.0),
    ],
    &[
        (5, 1.25),
        (11, 1.25),
        (17, 1.25),
        (35, 6.25),
        (53, 1.5),
        (59, 1.5),
        (83, 1.0),
        (89, 1.0),
        (95, 1.0),
    ],
];

fn render_g75(
    ui: &mut Ui,
    p: &Palette,
    width: f32,
    colors: &[String],
    selected: &mut BTreeSet<u32>,
    interactive: bool,
) {
    const GAP: f32 = SPACE_4;
    let mut hits = KeyHits::default();
    let unit = (width + GAP) / 16.0;
    ui.spacing_mut().item_spacing = Vec2::splat(GAP);
    ui.set_min_width(width);
    for row in G75_ROWS {
        ui.horizontal(|ui| {
            for &(index, weight) in *row {
                let label = match index {
                    1 => "`",
                    3 => "Caps",
                    4 | 82 => "Shift",
                    5 | 59 => "Ctrl",
                    11 => "Win",
                    17 => "Alt",
                    79 => "Backspace",
                    _ => crate::device::BY_G75_KEYS[index as usize],
                };
                render_key(
                    ui,
                    p,
                    label,
                    index,
                    unit * weight - GAP,
                    colors,
                    selected,
                    &mut hits,
                    interactive,
                );
            }
        });
    }
    if interactive {
        hits.apply(ui, selected);
    }
}

/// Key rectangles of one layout pass; selection is painted by dragging
/// across them: the first key pressed decides whether the stroke selects
/// or deselects, and every key the cursor passes over follows it.
#[derive(Default)]
struct KeyHits {
    rects: Vec<(u32, egui::Rect)>,
    toggled: Vec<u32>,
}

impl KeyHits {
    fn apply(self, ui: &Ui, selected: &mut BTreeSet<u32>) {
        let id = egui::Id::new("key-brush");
        let (pressed, down, pos) = ui.input(|input| {
            (
                input.pointer.primary_pressed(),
                input.pointer.primary_down(),
                input.pointer.interact_pos(),
            )
        });
        let mut changed = false;
        for index in self.toggled {
            changed = true;
            if !selected.remove(&index) {
                selected.insert(index);
            }
        }
        let mut stroke: Option<(bool, egui::Pos2)> = ui.data(|data| data.get_temp(id));
        if pressed {
            stroke = pos
                .filter(|pos| ui.clip_rect().contains(*pos) && ui.is_enabled())
                .and_then(|pos| {
                    self.rects
                        .iter()
                        .find(|(_, rect)| rect.contains(pos))
                        .map(|(index, _)| (!selected.contains(index), pos))
                });
        }
        if !down {
            stroke = None;
        }
        if let (Some((select, last)), Some(pos)) = (stroke, pos) {
            let steps = ((pos - last).length() / 4.0).ceil().max(1.0) as u32;
            for step in 0..=steps {
                let point = last + (pos - last) * (step as f32 / steps as f32);
                for (index, rect) in &self.rects {
                    if rect.contains(point) && selected.contains(index) != select {
                        changed = true;
                        if select {
                            selected.insert(*index);
                        } else {
                            selected.remove(index);
                        }
                    }
                }
            }
            stroke = Some((select, pos));
        }
        ui.data_mut(|data| match stroke {
            Some(stroke) => data.insert_temp(id, stroke),
            None => data.remove::<(bool, egui::Pos2)>(id),
        });
        if changed || stroke.is_some() {
            ui.ctx().request_repaint();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_key(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    index: u32,
    width: f32,
    colors: &[String],
    selected: &BTreeSet<u32>,
    hits: &mut KeyHits,
    interactive: bool,
) {
    let color = colors
        .get(index as usize)
        .and_then(|value| parse_rgb(value))
        .map(|[r, g, b]| Color32::from_rgb(r, g, b));
    let resp = m3::keycap(
        ui,
        p,
        label,
        index,
        color,
        selected.contains(&index),
        width,
        !interactive,
    );
    hits.rects.push((index, resp.rect));
    if resp.has_focus()
        && ui.input(|input| {
            input.key_pressed(egui::Key::Space) || input.key_pressed(egui::Key::Enter)
        })
    {
        hits.toggled.push(index);
    }
}

fn load_texture(ctx: &egui::Context, name: &str, bytes: &[u8]) -> Option<TextureHandle> {
    let image = image::load_from_memory(bytes)
        .ok()?
        .thumbnail(960, 540)
        .to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    let pixels = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    Some(ctx.load_texture(name, pixels, egui::TextureOptions::LINEAR))
}

fn device_row(
    ui: &mut Ui,
    p: &Palette,
    row: &DeviceRow,
    rounding: egui::Rounding,
    connected: bool,
    idle: bool,
) -> bool {
    let mut connect = false;
    let name = row.model_name.as_deref().unwrap_or(&row.name);
    let connection = if row.by_wired { "USB · " } else { "" };
    let info = format!("{connection}{} · {}:{}", row.node, row.vid_hex, row.pid_hex);
    let fill = if connected {
        p.secondary_container
    } else {
        p.surface_container_high
    };
    Frame::none()
        .fill(fill)
        .rounding(rounding)
        .inner_margin(Margin::symmetric(SPACE_16, 0.0))
        .show(ui, |ui| {
            m3::list_item(
                ui,
                p,
                |ui| {
                    let (bg, fg) = if connected {
                        (p.primary, p.on_primary)
                    } else {
                        (p.surface_container_highest, p.on_surface_variant)
                    };
                    m3::avatar(ui, bg, fg, Icon::Usb);
                },
                name,
                Some(&info),
                |ui| {
                    if connected {
                        m3::list_status(ui, Icon::Check, "Подключено", p.on_secondary_container);
                    } else if row.accessible {
                        connect = m3::outline(ui, p, "Подключить", idle).clicked();
                    } else {
                        m3::list_status(ui, Icon::Warning, "Нет доступа", p.error);
                    }
                },
            );
        });
    connect
}

fn parse_rgb(color: &str) -> Option<[u8; 3]> {
    let color = color.strip_prefix('#').unwrap_or(color);
    if color.len() != 6 || !color.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(color, 16).ok()?;
    let [_, r, g, b] = value.to_be_bytes();
    Some([r, g, b])
}

fn hex_rgb([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

#[cfg(test)]
#[path = "app_ui_tests.rs"]
mod ui_tests;
