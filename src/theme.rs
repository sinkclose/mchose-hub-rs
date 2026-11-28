//! Material Design 3 theming: colour roles, type scale, shape and state layers.

use egui::epaint::Shadow;
use egui::{Color32, FontFamily, FontId, Margin, RichText, Rounding, Stroke, Vec2};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Light,
    Dark,
}

impl Mode {
    pub fn toggled(self) -> Self {
        match self {
            Mode::Light => Mode::Dark,
            Mode::Dark => Mode::Light,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub primary: Color32,
    pub on_primary: Color32,
    pub primary_container: Color32,
    pub on_primary_container: Color32,
    pub secondary: Color32,
    pub on_secondary: Color32,
    pub secondary_container: Color32,
    pub on_secondary_container: Color32,
    pub tertiary: Color32,
    pub tertiary_container: Color32,
    pub on_tertiary_container: Color32,
    pub error: Color32,
    pub on_error: Color32,
    pub error_container: Color32,
    pub on_error_container: Color32,
    pub surface: Color32,
    pub on_surface: Color32,
    pub surface_variant: Color32,
    pub on_surface_variant: Color32,
    pub surface_container_lowest: Color32,
    pub surface_container_low: Color32,
    pub surface_container: Color32,
    pub surface_container_high: Color32,
    pub surface_container_highest: Color32,
    pub outline: Color32,
    pub outline_variant: Color32,
    pub inverse_surface: Color32,
    pub inverse_on_surface: Color32,
    pub inverse_primary: Color32,
}

impl Palette {
    pub fn light() -> Self {
        Self {
            primary: rgb(0x98471F),
            on_primary: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            primary_container: rgb(0xFFDBC8),
            on_primary_container: rgb(0x341100),
            secondary: rgb(0x70584B),
            on_secondary: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            secondary_container: rgb(0xFCDECE),
            on_secondary_container: rgb(0x29180F),
            tertiary: rgb(0x426752),
            tertiary_container: rgb(0xC5EDD3),
            on_tertiary_container: rgb(0x0E281C),
            error: Color32::from_rgb(0xB3, 0x26, 0x1E),
            on_error: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            error_container: Color32::from_rgb(0xF9, 0xDE, 0xDC),
            on_error_container: Color32::from_rgb(0x41, 0x0E, 0x0B),
            surface: rgb(0xFFF8F4),
            on_surface: rgb(0x231A16),
            surface_variant: rgb(0xF2DFD5),
            on_surface_variant: rgb(0x55443B),
            surface_container_lowest: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            surface_container_low: rgb(0xFBF0EA),
            surface_container: rgb(0xF6EBE5),
            surface_container_high: rgb(0xF0E5DE),
            surface_container_highest: rgb(0xEAE0D9),
            outline: rgb(0x86746A),
            outline_variant: rgb(0xD8C5BA),
            inverse_surface: rgb(0x392E29),
            inverse_on_surface: rgb(0xFFF0E8),
            inverse_primary: rgb(0xFFB692),
        }
    }

    pub fn dark() -> Self {
        Self {
            primary: rgb(0xFFB692),
            on_primary: rgb(0x552005),
            primary_container: rgb(0x783511),
            on_primary_container: rgb(0xFFDBC8),
            secondary: rgb(0xDFC2B3),
            on_secondary: rgb(0x3F2C22),
            secondary_container: rgb(0x574237),
            on_secondary_container: rgb(0xFCDECE),
            tertiary: rgb(0xA9D1B8),
            tertiary_container: rgb(0x2A4E3B),
            on_tertiary_container: rgb(0xC5EDD3),
            error: Color32::from_rgb(0xF2, 0xB8, 0xB5),
            on_error: Color32::from_rgb(0x60, 0x14, 0x10),
            error_container: Color32::from_rgb(0x8C, 0x1D, 0x18),
            on_error_container: Color32::from_rgb(0xF9, 0xDE, 0xDC),
            surface: rgb(0x1B1411),
            on_surface: rgb(0xF4E5DD),
            surface_variant: rgb(0x534239),
            on_surface_variant: rgb(0xDCC8BC),
            surface_container_lowest: rgb(0x160F0D),
            surface_container_low: rgb(0x231B17),
            surface_container: rgb(0x281F1B),
            surface_container_high: rgb(0x332924),
            surface_container_highest: rgb(0x3E332D),
            outline: rgb(0xA69387),
            outline_variant: rgb(0x55443B),
            inverse_surface: rgb(0xF4E5DD),
            inverse_on_surface: rgb(0x392E29),
            inverse_primary: rgb(0x98471F),
        }
    }

    pub fn for_mode(mode: Mode) -> Self {
        match mode {
            Mode::Light => Self::light(),
            Mode::Dark => Self::dark(),
        }
    }
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub fn medium_family() -> FontFamily {
    FontFamily::Name("m3-medium".into())
}

pub fn bold_family() -> FontFamily {
    FontFamily::Name("m3-bold".into())
}

/// The M3 type scale (sizes in dp, line heights are handled by egui).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Type {
    DisplayMediumEmphasized,
    HeadlineLargeEmphasized,
    HeadlineMediumEmphasized,
    HeadlineMedium,
    HeadlineSmall,
    TitleLarge,
    TitleMedium,
    TitleSmall,
    BodyLarge,
    BodyMedium,
    BodySmall,
    LabelLarge,
    LabelMedium,
    LabelSmall,
}

impl Type {
    pub fn size(self) -> f32 {
        match self {
            Type::DisplayMediumEmphasized => 45.0,
            Type::HeadlineLargeEmphasized => 32.0,
            Type::HeadlineMedium | Type::HeadlineMediumEmphasized => 28.0,
            Type::HeadlineSmall => 24.0,
            Type::TitleLarge => 22.0,
            Type::TitleMedium | Type::BodyLarge => 16.0,
            Type::TitleSmall | Type::BodyMedium | Type::LabelLarge => 14.0,
            Type::BodySmall | Type::LabelMedium => 12.0,
            Type::LabelSmall => 11.0,
        }
    }

    pub fn family(self) -> FontFamily {
        match self {
            Type::DisplayMediumEmphasized
            | Type::HeadlineLargeEmphasized
            | Type::HeadlineMediumEmphasized
            | Type::TitleMedium => bold_family(),
            Type::TitleLarge
            | Type::TitleSmall
            | Type::LabelLarge
            | Type::LabelMedium
            | Type::LabelSmall => medium_family(),
            _ => FontFamily::Proportional,
        }
    }

    pub fn font(self) -> FontId {
        FontId::new(self.size(), self.family())
    }
}

/// Styled text in one of the M3 type roles.
pub fn text(text: impl Into<String>, role: Type, color: Color32) -> RichText {
    let text: String = text.into();
    RichText::new(crate::i18n::tr(&text).into_owned())
        .size(role.size())
        .family(role.family())
        .color(color)
}

/// 4 dp grid spacing tokens.
pub const SPACE_2: f32 = 2.0;
pub const SPACE_4: f32 = 4.0;
pub const SPACE_8: f32 = 8.0;
pub const SPACE_12: f32 = 12.0;
pub const SPACE_16: f32 = 16.0;
pub const SPACE_24: f32 = 24.0;
pub const SPACE_32: f32 = 32.0;
pub const CONTENT_WIDTH: f32 = 1120.0;
pub const APP_BAR_HEIGHT: f32 = 64.0;
pub const NAV_BAR_HEIGHT: f32 = 72.0;
pub const RAIL_WIDTH: f32 = 96.0;
pub const WIDE_RAIL_WIDTH: f32 = 224.0;

/// Shape scale.
pub const RADIUS_XS: f32 = 4.0;
pub const RADIUS_SM: f32 = 8.0;
pub const RADIUS_MD: f32 = 12.0;
pub const RADIUS_LG: f32 = 20.0;
pub const RADIUS_XL: f32 = 28.0;
pub const RADIUS_XXL: f32 = 32.0;
pub const RADIUS_XXXL: f32 = 48.0;
pub const RADIUS_FULL: f32 = 999.0;

pub const MOTION_SPATIAL: f32 = 0.35;
pub const MOTION_DISCLOSURE: f32 = 0.24;
pub const MOTION_EFFECTS: f32 = 0.15;
pub const MOTION_STATE: f32 = 0.12;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub damping: f32,
    pub stiffness: f32,
}

#[allow(dead_code)]
pub const SPRING_FAST_SPATIAL: Spring = Spring {
    damping: 0.6,
    stiffness: 800.0,
};
#[allow(dead_code)]
pub const SPRING_DEFAULT_SPATIAL: Spring = Spring {
    damping: 0.8,
    stiffness: 380.0,
};
pub const SPRING_SLIDER: Spring = Spring {
    damping: 0.85,
    stiffness: 700.0,
};
pub const SPRING_FAST_EFFECTS: Spring = Spring {
    damping: 1.0,
    stiffness: 3800.0,
};
pub const SPRING_DEFAULT_EFFECTS: Spring = Spring {
    damping: 1.0,
    stiffness: 1600.0,
};

#[derive(Clone, Copy)]
struct SpringState {
    pos: f32,
    vel: f32,
    last_time: f64,
}

pub fn spring(ctx: &egui::Context, id: egui::Id, target: f32, params: Spring) -> f32 {
    let now = ctx.input(|input| input.time);
    if ctx.style().animation_time == 0.0 || !target.is_finite() {
        ctx.data_mut(|data| {
            data.insert_temp(
                id,
                SpringState {
                    pos: target,
                    vel: 0.0,
                    last_time: now,
                },
            );
        });
        return target;
    }
    let Some(state) = ctx.data(|data| data.get_temp::<SpringState>(id)) else {
        ctx.data_mut(|data| {
            data.insert_temp(
                id,
                SpringState {
                    pos: target,
                    vel: 0.0,
                    last_time: now,
                },
            );
        });
        return target;
    };
    let dt = if (now - state.last_time).abs() < 1e-9 {
        if (state.pos - target).abs() > 0.0004 || state.vel.abs() > 0.004 {
            ctx.request_repaint();
        }
        return state.pos;
    } else if now < state.last_time {
        ctx.input(|input| input.stable_dt).clamp(0.0, 0.05)
    } else {
        (now - state.last_time).min(10.0) as f32
    };

    let x0 = state.pos - target;
    let v0 = state.vel;
    let omega = params.stiffness.max(1.0).sqrt();
    let zeta = params.damping.max(0.05);
    let (x1, v1) = if zeta < 0.999 {
        let omega_d = omega * (1.0 - zeta * zeta).sqrt();
        let decay = (-zeta * omega * dt).exp();
        let c1 = x0;
        let c2 = (v0 + zeta * omega * x0) / omega_d;
        let (sin_t, cos_t) = (omega_d * dt).sin_cos();
        let x1 = decay * (c1 * cos_t + c2 * sin_t);
        let v1 = decay * (v0 * cos_t - (c1 * omega_d + zeta * omega * c2) * sin_t);
        (x1, v1)
    } else if zeta <= 1.001 {
        let decay = (-omega * dt).exp();
        let c2 = v0 + omega * x0;
        (decay * (x0 + c2 * dt), decay * (v0 - omega * c2 * dt))
    } else {
        let s = (zeta * zeta - 1.0).sqrt();
        let r1 = -omega * (zeta - s);
        let r2 = -omega * (zeta + s);
        let c2 = (v0 - r1 * x0) / (r2 - r1);
        let c1 = x0 - c2;
        let (e1, e2) = ((r1 * dt).exp(), (r2 * dt).exp());
        (c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
    };

    let (pos, vel, active) = if x1.abs() < 0.0004 && v1.abs() < 0.004 {
        (target, 0.0, false)
    } else {
        (target + x1, v1, true)
    };
    ctx.data_mut(|data| {
        data.insert_temp(
            id,
            SpringState {
                pos,
                vel,
                last_time: now,
            },
        );
    });
    if active {
        ctx.request_repaint();
    }
    pos
}

pub fn motion_duration(ctx: &egui::Context, duration: f32) -> f32 {
    if ctx.style().animation_time == 0.0 {
        0.0
    } else {
        duration
    }
}

pub fn motion_progress(ctx: &egui::Context, id: egui::Id, active: bool, duration: f32) -> f32 {
    let t = ctx.animate_bool_with_time(id, active, motion_duration(ctx, duration));
    // Use the same curve in both directions so reversing mid-flight does not jump.
    t * t * (3.0 - 2.0 * t)
}

/// State layer opacities.
pub const HOVER: f32 = 0.08;
pub const PRESSED: f32 = 0.10;
/// Disabled content and container opacities.
pub const DISABLED_CONTENT: f32 = 0.38;
pub const DISABLED_CONTAINER: f32 = 0.12;

pub fn state_layer(base: Color32, hovered: bool, pressed: bool) -> Color32 {
    if pressed {
        base.gamma_multiply(PRESSED)
    } else if hovered {
        base.gamma_multiply(HOVER)
    } else {
        Color32::TRANSPARENT
    }
}

/// M3 elevation levels rendered as ambient shadows.
pub fn elevation(level: u8) -> Shadow {
    let (y, blur, alpha) = match level {
        0 => return Shadow::NONE,
        1 => (1.0, 3.0, 40),
        2 => (2.0, 6.0, 44),
        3 => (4.0, 8.0, 48),
        _ => (6.0, 12.0, 52),
    };
    Shadow {
        offset: Vec2::new(0.0, y),
        blur,
        spread: 0.0,
        color: Color32::from_black_alpha(alpha),
    }
}

/// M3 window size classes.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum WindowClass {
    Compact,
    Medium,
    Expanded,
}

impl WindowClass {
    pub fn from_width(width: f32) -> Self {
        if width < 600.0 {
            Self::Compact
        } else if width < 840.0 {
            Self::Medium
        } else {
            Self::Expanded
        }
    }

    /// Body margin from the window edge.
    pub fn margin(self) -> f32 {
        match self {
            Self::Compact => SPACE_16,
            Self::Medium | Self::Expanded => SPACE_24,
        }
    }
}

pub fn apply(ctx: &egui::Context, mode: Mode) {
    let p = Palette::for_mode(mode);
    let mut style = (*ctx.style()).clone();
    if std::env::var_os("MCHOSE_REDUCED_MOTION").as_deref() == Some(std::ffi::OsStr::new("1")) {
        style.animation_time = 0.0;
    }
    let dark = mode == Mode::Dark;

    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.override_text_color = Some(p.on_surface);
    visuals.panel_fill = p.surface;
    visuals.window_fill = p.surface_container;
    visuals.extreme_bg_color = p.surface_container_highest;
    visuals.faint_bg_color = p.surface_container_low;
    visuals.code_bg_color = p.surface_container_high;
    visuals.window_stroke = Stroke::NONE;
    visuals.window_rounding = Rounding::same(RADIUS_XL);
    visuals.menu_rounding = Rounding::same(RADIUS_XS);
    visuals.window_shadow = elevation(3);
    visuals.popup_shadow = elevation(2);
    visuals.selection.bg_fill = p.primary.gamma_multiply(0.35);
    visuals.selection.stroke = Stroke::new(2.0_f32, p.primary);
    visuals.text_cursor.stroke = Stroke::new(2.0_f32, p.primary);
    visuals.hyperlink_color = p.primary;
    visuals.slider_trailing_fill = true;
    visuals.striped = true;

    let widget = |fill: Color32, stroke: Stroke| egui::style::WidgetVisuals {
        bg_fill: fill,
        weak_bg_fill: fill,
        bg_stroke: stroke,
        fg_stroke: Stroke::new(1.0_f32, p.on_surface),
        rounding: Rounding::same(RADIUS_SM),
        expansion: 0.0,
    };
    visuals.widgets.noninteractive = widget(p.surface, Stroke::new(1.0_f32, p.outline_variant));
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.on_surface_variant);
    visuals.widgets.inactive = widget(p.surface_container_highest, Stroke::new(1.0_f32, p.outline));
    visuals.widgets.hovered = widget(
        p.surface_container_highest,
        Stroke::new(1.0_f32, p.on_surface),
    );
    visuals.widgets.active = widget(p.secondary_container, Stroke::new(2.0_f32, p.primary));
    visuals.widgets.open = widget(p.secondary_container, Stroke::new(2.0_f32, p.primary));

    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::new(SPACE_8, SPACE_8);
    style.spacing.button_padding = Vec2::new(SPACE_24, 10.0);
    style.spacing.interact_size = Vec2::new(48.0, 40.0);
    style.spacing.menu_margin = Margin::same(SPACE_12);
    style.spacing.window_margin = Margin::same(SPACE_24);
    style.spacing.slider_width = 240.0;
    style.spacing.icon_width = 18.0;
    style.spacing.icon_width_inner = 12.0;
    style.spacing.icon_spacing = SPACE_8;
    style.spacing.tooltip_width = 320.0;
    style.spacing.scroll = egui::style::ScrollStyle {
        bar_width: 8.0,
        floating_width: 4.0,
        bar_inner_margin: SPACE_4,
        bar_outer_margin: SPACE_2,
        ..egui::style::ScrollStyle::floating()
    };
    style.text_styles = [
        (egui::TextStyle::Heading, Type::HeadlineSmall.font()),
        (egui::TextStyle::Body, Type::BodyMedium.font()),
        (egui::TextStyle::Button, Type::LabelLarge.font()),
        (egui::TextStyle::Small, Type::BodySmall.font()),
        (egui::TextStyle::Monospace, FontId::monospace(12.5)),
    ]
    .into();
    let theme = if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    ctx.set_style_of(theme, style);
    ctx.set_theme(theme);
}
