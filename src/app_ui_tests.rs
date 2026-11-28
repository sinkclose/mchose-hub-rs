use std::sync::mpsc;

use super::*;
use crate::catalog::PresetKey;
use crate::device::{BaseState, DeviceIdentity};
use crate::permissions::{PermissionDevice, PermissionReport};
use crate::worker::{ModelDto, ProfilesDto};

fn zone(name: &str, brightness: u32) -> ZoneLight {
    ZoneLight {
        zone: name.into(),
        effect: 1,
        brightness,
        speed: 2,
        direction: 0,
        color_index: 0,
        enabled: true,
        color: "#FFFFFF".into(),
    }
}

fn snapshot(family: Family) -> Box<Snapshot> {
    let name = if family == Family::By {
        "MCHOSE G75 Pro"
    } else {
        "MCHOSE Keyboard with a long model name"
    };
    Box::new(Snapshot {
        identity: DeviceIdentity {
            vid: 0x41e4,
            pid: 0x2001,
            vid_hex: "41e4".into(),
            pid_hex: "2001".into(),
            name: name.into(),
            serial: None,
            path: "/dev/hidraw1".into(),
            usb_revision: Some(0x3001),
        },
        family,
        firmware: None,
        base: Some(BaseState {
            battery: Some(81),
            charging: Some(true),
            ..Default::default()
        }),
        active: 0,
        profiles: ProfilesDto {
            active: 0,
            length: 2,
            order: vec![0, 1],
            names: vec!["Работа".into(), "Игры".into()],
        },
        by_profiles: Some(vec!["Работа".into()]),
        lighting: vec![zone("main", 4), zone("side", 3)],
        performance: Some(PerformanceSettings::default()),
        model: ModelDto {
            name: name.into(),
            desc: None,
            images: vec![],
        },
        keys: (0..82)
            .map(|index| PresetKey {
                index,
                name: format!("Кл. {index}"),
                key_type: 0,
            })
            .collect(),
        key_layers: 2,
        preset_key: Some("example-preset-with-a-long-identifier".into()),
        preset_url: None,
        preset_cached: true,
        feat_support: None,
        precision: None,
        switch_options: None,
    })
}

fn frame(
    ctx: &egui::Context,
    width: f32,
    events: Vec<egui::Event>,
    app: &mut App,
) -> egui::FullOutput {
    let mut overflow = 0.0;
    let output = ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(width, 480.0),
            )),
            events,
            ..Default::default()
        },
        |ctx| {
            overflow = app.show(ctx);
        },
    );
    if overflow > 1.0 {
        let mut widest: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) => Some((rect.rect.right(), rect.rect.left(), rect.rect.width(), format!("fill {:?} stroke {:?} round {:?}", rect.fill, rect.stroke, rect.rounding))),
                egui::Shape::Text(text) => Some((text.pos.x + text.galley.rect.width(), text.pos.x, text.galley.rect.width(), "text".to_owned())),
                _ => None,
            })
            .collect();
        widest.sort_by(|a, b| b.0.total_cmp(&a.0));
        panic!(
            "{:?} at {width} dp overflows by {overflow} dp; widest right/left/width: {:?}",
            app.view,
            &widest[..widest.len().min(8)]
        );
    }
    output
}

#[test]
fn auto_connect_prefers_accessible_by_usb_over_the_receiver() {
    let ctx = egui::Context::default();
    let receiver = DeviceRow {
        vid: 0x41e4,
        pid: 0x2001,
        vid_hex: "41e4".into(),
        pid_hex: "2001".into(),
        node: "hidraw2".into(),
        name: "MCHOSE 2.4G Wireless".into(),
        accessible: true,
        model_name: None,
        model_image: None,
        usage_page: Some(0xff02),
        by_wired: false,
    };
    for (accessible, expected) in [(true, "hidraw7"), (false, "hidraw2")] {
        let (tx, jobs) = mpsc::channel();
        let (_events, rx) = mpsc::channel();
        let mut app = App::with_channels(&ctx, Mode::Light, tx, rx);
        let wired = DeviceRow {
            vid: 0x258a,
            pid: 0x010c,
            vid_hex: "258a".into(),
            pid_hex: "010c".into(),
            node: "hidraw7".into(),
            name: "BY Tech Gaming Keyboard".into(),
            accessible,
            usage_page: Some(1),
            by_wired: true,
            ..receiver.clone()
        };
        app.status = Some(StatusDto {
            devices: vec![wired, receiver.clone()],
            permission: PermissionReport {
                needs_action: !accessible,
                devices: vec![],
                rule: None,
                rule_path: None,
                pkexec_available: false,
            },
            catalog: None,
        });
        app.auto_connect();
        assert!(matches!(jobs.try_recv(), Ok(Job::Connect(node)) if node == expected));
    }
}

#[test]
fn pages_fit_the_viewport_in_both_themes() {
    for mode in [Mode::Light, Mode::Dark] {
        let ctx = egui::Context::default();
        crate::load_fonts(&ctx);
        theme::apply(&ctx, mode);
        let (tx, _jobs) = mpsc::channel();
        let (_events, rx) = mpsc::channel();
        let mut app = App::with_channels(&ctx, mode, tx, rx);
        app.catalog = Some(CatalogStatus {
            source: "cache".into(),
            fetched_at: 0,
            offline: true,
            models: 30,
            presets: 83,
            firmware_entries: 45,
        });
        app.status = Some(StatusDto {
            devices: vec![DeviceRow {
                vid: 0x41e4,
                pid: 0x2001,
                vid_hex: "41e4".into(),
                pid_hex: "2001".into(),
                node: "hidraw1".into(),
                name: "Compx MCHOSE 2.4G Wireless".into(),
                accessible: true,
                model_name: None,
                model_image: None,
                usage_page: None,
                by_wired: false,
            }],
            permission: PermissionReport {
                needs_action: true,
                devices: vec![PermissionDevice {
                    vid: 0x41e4,
                    pid: 0x2002,
                    name: "MCHOSE USB".into(),
                    node: "hidraw2".into(),
                    accessible: false,
                    rule_installed: false,
                    rule_path: "/etc/udev/rules.d/99-mchose.rules".into(),
                }],
                rule: None,
                rule_path: None,
                pkexec_available: true,
            },
            catalog: None,
        });
        app.log.push(FrameLog {
            at_ms: 0,
            dir: "RX",
            command: 1,
            offset: 0,
            bytes: vec![255; crate::protocol::BY_WIRED_REPORT_LEN],
        });

        for family in [None, Some(Family::By), Some(Family::Glw)] {
            if let Some(family) = family {
                app.update_device(snapshot(family));
                app.advanced_open = true;
            }
            for width in [
                520.0, 599.0, 600.0, 839.0, 840.0, 1023.0, 1024.0, 1440.0, 1700.0,
            ] {
                for (view, _, _) in View::ALL {
                    app.view = view;
                    frame(&ctx, width, vec![], &mut app);
                }
            }
        }
    }
}

#[test]
fn advanced_settings_keep_their_layout_when_sleep_is_disabled() {
    i18n::set(i18n::Lang::Ru);
    let ctx = egui::Context::default();
    crate::load_fonts(&ctx);
    theme::apply(&ctx, Mode::Dark);
    ctx.style_mut(|style| style.animation_time = 0.0);
    let p = Palette::dark();
    let (tx, jobs) = mpsc::channel();
    let (_events, rx) = mpsc::channel();
    let mut app = App::with_channels(&ctx, Mode::Dark, tx, rx);
    let mut device = snapshot(Family::By);
    let performance = device.performance.as_mut().unwrap();
    performance.sleep_timer = SleepTimer::from_steps(6);
    performance.polling_rate = Some(PollingRate::Hz1000);
    app.update_device(device);
    app.advanced_open = true;

    let draw = |app: &mut App, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(810.0, 460.0),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    app.advanced_options(ui, &p);
                });
            },
        )
    };
    let text_center = |output: &egui::FullOutput, label: &str| {
        output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == label => {
                assert!(!text.galley.job.justify);
                Some(text.pos + text.galley.rect.center().to_vec2())
            }
            _ => None,
        })
    };
    let click = |app: &mut App, pos| {
        draw(app, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            draw(
                app,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        draw(app, vec![])
    };

    let before = draw(&mut app, vec![]);
    let details = text_center(&before, "Как часто клавиатура передаёт данные компьютеру.")
        .expect("polling description");
    let delay = text_center(&before, "3 мин").expect("reported sleep delay");
    let toggle = text_center(&before, "Не переходить в сон").expect("never-sleep switch");
    let polling = text_center(&before, "Частота опроса").expect("polling rate row");
    let choice = text_center(&before, "250 Гц").expect("polling option");
    assert!(polling.y < choice.y && choice.y < details.y);
    for rate in PollingRate::ALL {
        let center = text_center(&before, rate.label()).expect(rate.label());
        let fill = if rate == PollingRate::Hz1000 {
            p.secondary
        } else {
            p.surface_container_highest
        };
        assert!(before.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(segment) if segment.fill == fill
                && segment.rect.center().distance(center) <= 1.0
        )));
    }
    let after = click(&mut app, toggle);
    assert_eq!(app.performance_draft.sleep_timer, SleepTimer::from_steps(0));
    assert_eq!(text_center(&after, "Частота опроса"), Some(polling));
    assert!(text_center(&after, "3 мин").is_none());
    click(&mut app, egui::pos2(choice.x, delay.y));
    assert_eq!(app.performance_draft.sleep_timer, SleepTimer::from_steps(0));
    assert!(jobs.try_recv().is_err(), "editing must not send HID jobs");

    let after = click(&mut app, toggle);
    assert_eq!(app.performance_draft, PerformanceSettings::default());
    assert_eq!(text_center(&after, "3 мин"), Some(delay));
    let selected = click(&mut app, choice);
    assert_eq!(app.performance_draft.polling_rate, Some(PollingRate::Hz250));
    assert_eq!(text_center(&selected, "250 Гц"), Some(choice));
}

#[test]
fn lighting_readback_updates_the_saved_zone_without_losing_another_draft() {
    let ctx = egui::Context::default();
    let (tx, _jobs) = mpsc::channel();
    let (events, rx) = mpsc::channel();
    let mut app = App::with_channels(&ctx, Mode::Light, tx, rx);
    app.update_device(snapshot(Family::By));
    for (name, brightness) in [("main", 7), ("side", 9)] {
        let draft = app.lighting_form.get_mut(name).unwrap();
        draft.brightness = brightness;
        draft.edited = true;
    }
    app.lighting_pending = Some("main");
    app.zone = Some("side");
    events
        .send(Evt::Lighting(vec![zone("main", 7), zone("side", 3)]))
        .unwrap();
    app.receive(&ctx);

    assert!(!app.lighting_form["main"].edited);
    assert!(app.lighting_form["side"].edited);
    assert_eq!(app.lighting_form["side"].brightness, 9);
    assert_eq!(app.device.as_ref().unwrap().lighting[0].brightness, 7);
}

#[test]
fn rail_brand_is_centered_in_the_top_bar_at_both_widths() {
    let ctx = egui::Context::default();
    crate::load_fonts(&ctx);
    theme::apply(&ctx, Mode::Dark);
    let p = Palette::dark();
    let (tx, _jobs) = mpsc::channel();
    let (_events, rx) = mpsc::channel();
    let mut app = App::with_channels(&ctx, Mode::Dark, tx, rx);
    for (width, x) in [(800.0, theme::RAIL_WIDTH / 2.0), (1160.0, 36.0)] {
        let output = frame(&ctx, width, vec![], &mut app);
        let mark = output.shapes.iter().find_map(|item| match &item.shape {
            egui::Shape::Rect(mark)
                if mark.fill == p.primary_container && mark.rect.size() == Vec2::splat(40.0) =>
            {
                Some(mark.rect.center())
            }
            _ => None,
        });
        assert_eq!(mark, Some(egui::pos2(x, theme::APP_BAR_HEIGHT / 2.0)));
    }
}

#[test]
fn navigation_selects_a_destination_in_all_three_layouts() {
    for width in [520.0, 954.0, 1160.0] {
        let ctx = egui::Context::default();
        crate::load_fonts(&ctx);
        theme::apply(&ctx, Mode::Light);
        let (tx, jobs) = mpsc::channel();
        let (_events, rx) = mpsc::channel();
        let mut app = App::with_channels(&ctx, Mode::Light, tx, rx);
        let first = frame(&ctx, width, vec![], &mut app);
        let pos = first
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == View::Diagnostics.label() => {
                    Some(text.pos + text.galley.rect.center().to_vec2())
                }
                _ => None,
            })
            .expect("diagnostics destination label");
        let click = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &ctx,
            width,
            vec![egui::Event::PointerMoved(pos), click(true)],
            &mut app,
        );
        frame(&ctx, width, vec![click(false)], &mut app);
        assert_eq!(app.view, View::Diagnostics);
        assert!(matches!(jobs.try_recv(), Ok(Job::ReadLog)));
    }
}

#[test]
fn connected_zone_group_selects_the_same_zone_on_compact_and_wide_windows() {
    for width in [520.0, 1160.0] {
        let ctx = egui::Context::default();
        crate::load_fonts(&ctx);
        theme::apply(&ctx, Mode::Light);
        let (tx, _jobs) = mpsc::channel();
        let (_events, rx) = mpsc::channel();
        let mut app = App::with_channels(&ctx, Mode::Light, tx, rx);
        app.update_device(snapshot(Family::By));
        app.view = View::Lighting;
        for _ in 0..4 {
            frame(&ctx, width, vec![], &mut app);
        }
        let output = frame(&ctx, width, vec![], &mut app);
        let pos = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == ZONE_LABELS[1] => {
                    Some(text.pos + text.galley.rect.center().to_vec2())
                }
                _ => None,
            })
            .expect("side zone label");
        let click = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &ctx,
            width,
            vec![egui::Event::PointerMoved(pos), click(true)],
            &mut app,
        );
        frame(&ctx, width, vec![click(false)], &mut app);
        assert_eq!(app.zone, Some("side"));
    }
}

#[test]
fn wide_page_and_toolbar_share_a_centered_content_column() {
    let ctx = egui::Context::default();
    crate::load_fonts(&ctx);
    let p = Palette::for_mode(Mode::Light);
    let (tx, _jobs) = mpsc::channel();
    let (_events, rx) = mpsc::channel();
    let mut app = App::with_channels(&ctx, Mode::Light, tx, rx);
    let width = 1700.0;
    let output = frame(&ctx, width, vec![], &mut app);
    let full_card = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Rect(shape)
                if shape.rounding.nw == theme::RADIUS_XL
                    && shape.fill == p.surface
                    && shape.rect.width() >= theme::CONTENT_WIDTH - 1.0 =>
            {
                Some(shape.rect)
            }
            _ => None,
        })
        .expect("full-width card");
    let status = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Rect(shape)
                if shape.rounding.nw == theme::RADIUS_SM
                    && shape.stroke.color == p.outline_variant
                    && shape.rect.top() < theme::APP_BAR_HEIGHT =>
            {
                Some(shape.rect)
            }
            _ => None,
        })
        .expect("toolbar status chip");
    assert!((full_card.left() - theme::WIDE_RAIL_WIDTH - (width - full_card.right())).abs() <= 1.0);
    assert!((full_card.left() - status.left()).abs() <= 1.0);
}

#[test]
fn disclosure_hover_follows_the_card_and_the_full_header_is_clickable() {
    let ctx = egui::Context::default();
    crate::load_fonts(&ctx);
    let p = Palette::dark();
    theme::apply(&ctx, Mode::Dark);
    let mut open = false;
    let mut draw = |time, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(520.0, 480.0),
                )),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    m3::disclosure_card(
                        ui,
                        &p,
                        "Настройки",
                        "Дополнительные параметры",
                        &mut open,
                        |ui| {
                            ui.label("Body");
                            ui.add_space(120.0);
                        },
                    );
                });
            },
        )
    };
    let card_rect = |output: &egui::FullOutput| {
        output
            .shapes
            .iter()
            .find_map(|item| match &item.shape {
                egui::Shape::Rect(shape)
                    if shape.fill == p.surface && shape.rounding.nw == theme::RADIUS_XL =>
                {
                    Some((shape.rect, shape.rounding))
                }
                _ => None,
            })
            .expect("card background")
    };
    let (closed, rounding) = card_rect(&draw(0.0, vec![]));
    let pos = egui::pos2(closed.right() - 6.0, closed.center().y);
    draw(0.02, vec![egui::Event::PointerMoved(pos)]);
    let hovered = draw(0.03, vec![]);
    assert!(hovered
        .shapes
        .iter()
        .any(|item| matches!(&item.shape, egui::Shape::Rect(shape)
        if shape.fill != p.surface && shape.fill.a() > 0
            && shape.rect == closed && shape.rounding == rounding)));

    let click = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    draw(0.04, vec![click(true)]);
    let first_open = draw(0.06, vec![click(false)]);
    assert_eq!(card_rect(&first_open).0, closed);
    let open_in_progress = draw(0.20, vec![]);
    let midway = card_rect(&open_in_progress).0;
    let expanded = draw(0.60, vec![]);
    let full = card_rect(&expanded).0;
    assert!(closed.height() < midway.height() && midway.height() < full.height());
    let edge = open_in_progress
        .shapes
        .iter()
        .find_map(|item| match &item.shape {
            egui::Shape::Mesh(mesh)
                if mesh.vertices.len() == 4
                    && mesh.vertices[0].color == Color32::TRANSPARENT
                    && mesh.vertices[2].color == p.surface =>
            {
                Some(mesh.vertices[2].pos.y)
            }
            _ => None,
        })
        .expect("soft edge inside the animated card");
    assert!((edge - (midway.bottom() - SPACE_16)).abs() < 0.1);
    assert!(expanded
        .shapes
        .iter()
        .any(|item| matches!(&item.shape, egui::Shape::Rect(shape)
        if shape.fill == theme::state_layer(p.on_surface, true, false)
            && shape.rect == closed && shape.rounding.nw == theme::RADIUS_XL
            && shape.rounding.sw == 0.0)));
    draw(0.62, vec![click(true)]);
    assert_eq!(card_rect(&draw(0.64, vec![click(false)])).0, full);
    let midway = card_rect(&draw(0.78, vec![])).0;
    assert!(closed.height() < midway.height() && midway.height() < full.height());
    assert_eq!(card_rect(&draw(1.20, vec![])).0, closed);
    assert!(!open);
}

#[test]
fn closing_a_scrolled_disclosure_keeps_its_header_in_place_until_the_body_is_closed() {
    i18n::set(i18n::Lang::Ru);
    let ctx = egui::Context::default();
    crate::load_fonts(&ctx);
    theme::apply(&ctx, Mode::Dark);
    let (tx, _jobs) = mpsc::channel();
    let (_events, rx) = mpsc::channel();
    let mut app = App::with_channels(&ctx, Mode::Dark, tx, rx);
    app.update_device(snapshot(Family::By));
    app.advanced_open = true;
    let mut draw = |time, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(800.0, 1040.0),
                )),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                app.show(ctx);
            },
        )
    };
    let header = |output: &egui::FullOutput| {
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == "Расширенные настройки" => {
                    Some(text.pos + text.galley.rect.center().to_vec2())
                }
                _ => None,
            })
            .expect("advanced settings header")
    };
    let start = header(&draw(0.0, vec![]));
    draw(
        0.02,
        vec![
            egui::Event::PointerMoved(egui::pos2(650.0, 700.0)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -1600.0),
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    for step in 2..40 {
        draw(step as f64 * 0.02, vec![]);
    }
    let pos = header(&draw(0.80, vec![]));
    assert!(pos.y > theme::APP_BAR_HEIGHT && pos.y < start.y - 200.0);
    draw(0.81, vec![egui::Event::PointerMoved(pos)]);
    let click = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    draw(0.82, vec![click(true)]);
    draw(0.84, vec![click(false)]);
    for time in [0.88, 0.92, 0.96, 1.00, 1.04, 1.08] {
        assert!((header(&draw(time, vec![])).y - pos.y).abs() <= 1.0);
    }
    let settling = header(&draw(1.21, vec![])).y;
    let settling_later = header(&draw(1.28, vec![])).y;
    draw(1.35, vec![]);
    let finished = header(&draw(1.36, vec![])).y;
    assert!(
        pos.y - 1.0 <= settling && settling < settling_later && settling_later < finished,
        "header y: {} -> {settling} -> {settling_later} -> {finished}",
        pos.y
    );
}

#[test]
fn tmp_probe_widths() {
    let ctx = egui::Context::default();
    crate::load_fonts(&ctx);
    theme::apply(&ctx, Mode::Dark);
    let (tx, _jobs) = mpsc::channel();
    let (_events, rx) = mpsc::channel();
    let mut app = App::with_channels(&ctx, Mode::Dark, tx, rx);
    app.update_device(snapshot(Family::By));
    app.view = View::Lighting;
    let run = |app: &mut App, t: f64, events: Vec<egui::Event>| ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1160.0, 900.0))), time: Some(t), events, ..Default::default() }, |ctx| { app.show(ctx); });
    let out = run(&mut app, 0.0, vec![]);
    let pos = out.shapes.iter().find_map(|s| match &s.shape { egui::Shape::Text(t) if t.galley.job.text == "Постоянный свет" => Some(t.pos + t.galley.rect.center().to_vec2()), _ => None }).unwrap();
    let click = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    run(&mut app, 0.02, vec![egui::Event::PointerMoved(pos), click(true)]);
    run(&mut app, 0.04, vec![click(false)]);
    for t in [0.06, 0.1, 0.3, 0.6] {
        let out = run(&mut app, t, vec![]);
        let rects: Vec<_> = out.shapes.iter().filter_map(|s| match &s.shape { egui::Shape::Rect(r) if r.rect.width() > 200.0 && r.rect.height() > 30.0 => Some((r.rect.left(), r.rect.right(), r.rect.top(), r.rect.bottom())), _ => None }).collect();
        println!("t={t} {rects:?}");
    }
}

#[test]
fn dragging_across_keys_paints_the_selection_and_a_stroke_on_selected_keys_erases() {
    let ctx = egui::Context::default();
    crate::load_fonts(&ctx);
    let selected = std::cell::RefCell::new(BTreeSet::from([9_u32]));
    let rect = |i: u32| {
        egui::Rect::from_min_size(egui::pos2(10.0 + 50.0 * i as f32, 10.0), Vec2::splat(44.0))
    };
    let frame = |time: f64, events: Vec<egui::Event>| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(400.0, 100.0),
                )),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let hits = KeyHits {
                        rects: (0..6).map(|i| (i, rect(i))).chain([(9, rect(8))]).collect(),
                        toggled: Vec::new(),
                    };
                    hits.apply(ui, &mut selected.borrow_mut());
                });
            },
        );
    };
    let at = |i: u32| rect(i).center();
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(0.0, vec![egui::Event::PointerMoved(at(0))]);
    frame(0.02, vec![button(at(0), true)]);
    frame(0.04, vec![egui::Event::PointerMoved(at(4))]);
    frame(0.06, vec![button(at(4), false)]);
    assert_eq!(*selected.borrow(), BTreeSet::from([0, 1, 2, 3, 4, 9]));

    frame(0.10, vec![egui::Event::PointerMoved(at(2))]);
    frame(0.12, vec![button(at(2), true)]);
    frame(0.14, vec![egui::Event::PointerMoved(at(0))]);
    frame(0.16, vec![button(at(0), false)]);
    assert_eq!(*selected.borrow(), BTreeSet::from([3, 4, 9]));
    frame(0.20, vec![egui::Event::PointerMoved(at(5))]);
    assert_eq!(*selected.borrow(), BTreeSet::from([3, 4, 9]));
}

#[test]
fn calibration_wizard_answers_adjust_the_correction_and_send_a_new_patch() {
    let ctx = egui::Context::default();
    crate::load_fonts(&ctx);
    theme::apply(&ctx, Mode::Dark);
    let (tx, jobs) = mpsc::channel();
    let (_events, rx) = mpsc::channel();
    let mut app = App::with_channels(&ctx, Mode::Dark, tx, rx);
    app.update_device(snapshot(Family::By));
    app.view = View::Lighting;
    let mut wizard = Calibration::new(ColorCorrection::default());
    wizard.backup = Some(Box::new(crate::device::ByLightingProfile {
        performance: vec![0; 128],
        palette: vec![0; 490],
        key_colors: vec![0; 378],
    }));
    app.calibration = Some(wizard);
    let run = |app: &mut App, time: f64, events: Vec<egui::Event>| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1160.0, 3000.0))),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                app.show(ctx);
            },
        )
    };
    let find = |output: &egui::FullOutput, label: &str| {
        output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == label => {
                Some(text.pos + text.galley.rect.center().to_vec2())
            }
            _ => None,
        })
    };
    for step in 0..5 {
        run(&mut app, step as f64 * 0.05, vec![]);
    }
    while jobs.try_recv().is_ok() {}
    app.busy = false;
    let output = run(&mut app, 0.3, vec![]);
    let pos = find(&output, "Синеватый").expect("tint button");
    let click = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    run(&mut app, 0.4, vec![egui::Event::PointerMoved(pos)]);
    run(&mut app, 0.5, vec![click(true)]);
    run(&mut app, 0.6, vec![click(false)]);
    assert_eq!(app.calibration.as_ref().unwrap().working.blue, 80);
    match jobs.try_recv() {
        Ok(Job::CalibrationShow(color)) => assert_eq!(color, "#FFFFCC"),
        _ => panic!("expected a new calibration patch"),
    }
}

#[test]
fn color_picker_popup_edits_the_colour_by_dragging_and_by_hex() {
    let ctx = egui::Context::default();
    crate::load_fonts(&ctx);
    let p = Palette::dark();
    theme::apply(&ctx, Mode::Dark);
    let mut rgb = [137_u8, 214, 197];
    let mut run = |time: f64, events: Vec<egui::Event>, rgb: &mut [u8; 3]| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(700.0, 700.0))),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    m3::color_picker(ui, &p, "test-picker", rgb);
                });
            },
        )
    };
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let output = run(0.0, vec![], &mut rgb);
    let custom = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Circle(circle) if circle.fill == Color32::from_rgb(137, 214, 197) => {
            Some(circle.center)
        }
        _ => None,
    });
    let custom = custom.expect("custom swatch");
    run(0.1, vec![egui::Event::PointerMoved(custom)], &mut rgb);
    run(0.2, vec![button(custom, true)], &mut rgb);
    run(0.3, vec![button(custom, false)], &mut rgb);
    run(0.6, vec![], &mut rgb);
    let output = run(0.7, vec![], &mut rgb);
    let square = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Mesh(mesh) if mesh.vertices.len() == 25 * 13 => Some(mesh.calc_bounds()),
            _ => None,
        })
        .expect("saturation square");
    let start = square.left_top() + Vec2::new(square.width() * 0.2, square.height() * 0.2);
    let end = square.left_top() + Vec2::new(square.width() * 0.9, square.height() * 0.7);
    run(0.8, vec![egui::Event::PointerMoved(start)], &mut rgb);
    run(0.9, vec![button(start, true)], &mut rgb);
    run(1.0, vec![egui::Event::PointerMoved(end)], &mut rgb);
    run(1.1, vec![button(end, false)], &mut rgb);
    let [r, g, b] = rgb;
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    assert!(high.abs_diff(76) <= 3 && low.abs_diff(8) <= 3, "dragged to s=0.9 v=0.3: {rgb:?}");
}

#[test]
fn expressive_slider_springs_smoothly_and_cleans_up_on_release() {
    let ctx = egui::Context::default();
    crate::load_fonts(&ctx);
    let p = Palette::dark();
    theme::apply(&ctx, Mode::Dark);
    let mut value = 0_u32;
    let draw = |time: f64, events: Vec<egui::Event>, val: &mut u32| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(420.0, 200.0),
                )),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    m3::Slider::new("Яркость", val, 0, 100, "%")
                        .icon(Icon::Sun)
                        .show(ui, &p);
                });
            },
        )
    };
    let find_handle = |out: &egui::FullOutput| {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if r.fill == p.primary && (r.rect.height() - 52.0).abs() < 0.5 =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .expect("expressive slider handle")
    };
    let active_segments = |out: &egui::FullOutput| -> Vec<egui::epaint::RectShape> {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if r.fill == p.primary && (r.rect.height() - 40.0).abs() < 0.5 =>
                {
                    Some(r.clone())
                }
                _ => None,
            })
            .collect()
    };
    let has_bubble = |out: &egui::FullOutput| {
        out.shapes.iter().any(|s| {
            matches!(
                &s.shape,
                egui::Shape::Rect(r)
                    if r.rounding.nw == theme::RADIUS_FULL && r.rect.height() >= 30.0 && r.rect.width() >= 36.0
                        && r.fill != p.primary && r.fill != p.secondary_container && r.fill != p.surface
            )
        })
    };

    // At 0%: no active track sliver, 4dp resting handle, no bubble.
    let initial = draw(0.0, vec![], &mut value);
    let h0 = find_handle(&initial);
    assert!(active_segments(&initial).is_empty(), "0% must have no active track sliver");
    assert!((h0.width() - 4.0).abs() < 0.05);
    assert!(!has_bubble(&initial));

    // Press at ~80% along the track: value updates immediately, handle glides via spring.
    let target_pos = egui::pos2(h0.center().x + 300.0, h0.center().y);
    let press = |pressed| egui::Event::PointerButton {
        pos: target_pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    draw(0.016, vec![egui::Event::PointerMoved(target_pos), press(true)], &mut value);
    assert!(value >= 75 && value <= 85, "value updated immediately on press: {value}");

    let mid = draw(0.045, vec![], &mut value);
    let h_mid = find_handle(&mid);
    assert!(
        h_mid.center().x > h0.center().x + 20.0 && h_mid.center().x < target_pos.x - 10.0,
        "handle smoothly interpolates mid-flight: start={} mid={} target={}",
        h0.center().x,
        h_mid.center().x,
        target_pos.x
    );
    assert!(h_mid.width() < 3.2, "handle narrows while pressed: {}", h_mid.width());
    assert!(has_bubble(&mid), "value indicator pill appears while pressed");

    // Settled while still held: active track has 12dp outer corner and 2dp inner corner.
    let held = draw(0.50, vec![], &mut value);
    let h_held = find_handle(&held);
    assert!((h_held.width() - 2.0).abs() < 0.05);
    let active = active_segments(&held);
    assert_eq!(active.len(), 1);
    assert!((active[0].rounding.nw - theme::RADIUS_MD).abs() < 0.05);
    assert!((active[0].rounding.ne - 2.0).abs() < 0.05);

    // Release pointer: bubble closes and handle springs back to 4dp, while keyboard arrows still work.
    draw(0.52, vec![press(false)], &mut value);
    let released = draw(1.10, vec![], &mut value);
    let h_rel = find_handle(&released);
    assert!((h_rel.width() - 4.0).abs() < 0.05, "handle returns to 4dp after release");
    assert!(!has_bubble(&released), "bubble closes after pointer release");

    let before_key = value;
    draw(
        1.12,
        vec![egui::Event::Key {
            key: egui::Key::ArrowRight,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        &mut value,
    );
    assert_eq!(value, before_key + 1, "arrow key increments focused slider");
}

#[test]
fn centered_slider_has_zero_active_segment_at_anchor_and_grows_bidirectionally() {
    let ctx = egui::Context::default();
    crate::load_fonts(&ctx);
    let p = Palette::light();
    theme::apply(&ctx, Mode::Light);
    let render = |val: u32, t: f64| {
        let mut v = val;
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(400.0, 160.0),
                )),
                time: Some(t),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    m3::Slider::new("Усиление", &mut v, 0, 200, "%")
                        .size(SliderSize::Small)
                        .centered(100)
                        .show(ui, &p);
                });
            },
        )
    };
    let count_active = |out: &egui::FullOutput| {
        out.shapes
            .iter()
            .filter(|s| {
                matches!(
                    &s.shape,
                    egui::Shape::Rect(r) if r.fill == p.primary && (r.rect.height() - 24.0).abs() < 0.5
                )
            })
            .count()
    };
    assert_eq!(count_active(&render(100, 0.0)), 0, "no active bar at neutral 100%");
    assert_eq!(count_active(&render(170, 0.6)), 1, "active bar appears above 100%");
    assert_eq!(count_active(&render(30, 1.2)), 1, "active bar appears below 100%");
}

#[test]
fn english_ui_shows_no_russian_text_and_still_fits() {
    crate::i18n::set(crate::i18n::Lang::En);
    let ctx = egui::Context::default();
    crate::load_fonts(&ctx);
    theme::apply(&ctx, Mode::Dark);
    let (tx, _jobs) = mpsc::channel();
    let (_events, rx) = mpsc::channel();
    let mut app = App::with_channels(&ctx, Mode::Dark, tx, rx);
    app.catalog = Some(CatalogStatus {
        source: "cache".into(),
        fetched_at: 0,
        offline: true,
        models: 30,
        presets: 83,
        firmware_entries: 45,
    });
    app.log.push(FrameLog {
        at_ms: 0,
        dir: "RX",
        command: 1,
        offset: 0,
        bytes: vec![255; 64],
    });
    let mut texts = std::collections::BTreeSet::new();
    for family in [None, Some(Family::By), Some(Family::Glw)] {
        if let Some(family) = family {
            app.update_device(snapshot(family));
            app.advanced_open = true;
            app.correction_open = true;
        }
        for width in [520.0, 840.0, 1440.0] {
            for (view, _, _) in View::ALL {
                app.view = view;
                for _ in 0..3 {
                    let output = frame(&ctx, width, vec![], &mut app);
                    for shape in output.shapes {
                        if let egui::Shape::Text(text) = shape.shape {
                            texts.insert(text.galley.job.text.clone());
                        }
                    }
                }
            }
        }
    }
    assert!(texts.len() > 40, "only {} texts drawn", texts.len());
    assert!(texts.contains("Lighting") && texts.contains("Diagnostics"));
    let russian: Vec<_> = texts
        .iter()
        .filter(|text| text.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c)))
        .filter(|text| !text.starts_with("Кл. ") && !["Работа", "Игры"].contains(&text.as_str()))
        .collect();
    assert!(russian.is_empty(), "untranslated: {russian:?}");
}

#[test]
fn connected_group_labels_do_not_move_during_selection_or_reduced_motion() {
    let ctx = egui::Context::default();
    crate::load_fonts(&ctx);
    let p = Palette::for_mode(Mode::Light);
    theme::apply(&ctx, Mode::Light);
    let draw = |time: f64, selected: usize| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(420.0, 120.0),
                )),
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    m3::connected_group(
                        ui,
                        &p,
                        &["Main", "Side"],
                        selected,
                        m3::GroupSelection::Checkmark,
                    );
                });
            },
        )
    };
    let positions = |out: &egui::FullOutput| {
        ["Main", "Side"].map(|label| {
            out.shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text == label => Some(text.pos),
                    _ => None,
                })
                .expect(label)
        })
    };
    let before = positions(&draw(0.0, 0));
    let intermediate = positions(&draw(0.04, 1));
    let settled = positions(&draw(0.60, 1));
    assert_eq!(before, intermediate);
    assert_eq!(before, settled);

    ctx.style_mut(|style| style.animation_time = 0.0);
    let reduced_before = positions(&draw(1.0, 0));
    let reduced_after = positions(&draw(1.04, 1));
    assert_eq!(reduced_before, reduced_after);
}

#[test]
fn filter_chip_label_does_not_move_during_selection_press_or_reduced_motion() {
    let ctx = egui::Context::default();
    crate::load_fonts(&ctx);
    let p = Palette::for_mode(Mode::Light);
    theme::apply(&ctx, Mode::Light);
    let draw = |time: f64, selected: bool, events: Vec<egui::Event>| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(280.0, 100.0),
                )),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    m3::filter_chip(ui, &p, "Static", selected, 220.0);
                });
            },
        )
    };
    let label = |out: &egui::FullOutput| {
        out.shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == "Static" => {
                    Some((text.pos, text.pos + text.galley.rect.center().to_vec2()))
                }
                _ => None,
            })
            .expect("chip label")
    };
    let initial = draw(0.0, false, vec![]);
    let (before, center) = label(&initial);
    assert!(initial.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Rect(chip) if chip.rect.width() >= 219.0
            && chip.rect.center().distance(center) <= 1.0
    )));
    let press = |pressed| egui::Event::PointerButton {
        pos: center,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let pressed = label(&draw(
        0.02,
        false,
        vec![egui::Event::PointerMoved(center), press(true)],
    ))
    .0;
    assert_eq!(before, pressed, "press shape animation must not move the label");
    draw(0.04, false, vec![press(false)]);

    let intermediate = label(&draw(0.08, true, vec![])).0;
    let settled = label(&draw(0.60, true, vec![])).0;
    assert_eq!(before, intermediate);
    assert_eq!(before, settled);

    ctx.style_mut(|style| style.animation_time = 0.0);
    let reduced_before = label(&draw(1.0, false, vec![])).0;
    let reduced_after = label(&draw(1.04, true, vec![])).0;
    assert_eq!(reduced_before, reduced_after);
}
