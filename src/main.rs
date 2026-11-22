mod app;
mod by_profiles;
mod calibration;
mod catalog;
mod color;
mod device;
mod hid;
mod i18n;
mod permissions;
mod protocol;
mod theme;
mod tray;
mod widgets;
mod worker;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use egui::{FontData, FontDefinitions, FontFamily};

fn load_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let default = fonts.families[&FontFamily::Proportional].clone();
    let regular = [
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/liberation/LiberationSans-Regular.ttf",
        "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
    ];
    let medium = [
        "/usr/share/fonts/TTF/Roboto-Medium.ttf",
        "/usr/share/fonts/noto/NotoSans-Medium.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Medium.ttf",
    ];
    let bold = [
        "/usr/share/fonts/noto/NotoSans-Bold.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
        "/usr/share/fonts/noto/NotoSans-Medium.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Medium.ttf",
        "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/liberation/LiberationSans-Bold.ttf",
        "/usr/share/fonts/truetype/liberation2/LiberationSans-Bold.ttf",
    ];
    for (name, paths) in [
        ("system-regular", regular.as_slice()),
        ("system-medium", medium.as_slice()),
        ("system-bold", bold.as_slice()),
    ] {
        if let Some(bytes) = paths.iter().find_map(|path| std::fs::read(path).ok()) {
            fonts
                .font_data
                .insert(name.into(), FontData::from_owned(bytes));
        }
    }
    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    if fonts.font_data.contains_key("system-regular") {
        proportional.insert(0, "system-regular".into());
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("system-regular".into());
    }
    let mut medium_fonts = fonts.families[&FontFamily::Proportional].clone();
    if fonts.font_data.contains_key("system-medium") {
        medium_fonts.insert(0, "system-medium".into());
    }
    fonts.families.insert(theme::medium_family(), medium_fonts);
    let mut bold_fonts = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or(default);
    if fonts.font_data.contains_key("system-bold") {
        bold_fonts.insert(0, "system-bold".into());
    }
    fonts.families.insert(theme::bold_family(), bold_fonts);
    ctx.set_fonts(fonts);
}

struct Hosted(Rc<RefCell<Option<app::App>>>);

impl eframe::App for Hosted {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        self.0
            .borrow()
            .as_ref()
            .map_or(visuals.panel_fill.to_normalized_gamma_f32(), |app| {
                eframe::App::clear_color(app, visuals)
            })
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if let Some(app) = self.0.borrow_mut().as_mut() {
            eframe::App::update(app, ctx, frame);
        }
    }
}

/// winit only destroys a dropped Wayland window on the next event-loop pass,
/// which never comes while the app sits in the tray. Running the loop once
/// more with an unmapped throwaway window flushes the closed one.
fn flush_closed_window() {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("mchose-hub-rs")
            .with_visible(false)
            .with_inner_size([1.0, 1.0]),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "MCHOSE Hub",
        options,
        Box::new(|_| Err("closing to tray".into())),
    );
}

/// The window is destroyed when it is closed and the process keeps running
/// in the tray (Wayland cannot hide a window, so it is recreated on demand).
fn main() -> eframe::Result {
    i18n::init();
    let (shell, open_rx) = tray::Shell::new();
    let channels = Rc::new(RefCell::new(Some(worker::spawn(shell.clone()))));
    let app: Rc<RefCell<Option<app::App>>> = Rc::new(RefCell::new(None));
    let idle_ctx = egui::Context::default();

    loop {
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_app_id("mchose-hub-rs")
                .with_inner_size([1160.0, 820.0])
                .with_min_inner_size([520.0, 460.0]),
            ..Default::default()
        };
        let (shell_in, channels_in, app_in) = (shell.clone(), channels.clone(), app.clone());
        eframe::run_native(
            "MCHOSE Hub",
            options,
            Box::new(move |cc| {
                load_fonts(&cc.egui_ctx);
                shell_in.attach(cc.egui_ctx.clone());
                let mut slot = app_in.borrow_mut();
                match (slot.as_mut(), channels_in.borrow_mut().take()) {
                    (_, Some((tx, rx))) => *slot = Some(app::App::new(&cc.egui_ctx, tx, rx)),
                    (Some(app), None) => app.attach(&cc.egui_ctx),
                    (None, None) => unreachable!("worker channels are created once"),
                }
                drop(slot);
                Ok(Box::new(Hosted(app_in)))
            }),
        )?;
        shell.detach();
        flush_closed_window();
        if !shell.tray_ready() {
            eprintln!("tray unavailable: exiting");
            return Ok(());
        }
        while open_rx.try_recv().is_ok() {}
        loop {
            match open_rx.recv_timeout(Duration::from_millis(500)) {
                Ok(()) => break,
                Err(RecvTimeoutError::Timeout) => {
                    if let Some(app) = app.borrow_mut().as_mut() {
                        app.background(&idle_ctx);
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
        }
    }
}
