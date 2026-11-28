//! Hand-rolled Material Design 3 components on top of egui.
//!
//! Components follow the M3 specs: colour roles, 40 dp containers inside
//! 48 dp touch targets, the M3 shape and type scales, 8 % hover / 10 %
//! pressed state layers and a 3 dp focus indicator.

use std::hash::Hash;

use egui::{
    Align, Align2, Color32, Frame, Galley, Layout, Margin, Pos2, Rect, Response, Rounding, Sense,
    Shape, Stroke, Ui, Vec2,
};
use std::sync::Arc;

use crate::theme::{
    self, Palette, Type, DISABLED_CONTAINER, DISABLED_CONTENT, RADIUS_FULL, RADIUS_MD, RADIUS_SM,
    RADIUS_XS, SPACE_12, SPACE_16, SPACE_24, SPACE_32, SPACE_4, SPACE_8,
};

/// Interpolates in premultiplied space so translucent colours blend correctly.
fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

fn layout(ui: &Ui, text: &str, role: Type, color: Color32) -> Arc<Galley> {
    ui.painter()
        .layout_no_wrap(crate::i18n::tr(text).into_owned(), role.font(), color)
}

fn layout_wrapped(ui: &Ui, text: &str, role: Type, color: Color32, width: f32) -> Arc<Galley> {
    ui.painter()
        .layout(crate::i18n::tr(text).into_owned(), role.font(), color, width.max(1.0))
}

/// Single line of text truncated with an ellipsis to `width`.
fn layout_line(ui: &Ui, text: &str, role: Type, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(crate::i18n::tr(text).into_owned(), role.font(), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.0));
    ui.fonts(|fonts| fonts.layout_job(job))
}

/// Hover / pressed overlay drawn on top of a container.
fn state_layer(
    painter: &egui::Painter,
    rect: Rect,
    rounding: impl Into<Rounding>,
    color: Color32,
    resp: &Response,
) {
    let alpha = layer_alpha(resp, resp.hovered(), resp.is_pointer_button_down_on());
    if alpha > 0.0 {
        painter.rect_filled(rect, rounding, color.gamma_multiply(alpha));
    }
}

/// Opacity of the hover / pressed overlay, faded between states.
fn layer_alpha(resp: &Response, hovered: bool, pressed: bool) -> f32 {
    let target = if pressed {
        theme::PRESSED
    } else if hovered {
        theme::HOVER
    } else {
        0.0
    };
    theme::spring(
        &resp.ctx,
        resp.id.with("state-layer"),
        target,
        theme::SPRING_FAST_EFFECTS,
    )
    .clamp(0.0, theme::PRESSED)
}

/// Eased 0..=1 progress of a boolean state.
fn fade(ui: &Ui, id: egui::Id, active: bool) -> f32 {
    theme::motion_progress(ui.ctx(), id, active, theme::MOTION_STATE)
}

/// M3 focus indicator: 3 dp secondary outline, 2 dp outside the container.
fn focus_ring(painter: &egui::Painter, p: &Palette, rect: Rect, rounding: f32, resp: &Response) {
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(SPACE_4 / 2.0 + 1.5),
            Rounding::same(rounding + 3.5),
            Stroke::new(3.0_f32, p.secondary),
        );
    }
}

fn pointer(resp: Response, enabled: bool) -> Response {
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn disabled(color: Color32) -> Color32 {
    color.gamma_multiply(DISABLED_CONTENT)
}

// ---------------------------------------------------------------- buttons

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Filled,
    Tonal,
    Outlined,
    Text,
}

/// Common buttons: 40 dp tall, fully rounded, label-large text,
/// 24 dp side padding (16 dp on the icon side, 12 dp for text buttons).
/// The visible container is centred in a stable, non-overlapping 48 dp target.
pub fn button_icon(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    icon: Option<Icon>,
    kind: ButtonKind,
    enabled: bool,
) -> Response {
    let enabled = enabled && ui.is_enabled();
    let (bg, fg, stroke) = match kind {
        ButtonKind::Filled => (p.primary, p.on_primary, None),
        ButtonKind::Tonal => (p.secondary_container, p.on_secondary_container, None),
        ButtonKind::Outlined => (Color32::TRANSPARENT, p.primary, Some(p.outline)),
        ButtonKind::Text => (Color32::TRANSPARENT, p.primary, None),
    };
    let id = ui.next_auto_id();
    let t = fade(ui, id.with("enabled"), enabled);
    let muted = p.on_surface.gamma_multiply(DISABLED_CONTAINER);
    let bg = lerp_color(
        if bg == Color32::TRANSPARENT { bg } else { muted },
        bg,
        t,
    );
    let fg = lerp_color(disabled(p.on_surface), fg, t);
    let stroke = stroke.map(|color| lerp_color(muted, color, t));
    let galley = layout(ui, label, Type::LabelLarge, fg);
    let (lead, trail) = match (kind, icon.is_some()) {
        (ButtonKind::Text, false) => (SPACE_12, SPACE_12),
        (ButtonKind::Text, true) => (SPACE_12, SPACE_16),
        (_, true) => (SPACE_16, SPACE_24),
        (_, false) => (SPACE_24, SPACE_24),
    };
    let icon_w = if icon.is_some() { 18.0 + SPACE_8 } else { 0.0 };
    let width = (lead + icon_w + galley.size().x + trail).max(48.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    ui.skip_ahead_auto_ids(1);
    let (target, _) = ui.allocate_exact_size(Vec2::new(width, 48.0), Sense::hover());
    let rect = Rect::from_center_size(target.center(), Vec2::new(width, 40.0));
    let resp = pointer(ui.interact(target, id, sense), enabled);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let press = theme::spring(
        ui.ctx(),
        id.with("press-shape"),
        if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 },
        theme::SPRING_FAST_SPATIAL,
    )
    .clamp(0.0, 1.0);
    let corner = 20.0 - 8.0 * press;
    let rounding = Rounding::same(corner);
    let painter = ui.painter();
    painter.rect_filled(rect, rounding, bg);
    if let Some(color) = stroke {
        painter.rect_stroke(rect.shrink(1.0), rounding, Stroke::new(1.0_f32, color));
    }
    if enabled {
        state_layer(painter, rect, rounding, fg, &resp);
    }
    focus_ring(painter, p, rect, corner, &resp);
    let mut x = rect.left() + lead;
    if let Some(icon) = icon {
        paint_icon(
            painter,
            Rect::from_min_size(Pos2::new(x, rect.center().y - 9.0), Vec2::splat(18.0)),
            icon,
            fg,
        );
        x += icon_w;
    }
    painter.galley(
        Pos2::new(x, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    resp
}

pub fn button(ui: &mut Ui, p: &Palette, label: &str, kind: ButtonKind, enabled: bool) -> Response {
    button_icon(ui, p, label, None, kind, enabled)
}
pub fn filled(ui: &mut Ui, p: &Palette, label: &str, enabled: bool) -> Response {
    button(ui, p, label, ButtonKind::Filled, enabled)
}
pub fn tonal(ui: &mut Ui, p: &Palette, label: &str, enabled: bool) -> Response {
    button(ui, p, label, ButtonKind::Tonal, enabled)
}
pub fn outline(ui: &mut Ui, p: &Palette, label: &str, enabled: bool) -> Response {
    button(ui, p, label, ButtonKind::Outlined, enabled)
}
pub fn text(ui: &mut Ui, p: &Palette, label: &str, enabled: bool) -> Response {
    button(ui, p, label, ButtonKind::Text, enabled)
}

/// Standard icon button: 40 dp container, 24 dp icon, 48 dp target.
pub fn icon_button(ui: &mut Ui, p: &Palette, icon: Icon, tooltip: &str) -> Response {
    icon_button_colored(ui, p, icon, tooltip, p.on_surface_variant)
}

pub fn icon_button_colored(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    tooltip: &str,
    color: Color32,
) -> Response {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (target, resp) = ui.allocate_exact_size(Vec2::splat(48.0), sense);
    let resp = pointer(resp, enabled);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, tooltip));
    let rect = target.shrink(SPACE_4);
    let color = if enabled {
        color
    } else {
        disabled(p.on_surface)
    };
    let painter = ui.painter();
    state_layer(painter, rect, RADIUS_FULL, color, &resp);
    focus_ring(painter, p, rect, 20.0, &resp);
    paint_icon(painter, rect.shrink(SPACE_8), icon, color);
    resp.on_hover_text(crate::i18n::tr(tooltip))
}

// ---------------------------------------------------------------- containers

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CardVariant {
    Outlined,
    Filled,
    Elevated,
}

pub fn card_frame(p: &Palette, variant: CardVariant) -> Frame {
    let frame = Frame::none()
        .rounding(theme::RADIUS_XL)
        .inner_margin(Margin::same(SPACE_16));
    match variant {
        CardVariant::Outlined => frame.fill(p.surface),
        CardVariant::Filled => frame.fill(p.surface_container_low),
        CardVariant::Elevated => frame
            .fill(p.surface_container_low)
            .shadow(theme::elevation(1)),
    }
}

/// The colour a card's content sits on (used for outlined field notches).
pub fn card_fill(p: &Palette, variant: CardVariant) -> Color32 {
    match variant {
        CardVariant::Outlined => p.surface,
        CardVariant::Filled => p.surface_container_low,
        CardVariant::Elevated => p.surface_container_low,
    }
}

/// A full-width M3 card with 16 dp padding and extra-large 28 dp corners.
pub fn card<R>(
    ui: &mut Ui,
    p: &Palette,
    variant: CardVariant,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    card_min_height(ui, p, variant, 0.0, add)
}

/// Like [`card`], but at least `height` tall including its padding and
/// outline, so neighbouring cards can share a height.
pub fn card_min_height<R>(
    ui: &mut Ui,
    p: &Palette,
    variant: CardVariant,
    height: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let frame = card_frame(p, variant);
    let chrome = frame.total_margin().sum().y;
    let shown = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height((height - chrome).max(0.0));
        ui.spacing_mut().item_spacing = Vec2::splat(SPACE_12);
        add(ui)
    });
    if variant == CardVariant::Outlined {
        card_outline(ui, p, shown.response.rect);
    }
    shown.inner
}

fn card_outline(ui: &Ui, p: &Palette, rect: Rect) {
    ui.painter().rect_stroke(
        rect.shrink(1.0),
        theme::RADIUS_XL - 1.0,
        Stroke::new(1.0_f32, p.outline_variant),
    );
}

/// Reserve the end of the header for its action before wrapping the text.
pub fn card_header(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    supporting: Option<&str>,
    trailing: impl FnOnce(&mut Ui),
) {
    let width = ui.available_width();
    let mut end = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(ui.auto_id_with("header_action"))
            .max_rect(Rect::from_min_size(
                ui.next_widget_position(),
                Vec2::new(width, 48.0),
            ))
            .layout(Layout::right_to_left(Align::Center)),
    );
    end.spacing_mut().item_spacing.x = SPACE_16;
    trailing(&mut end);
    let has_action = end.min_rect().width() > 0.0;
    let text_width = end.available_width();
    let title = layout_wrapped(ui, title, Type::TitleLarge, p.on_surface, text_width);
    let body = supporting
        .map(|text| layout_wrapped(ui, text, Type::BodyMedium, p.on_surface_variant, text_width));
    let title_height = title.size().y;
    let text_height = title_height + body.as_ref().map_or(0.0, |g| SPACE_4 + g.size().y);
    let height = if has_action {
        text_height.max(48.0).max(end.min_rect().height())
    } else {
        text_height
    };
    let (_, rect) = ui.allocate_space(Vec2::new(width, height));
    let pos = rect.left_top() + Vec2::new(0.0, (height - text_height) / 2.0);
    ui.painter().galley(pos, title, p.on_surface);
    if let Some(body) = body {
        ui.painter().galley(
            pos + Vec2::new(0.0, title_height + SPACE_4),
            body,
            p.on_surface_variant,
        );
    }
}

pub fn supporting_text(ui: &mut Ui, p: &Palette, text: &str) {
    ui.add(egui::Label::new(theme::text(text, Type::BodyMedium, p.on_surface_variant)).wrap());
}

/// 1 dp divider; the 8 dp gap above and below comes from the item spacing.
pub fn divider(ui: &mut Ui, p: &Palette) {
    divider_color(ui, p.outline_variant);
}

/// An outlined field draws its floating label centred on the top edge, so it
/// overhangs by 8 dp: reserve that much before the field to keep the label
/// the regular spacing away from whatever sits above.
pub fn field_clearance(ui: &mut Ui) {
    ui.add_space(SPACE_8);
}

pub fn divider_color(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .hline(rect.x_range(), rect.center().y, Stroke::new(1.0_f32, color));
}

/// Right-aligned action row at the bottom of a card or dialog.
pub fn actions<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        Vec2::new(width, 40.0),
        Layout::right_to_left(Align::Center).with_main_wrap(true),
        |ui| {
            ui.spacing_mut().item_spacing.x = SPACE_8;
            add(ui)
        },
    )
    .inner
}

/// 40 dp circular avatar with a centred icon.
pub fn avatar(ui: &mut Ui, bg: Color32, fg: Color32, icon: Icon) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 20.0, bg);
    paint_icon(ui.painter(), rect.shrink(SPACE_8), icon, fg);
}

/// 40 dp circular avatar with centred text.
pub fn avatar_text(ui: &mut Ui, bg: Color32, fg: Color32, label: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 20.0, bg);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        crate::i18n::tr(label),
        Type::TitleMedium.font(),
        fg,
    );
}

pub fn segment_rounding(first: bool, last: bool) -> Rounding {
    let top = if first { theme::RADIUS_XL } else { RADIUS_XS };
    let bottom = if last { theme::RADIUS_XL } else { RADIUS_XS };
    Rounding {
        nw: top,
        ne: top,
        sw: bottom,
        se: bottom,
    }
}

pub fn list_status(ui: &mut Ui, icon: Icon, label: &str, ink: Color32) {
    let galley = layout(ui, label, Type::LabelLarge, ink);
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(20.0 + SPACE_8 + galley.size().x, 24.0),
        Sense::hover(),
    );
    let center = Pos2::new(rect.left() + 10.0, rect.center().y);
    paint_icon(
        ui.painter(),
        Rect::from_center_size(center, Vec2::splat(20.0)),
        icon,
        ink,
    );
    ui.painter().galley(
        Pos2::new(
            rect.left() + 20.0 + SPACE_8,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        ink,
    );
}

/// M3 list item: 56 dp (one line) / 72 dp (two lines), 16 dp gaps between
/// leading, text and trailing content.
pub fn list_item(
    ui: &mut Ui,
    p: &Palette,
    leading: impl FnOnce(&mut Ui),
    headline: &str,
    supporting: Option<&str>,
    trailing: impl FnOnce(&mut Ui),
) {
    let height = if supporting.is_some() { 72.0 } else { 56.0 };
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), height),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_height(height);
            ui.spacing_mut().item_spacing.x = SPACE_16;
            leading(ui);
            // Trailing content is laid out first so the text only gets the
            // remaining width and never runs underneath it.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = SPACE_16;
                trailing(ui);
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
                let title = layout_line(ui, headline, Type::BodyLarge, p.on_surface, rect.width());
                if title.elided {
                    resp.on_hover_text(crate::i18n::tr(headline));
                }
                let sub = supporting.map(|text| {
                    layout_line(
                        ui,
                        text,
                        Type::BodyMedium,
                        p.on_surface_variant,
                        rect.width(),
                    )
                });
                let total = title.size().y + sub.as_ref().map_or(0.0, |g| SPACE_2 + g.size().y);
                let mut y = rect.center().y - total / 2.0;
                let title_height = title.size().y;
                ui.painter()
                    .galley(Pos2::new(rect.left(), y), title, p.on_surface);
                if let Some(sub) = sub {
                    y += title_height + SPACE_2;
                    ui.painter()
                        .galley(Pos2::new(rect.left(), y), sub, p.on_surface_variant);
                }
            });
        },
    );
}

const SPACE_2: f32 = theme::SPACE_2;

/// Centred empty state with an icon, headline, body and optional action.
pub fn empty_state(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    title: &str,
    body: &str,
    action: Option<&str>,
) -> bool {
    let mut clicked = false;
    card(ui, p, CardVariant::Outlined, |ui| {
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = SPACE_8;
            ui.add_space(SPACE_32);
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(72.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, theme::RADIUS_XL, p.secondary_container);
            paint_icon(
                ui.painter(),
                rect.shrink(20.0),
                icon,
                p.on_secondary_container,
            );
            ui.add_space(SPACE_8);
            ui.label(theme::text(
                title,
                Type::HeadlineMediumEmphasized,
                p.on_surface,
            ));
            ui.add(
                egui::Label::new(theme::text(body, Type::BodyMedium, p.on_surface_variant))
                    .halign(Align::Center)
                    .wrap(),
            );
            if let Some(action) = action {
                ui.add_space(SPACE_8);
                clicked = filled(ui, p, action, true).clicked();
            }
            ui.add_space(SPACE_32);
        });
    });
    clicked
}

// ---------------------------------------------------------------- chips

/// Non-interactive status chip: 32 dp tall, 8 dp corners, label-large.
pub fn chip(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    selected: bool,
    dot: Option<Color32>,
) -> Response {
    let t = fade(ui, ui.next_auto_id().with("selected"), selected);
    let bg = lerp_color(Color32::TRANSPARENT, p.secondary_container, t);
    let fg = lerp_color(p.on_surface_variant, p.on_secondary_container, t);
    let stroke = Stroke::new(1.0_f32, lerp_color(p.outline_variant, Color32::TRANSPARENT, t));
    let galley = layout(ui, label, Type::LabelLarge, fg);
    let lead = if dot.is_some() {
        SPACE_8 + 8.0 + SPACE_8
    } else {
        SPACE_16
    };
    let size = Vec2::new(lead + galley.size().x + SPACE_16, 32.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, RADIUS_SM, bg);
    painter.rect_stroke(rect.shrink(stroke.width), RADIUS_SM, stroke);
    if let Some(color) = dot {
        painter.circle_filled(
            Pos2::new(rect.left() + SPACE_8 + 4.0, rect.center().y),
            4.0,
            color,
        );
    }
    painter.galley(
        Pos2::new(rect.left() + lead, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    resp
}

/// Selectable filter chip with a centered label and a tonal selection fill.
pub fn filter_chip(ui: &mut Ui, p: &Palette, label: &str, selected: bool, width: f32) -> Response {
    let enabled = ui.is_enabled();
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (target_rect, resp) = ui.allocate_exact_size(Vec2::new(width, 48.0), sense);
    let rect = Rect::from_center_size(target_rect.center(), Vec2::new(width, 40.0));
    let resp = pointer(resp, enabled);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, enabled, selected, label)
    });
    let t = fade(ui, resp.id.with("selected"), selected);
    let fill = lerp_color(Color32::TRANSPARENT, p.secondary_container, t);
    let fg = lerp_color(p.on_surface_variant, p.on_secondary_container, t);
    let fg = if enabled { fg } else { disabled(p.on_surface) };
    let outline = lerp_color(p.outline_variant, Color32::TRANSPARENT, t);
    let pressed = theme::spring(
        ui.ctx(),
        resp.id.with("press-shape"),
        if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 },
        theme::SPRING_FAST_SPATIAL,
    )
    .clamp(0.0, 1.0);
    let corner = RADIUS_SM - 4.0 * pressed;
    let painter = ui.painter();
    painter.rect_filled(rect, corner, fill);
    painter.rect_stroke(rect.shrink(0.5), corner, Stroke::new(1.0_f32, outline));
    if enabled {
        state_layer(painter, rect, corner, fg, &resp);
    }
    focus_ring(painter, p, rect, corner, &resp);
    let galley = layout_line(ui, label, Type::LabelLarge, fg, width - SPACE_16);
    let elided = galley.elided;
    painter.galley(rect.center() - galley.size() / 2.0, galley, fg);
    if elided {
        resp.on_hover_text(crate::i18n::tr(label))
    } else {
        resp
    }
}

// ---------------------------------------------------------------- selection

/// Paints an M3 switch (52 × 32 track) into `rect`.
fn paint_switch(ui: &Ui, p: &Palette, rect: Rect, value: bool, resp: &Response, enabled: bool) {
    let geometry = theme::spring(
        ui.ctx(),
        resp.id.with("geometry"),
        if value { 1.0 } else { 0.0 },
        theme::SPRING_DEFAULT_SPATIAL,
    )
    .clamp(0.0, 1.0);
    let t = theme::spring(
        ui.ctx(),
        resp.id.with("colour"),
        if value { 1.0 } else { 0.0 },
        theme::SPRING_FAST_EFFECTS,
    )
    .clamp(0.0, 1.0);
    let painter = ui.painter();
    let (track_on, track_off, thumb_on, thumb_off, outline, icon) = if enabled {
        (
            p.primary,
            p.surface_container_highest,
            p.on_primary,
            p.outline,
            p.outline,
            p.on_primary_container,
        )
    } else {
        (
            p.on_surface.gamma_multiply(DISABLED_CONTAINER),
            p.surface_container_highest
                .gamma_multiply(DISABLED_CONTAINER),
            p.surface,
            disabled(p.on_surface),
            p.on_surface.gamma_multiply(DISABLED_CONTAINER),
            disabled(p.on_surface),
        )
    };
    painter.rect_filled(rect, RADIUS_FULL, lerp_color(track_off, track_on, t));
    if t < 1.0 {
        painter.rect_stroke(
            rect.shrink(1.0),
            RADIUS_FULL,
            Stroke::new(2.0_f32, outline.gamma_multiply(1.0 - t)),
        );
    }
    let center = Pos2::new(
        rect.left() + 16.0 + (rect.width() - 32.0) * geometry,
        rect.center().y,
    );
    let pressed = resp.is_pointer_button_down_on() && enabled;
    let grown = theme::spring(
        ui.ctx(),
        resp.id.with("thumb-size"),
        if pressed { 1.0 } else { 0.0 },
        theme::SPRING_FAST_SPATIAL,
    )
    .clamp(0.0, 1.0);
    let radius = (8.0 + 4.0 * geometry) + (14.0 - (8.0 + 4.0 * geometry)) * grown;
    if enabled {
        let alpha = layer_alpha(resp, resp.hovered(), pressed);
        if alpha > 0.0 {
            painter.circle_filled(
                center,
                20.0,
                (if value { p.primary } else { p.on_surface }).gamma_multiply(alpha),
            );
        }
    }
    let hover = fade(ui, resp.id.with("thumb-hover"), enabled && !value && resp.hovered());
    let thumb = lerp_color(
        lerp_color(thumb_off, thumb_on, t),
        p.on_surface_variant,
        hover * (1.0 - t),
    );
    painter.circle_filled(center, radius, thumb);
    if geometry > 0.5 {
        paint_icon(
            painter,
            Rect::from_center_size(center, Vec2::splat(16.0)),
            Icon::Check,
            icon.gamma_multiply(((geometry - 0.5) * 2.0).clamp(0.0, 1.0)),
        );
    }
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(3.5),
            RADIUS_FULL,
            Stroke::new(3.0_f32, p.secondary),
        );
    }
}

pub fn switch(ui: &mut Ui, p: &Palette, label: &str, value: &mut bool) -> Response {
    let enabled = ui.is_enabled();
    let (target, mut resp) = ui.allocate_exact_size(Vec2::new(52.0, 48.0), Sense::click());
    resp = pointer(resp, enabled);
    if resp.clicked() && enabled {
        *value = !*value;
        resp.mark_changed();
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, *value, label)
    });
    let rect = Rect::from_center_size(target.center(), Vec2::new(52.0, 32.0));
    paint_switch(ui, p, rect, *value, &resp, enabled);
    resp
}

/// A list item with a trailing switch; the whole row toggles the value.
pub fn switch_row(
    ui: &mut Ui,
    p: &Palette,
    headline: &str,
    supporting: Option<&str>,
    value: &mut bool,
) -> Response {
    let enabled = ui.is_enabled();
    let width = ui.available_width();
    let text_width = width - 52.0 - SPACE_16;
    let (fg, fg_variant) = if enabled {
        (p.on_surface, p.on_surface_variant)
    } else {
        (disabled(p.on_surface), disabled(p.on_surface))
    };
    let title = layout_wrapped(ui, headline, Type::BodyLarge, fg, text_width);
    let sub =
        supporting.map(|text| layout_wrapped(ui, text, Type::BodyMedium, fg_variant, text_width));
    let text_height = title.size().y + sub.as_ref().map_or(0.0, |g| g.size().y + SPACE_2);
    let height = (text_height + SPACE_16).max(if sub.is_some() { 72.0 } else { 56.0 });
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    resp = pointer(resp, enabled);
    if resp.clicked() && enabled {
        *value = !*value;
        resp.mark_changed();
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, *value, headline)
    });
    let mut y = rect.center().y - text_height / 2.0;
    let painter = ui.painter();
    painter.galley(Pos2::new(rect.left(), y), title.clone(), fg);
    if let Some(sub) = sub {
        y += title.size().y + SPACE_2;
        painter.galley(Pos2::new(rect.left(), y), sub, fg_variant);
    }
    let track = Rect::from_center_size(
        Pos2::new(rect.right() - 26.0, rect.center().y),
        Vec2::new(52.0, 32.0),
    );
    paint_switch(ui, p, track, *value, &resp, enabled);
    resp
}

/// A two-line settings label with a trailing control, stacked on narrow rows.
pub fn setting_control<R>(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    supporting: &str,
    control: impl FnOnce(&mut Ui) -> R,
) -> R {
    const CONTROL_WIDTH: f32 = 320.0;
    let width = ui.available_width();
    let stacked = width < CONTROL_WIDTH + SPACE_24 + 224.0;
    let label_width = if stacked { width } else { width - CONTROL_WIDTH - SPACE_24 };
    let title = layout_wrapped(ui, title, Type::BodyLarge, p.on_surface, label_width);
    let supporting =
        layout_wrapped(ui, supporting, Type::BodyMedium, p.on_surface_variant, label_width);
    let supporting_y = title.size().y + SPACE_2;
    let text_height = supporting_y + supporting.size().y;
    let label = |ui: &mut Ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(label_width, text_height), Sense::hover());
        ui.painter().galley(rect.min, title, p.on_surface);
        ui.painter().galley(
            rect.min + Vec2::new(0.0, supporting_y),
            supporting,
            p.on_surface_variant,
        );
    };
    if stacked {
        ui.spacing_mut().item_spacing.y = SPACE_4;
        label(ui);
        control(ui)
    } else {
        ui.allocate_ui_with_layout(
            Vec2::new(width, text_height.max(48.0)),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = SPACE_24;
                label(ui);
                control(ui)
            },
        )
        .inner
    }
}

#[derive(Clone, Copy)]
pub enum GroupSelection {
    Checkmark,
    Highlight,
}

/// Expressive connected button group: 48 dp targets with a 4 dp seam.
pub fn connected_group(
    ui: &mut Ui,
    p: &Palette,
    labels: &[&str],
    selected: usize,
    selection: GroupSelection,
) -> Option<usize> {
    if labels.is_empty() {
        return None;
    }
    let enabled = ui.is_enabled();
    let max_label = labels
        .iter()
        .map(|label| layout(ui, label, Type::LabelLarge, p.on_surface).size().x)
        .fold(0.0, f32::max);
    let mark_width = match selection {
        GroupSelection::Checkmark => 18.0 + SPACE_8,
        GroupSelection::Highlight => 0.0,
    };
    let natural = max_label + mark_width + SPACE_12 * 2.0;
    let gaps = SPACE_4 * (labels.len() - 1) as f32;
    let width = (natural * labels.len() as f32 + gaps)
        .max(ui.available_width().min(560.0))
        .min(ui.available_width());
    let seg = ((width - gaps) / labels.len() as f32).max(1.0);
    let reserve = if max_label <= seg - SPACE_16 - mark_width {
        mark_width
    } else {
        0.0
    };
    let (rect, target) = ui.allocate_exact_size(Vec2::new(width, 48.0), Sense::hover());
    let mut clicked = None;
    let last = labels.len() - 1;
    for (index, label) in labels.iter().enumerate() {
        let seg_rect = Rect::from_min_size(
            Pos2::new(rect.left() + (seg + SPACE_4) * index as f32, rect.top()),
            Vec2::new(seg, rect.height()),
        );
        let r = 24.0;
        let is_selected = index == selected;
        let id = target.id.with(index);
        let spatial = theme::spring(
            ui.ctx(),
            id.with("selection-geometry"),
            if is_selected { 1.0 } else { 0.0 },
            theme::SPRING_DEFAULT_SPATIAL,
        )
        .clamp(0.0, 1.0);
        let colour = theme::spring(
            ui.ctx(),
            id.with("selection-colour"),
            if is_selected { 1.0 } else { 0.0 },
            theme::SPRING_FAST_EFFECTS,
        )
        .clamp(0.0, 1.0);
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let resp = pointer(ui.interact(seg_rect, id, sense), enabled);
        resp.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                enabled,
                is_selected,
                *label,
            )
        });
        if resp.clicked() && !is_selected {
            clicked = Some(index);
        }
        let press = theme::spring(
            ui.ctx(),
            id.with("press-shape"),
            if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 },
            theme::SPRING_FAST_SPATIAL,
        )
        .clamp(0.0, 1.0);
        let inner = (RADIUS_XS + (r - RADIUS_XS) * spatial - 4.0 * press).max(RADIUS_XS);
        let rounding = Rounding {
            nw: if index == 0 { r } else { inner },
            sw: if index == 0 { r } else { inner },
            ne: if index == last { r } else { inner },
            se: if index == last { r } else { inner },
        };
        let painter = ui.painter();
        let (fg, fill) = if enabled {
            (
                lerp_color(p.on_surface, p.on_secondary, colour),
                lerp_color(p.surface_container_highest, p.secondary, colour),
            )
        } else {
            (
                disabled(p.on_surface),
                p.on_surface.gamma_multiply(DISABLED_CONTAINER),
            )
        };
        painter.rect_filled(seg_rect, rounding, fill);
        if enabled {
            state_layer(painter, seg_rect, rounding, fg, &resp);
        }
        if resp.has_focus() {
            painter.rect_stroke(
                seg_rect.shrink(1.5),
                rounding,
                Stroke::new(3.0_f32, p.secondary),
            );
        }
        let galley = layout_line(ui, label, Type::LabelLarge, fg, seg - SPACE_16 - reserve);
        if galley.elided {
            resp.clone().on_hover_text(crate::i18n::tr(*label));
        }
        let start = seg_rect.center().x - (galley.size().x + reserve) / 2.0;
        if reserve > 0.0 && colour > 0.0 {
            paint_icon(
                painter,
                Rect::from_min_size(
                    Pos2::new(start, seg_rect.center().y - 9.0),
                    Vec2::splat(18.0),
                ),
                Icon::Check,
                fg.gamma_multiply(colour),
            );
        }
        painter.galley(
            Pos2::new(start + reserve, seg_rect.center().y - galley.size().y / 2.0),
            galley,
            fg,
        );
    }
    clicked
}

// ---------------------------------------------------------------- progress

pub fn indeterminate_progress(ui: &mut Ui, p: &Palette, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 4.0), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, 0.0, p.secondary_container);
    let seg = width * 0.3;
    let left = if ui.ctx().style().animation_time == 0.0 {
        rect.center().x - seg / 2.0
    } else {
        let phase = ui.input(|input| (input.time * 0.8).fract() as f32);
        rect.left() - seg + phase * (width + seg)
    };
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(left, rect.top()), Vec2::new(seg, 4.0)),
        2.0,
        p.primary,
    );
    if ui.ctx().style().animation_time != 0.0 {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(16));
    }
}

// ---------------------------------------------------------------- navigation

fn nav_item(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    label: &str,
    selected: bool,
    size: Vec2,
    bar: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = pointer(resp, true);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, label)
    });
    let spatial = theme::spring(
        ui.ctx(),
        resp.id.with("indicator-geometry"),
        if selected { 1.0 } else { 0.0 },
        theme::SPRING_DEFAULT_SPATIAL,
    )
    .clamp(0.0, 1.0);
    let colour = theme::spring(
        ui.ctx(),
        resp.id.with("indicator-colour"),
        if selected { 1.0 } else { 0.0 },
        theme::SPRING_FAST_EFFECTS,
    )
    .clamp(0.0, 1.0);
    let indicator_w = if bar { 64.0 } else { 56.0 };
    let center = Pos2::new(
        rect.center().x,
        rect.top() + if bar { SPACE_8 } else { 0.0 } + 16.0,
    );
    let full = Rect::from_center_size(center, Vec2::new(indicator_w, 32.0));
    let painter = ui.painter();
    if spatial > 0.0 {
        painter.rect_filled(
            Rect::from_center_size(center, Vec2::new(indicator_w * (0.5 + 0.5 * spatial), 32.0)),
            RADIUS_FULL,
            p.secondary_container.gamma_multiply(colour),
        );
    }
    let icon_color = lerp_color(p.on_surface_variant, p.on_secondary_container, colour);
    state_layer(painter, full, RADIUS_FULL, p.on_surface, &resp);
    focus_ring(painter, p, full, 16.0, &resp);
    paint_icon(
        painter,
        Rect::from_center_size(center, Vec2::splat(24.0)),
        icon,
        icon_color,
    );
    painter.text(
        Pos2::new(center.x, full.bottom() + SPACE_4),
        Align2::CENTER_TOP,
        crate::i18n::tr(label),
        Type::LabelMedium.font(),
        lerp_color(p.on_surface_variant, p.on_surface, colour),
    );
    resp
}

/// Navigation rail destination (80 dp wide, 64 dp tall).
pub fn rail_item(ui: &mut Ui, p: &Palette, icon: Icon, label: &str, selected: bool) -> Response {
    nav_item(ui, p, icon, label, selected, Vec2::new(80.0, 64.0), false)
}

pub fn expanded_rail_item(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    label: &str,
    selected: bool,
) -> Response {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 56.0), Sense::click());
    let resp = pointer(resp, true);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, label)
    });
    let spatial = theme::spring(
        ui.ctx(),
        resp.id.with("indicator-geometry"),
        if selected { 1.0 } else { 0.0 },
        theme::SPRING_DEFAULT_SPATIAL,
    )
    .clamp(0.0, 1.0);
    let colour = theme::spring(
        ui.ctx(),
        resp.id.with("indicator-colour"),
        if selected { 1.0 } else { 0.0 },
        theme::SPRING_FAST_EFFECTS,
    )
    .clamp(0.0, 1.0);
    let painter = ui.painter();
    if spatial > 0.0 {
        let inset = SPACE_8 * (1.0 - spatial);
        let selected_rect = Rect::from_min_max(
            Pos2::new(rect.left() + inset, rect.top()),
            Pos2::new(rect.right() - inset, rect.bottom()),
        );
        painter.rect_filled(
            selected_rect,
            RADIUS_FULL,
            p.secondary_container.gamma_multiply(colour),
        );
    }
    let ink = lerp_color(p.on_surface_variant, p.on_secondary_container, colour);
    state_layer(painter, rect, RADIUS_FULL, ink, &resp);
    focus_ring(painter, p, rect, 28.0, &resp);
    paint_icon(
        painter,
        Rect::from_center_size(
            Pos2::new(rect.left() + 28.0, rect.center().y),
            Vec2::splat(24.0),
        ),
        icon,
        ink,
    );
    painter.text(
        Pos2::new(rect.left() + 52.0, rect.center().y),
        Align2::LEFT_CENTER,
        crate::i18n::tr(label),
        Type::LabelLarge.font(),
        ink,
    );
    resp
}

/// Compact navigation with a 64 dp indicator and a label.
pub fn bar_item(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    label: &str,
    selected: bool,
    width: f32,
) -> Response {
    nav_item(
        ui,
        p,
        icon,
        label,
        selected,
        Vec2::new(width, theme::NAV_BAR_HEIGHT),
        true,
    )
}

// ---------------------------------------------------------------- slider

/// Material Design 3 Expressive slider size presets (`md.comp.slider.*`).
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SliderSize {
    XSmall,
    Small,
    Medium,
    Large,
}

impl SliderSize {
    pub fn track_height(self) -> f32 {
        match self {
            Self::XSmall => 16.0,
            Self::Small => 24.0,
            Self::Medium => 40.0,
            Self::Large => 56.0,
        }
    }

    pub fn track_corner(self) -> f32 {
        match self {
            Self::XSmall | Self::Small => RADIUS_SM,
            Self::Medium => RADIUS_MD,
            Self::Large => theme::RADIUS_LG,
        }
    }

    pub fn handle_height(self) -> f32 {
        match self {
            Self::XSmall | Self::Small => 44.0,
            Self::Medium => 52.0,
            Self::Large => 68.0,
        }
    }

    fn icon_metrics(self) -> Option<(f32, f32)> {
        match self {
            Self::XSmall | Self::Small => None,
            Self::Medium | Self::Large => Some((24.0, 6.0)),
        }
    }
}

const SLIDER_HANDLE_WIDTH: f32 = 4.0;
const SLIDER_HANDLE_ACTIVE_WIDTH: f32 = 2.0;
const SLIDER_GAP: f32 = 6.0;
const SLIDER_SEAM: f32 = 2.0;

fn paint_track_segment(
    painter: &egui::Painter,
    rect: Rect,
    left_r: f32,
    right_r: f32,
    fill: Color32,
) {
    let w = rect.width();
    if w <= 0.5 {
        return;
    }
    let h_half = rect.height() * 0.5;
    let (nw, ne) = if left_r >= right_r {
        let r_in = right_r.min(w * 0.5).min(h_half);
        let r_out = left_r.min((w - r_in).max(0.0)).min(h_half);
        (r_out, r_in)
    } else {
        let r_in = left_r.min(w * 0.5).min(h_half);
        let r_out = right_r.min((w - r_in).max(0.0)).min(h_half);
        (r_in, r_out)
    };
    painter.rect_filled(
        rect,
        Rounding {
            nw,
            sw: nw,
            ne,
            se: ne,
        },
        fill,
    );
}

/// Configurable Material Design 3 Expressive slider with spring motion, split
/// track, discrete stops, centered/anchored mode, and optional inset icon.
pub struct Slider<'a> {
    label: &'a str,
    value: &'a mut u32,
    min: u32,
    max: u32,
    suffix: &'a str,
    size: SliderSize,
    icon: Option<Icon>,
    anchor: Option<u32>,
    stops: Option<bool>,
    value_text: Option<fn(u32) -> String>,
    inline_value_width: Option<f32>,
    enabled: bool,
}

impl<'a> Slider<'a> {
    pub fn new(
        label: &'a str,
        value: &'a mut u32,
        min: u32,
        max: u32,
        suffix: &'a str,
    ) -> Self {
        Self {
            label,
            value,
            min,
            max,
            suffix,
            size: SliderSize::Medium,
            icon: None,
            anchor: None,
            stops: None,
            value_text: None,
            inline_value_width: None,
            enabled: true,
        }
    }

    pub fn size(mut self, size: SliderSize) -> Self {
        self.size = size;
        self
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn centered(mut self, anchor: u32) -> Self {
        self.anchor = Some(anchor);
        self
    }

    #[allow(dead_code)]
    pub fn stops(mut self, stops: bool) -> Self {
        self.stops = Some(stops);
        self
    }

    pub fn value_text(mut self, format: fn(u32) -> String) -> Self {
        self.value_text = Some(format);
        self
    }

    /// Show the setting label externally and reserve a stable trailing value slot.
    pub fn inline_value(mut self, width: f32) -> Self {
        self.inline_value_width = Some(width);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn show(self, ui: &mut Ui, p: &Palette) -> Response {
        let value_text = |value| {
            self.value_text.map_or_else(|| format!("{value}{}", self.suffix), |format| format(value))
        };
        let enabled = self.enabled && ui.is_enabled();
        let min = self.min;
        let max = self.max.max(min);
        let steps = max - min;
        let span = steps.max(1) as f32;
        let control_h = self.size.handle_height().max(48.0);
        let header_h = if self.label.is_empty() || self.inline_value_width.is_some() {
            0.0
        } else {
            22.0 + SPACE_4
        };
        let total_h = header_h + control_h;

        let id = ui.next_auto_id();
        ui.skip_ahead_auto_ids(1);
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), total_h), Sense::hover());
        let mut control_rect = Rect::from_min_max(
            Pos2::new(rect.left(), rect.bottom() - control_h),
            rect.max,
        );
        if let Some(width) = self.inline_value_width {
            control_rect.max.x -= (width + SPACE_8).min((rect.width() - 48.0).max(0.0));
        }
        let sense = if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let resp = pointer(ui.interact(control_rect, id, sense), enabled);

        let track_left = control_rect.left() + SLIDER_HANDLE_WIDTH * 0.5;
        let track_right = (control_rect.right() - SLIDER_HANDLE_WIDTH * 0.5).max(track_left + 1.0);
        let track_span = track_right - track_left;
        let track_y = control_rect.center().y;

        let ptr_focus_id = id.with("ptr-focus");
        let mut pointer_focused = ui
            .data(|data| data.get_temp::<bool>(ptr_focus_id))
            .unwrap_or(false);

        let previous = *self.value;
        let mut raw_pointer_fraction = None;
        let pointer_down = resp.clicked() || resp.dragged() || resp.is_pointer_button_down_on();
        if pointer_down && enabled {
            if let Some(pos) = resp.interact_pointer_pos() {
                let raw = ((pos.x - track_left) / track_span).clamp(0.0, 1.0);
                *self.value = min + (raw * span).round() as u32;
                raw_pointer_fraction = Some(raw);
                resp.request_focus();
                pointer_focused = true;
            }
        }
        if !resp.has_focus() {
            pointer_focused = false;
        }
        if resp.has_focus() && enabled {
            let page = (steps / 10).max(1);
            ui.input_mut(|input| {
                use egui::{Key, Modifiers};
                for (key, next) in [
                    (Key::ArrowLeft, self.value.saturating_sub(1).max(min)),
                    (Key::ArrowDown, self.value.saturating_sub(1).max(min)),
                    (Key::ArrowRight, self.value.saturating_add(1).min(max)),
                    (Key::ArrowUp, self.value.saturating_add(1).min(max)),
                    (Key::PageDown, self.value.saturating_sub(page).max(min)),
                    (Key::PageUp, self.value.saturating_add(page).min(max)),
                    (Key::Home, min),
                    (Key::End, max),
                ] {
                    if input.consume_key(Modifiers::NONE, key) {
                        *self.value = next;
                        pointer_focused = false;
                    }
                }
            });
        }
        ui.data_mut(|data| data.insert_temp(ptr_focus_id, pointer_focused));

        let mut resp = resp;
        if *self.value != previous {
            resp.mark_changed();
        }
        let current = (*self.value).clamp(min, max);
        resp.widget_info(|| egui::WidgetInfo::slider(enabled, f64::from(current), self.label));

        if !ui.is_rect_visible(rect) {
            return resp;
        }

        let ctx = ui.ctx().clone();
        let discrete = self.stops.unwrap_or(steps > 0 && steps <= 12);
        let snapped_fraction = (current - min) as f32 / span;
        let target_fraction = match raw_pointer_fraction {
            Some(raw) if !discrete && resp.dragged() => raw,
            _ => snapped_fraction,
        };
        let fraction =
            theme::spring(&ctx, id.with("pos"), target_fraction, theme::SPRING_SLIDER)
                .clamp(0.0, 1.0);
        let x = track_left + track_span * fraction;

        let keyboard_focused = resp.has_focus() && !pointer_focused;
        let active_state = enabled
            && (resp.is_pointer_button_down_on() || resp.dragged() || keyboard_focused);
        let handle_width = theme::spring(
            &ctx,
            id.with("handle-w"),
            if active_state {
                SLIDER_HANDLE_ACTIVE_WIDTH
            } else {
                SLIDER_HANDLE_WIDTH
            },
            theme::SPRING_FAST_SPATIAL,
        )
        .max(1.5);
        let enabled_t = theme::spring(
            &ctx,
            id.with("enabled"),
            if enabled { 1.0 } else { 0.0 },
            theme::SPRING_DEFAULT_EFFECTS,
        )
        .clamp(0.0, 1.0);
        let active_ink_t = theme::spring(
            &ctx,
            id.with("ink"),
            if active_state { 1.0 } else { 0.0 },
            theme::SPRING_FAST_EFFECTS,
        )
        .clamp(0.0, 1.0);

        let fg = lerp_color(disabled(p.on_surface), p.on_surface, enabled_t);
        let fg_variant = lerp_color(
            disabled(p.on_surface),
            lerp_color(p.on_surface_variant, p.primary, active_ink_t),
            enabled_t,
        );
        let active_fill = lerp_color(disabled(p.on_surface), p.primary, enabled_t);
        let inactive_fill = lerp_color(
            p.on_surface.gamma_multiply(DISABLED_CONTAINER),
            p.secondary_container,
            enabled_t,
        );
        let handle_fill = lerp_color(
            lerp_color(p.surface, p.on_surface, DISABLED_CONTENT),
            p.primary,
            enabled_t,
        );
        let tick_active_color = lerp_color(
            p.inverse_on_surface.gamma_multiply(DISABLED_CONTENT),
            p.on_primary,
            enabled_t,
        );
        let tick_inactive_color =
            lerp_color(disabled(p.on_surface), p.on_secondary_container, enabled_t);
        let stop_color = lerp_color(disabled(p.on_surface), p.primary, enabled_t);

        let painter = ui.painter();
        if self.inline_value_width.is_some() {
            painter.text(
                rect.right_center(),
                Align2::RIGHT_CENTER,
                value_text(current),
                Type::LabelLarge.font(),
                fg_variant,
            );
        } else if header_h > 0.0 {
            painter.text(
                rect.left_top() + Vec2::new(0.0, SPACE_2),
                Align2::LEFT_TOP,
                crate::i18n::tr(self.label),
                Type::BodyLarge.font(),
                fg,
            );
            painter.text(
                rect.right_top() + Vec2::new(0.0, SPACE_2),
                Align2::RIGHT_TOP,
                value_text(current),
                Type::LabelLarge.font(),
                fg_variant,
            );
        }

        let track_h = self.size.track_height();
        let outer_r = self.size.track_corner();
        let gap = handle_width * 0.5 + SLIDER_GAP;
        let track_top = track_y - track_h * 0.5;
        let track_bottom = track_y + track_h * 0.5;

        if let Some(anchor_val) = self.anchor {
            let anchor_frac = (anchor_val.clamp(min, max) - min) as f32 / span;
            let anchor_x = track_left + track_span * anchor_frac;
            let left_end = if x <= anchor_x {
                x - gap
            } else {
                anchor_x - SLIDER_SEAM
            };
            let right_start = if x >= anchor_x {
                x + gap
            } else {
                anchor_x + SLIDER_SEAM
            };
            paint_track_segment(
                painter,
                Rect::from_min_max(Pos2::new(track_left, track_top), Pos2::new(left_end, track_bottom)),
                outer_r,
                SLIDER_SEAM,
                inactive_fill,
            );
            paint_track_segment(
                painter,
                Rect::from_min_max(
                    Pos2::new(right_start, track_top),
                    Pos2::new(track_right, track_bottom),
                ),
                SLIDER_SEAM,
                outer_r,
                inactive_fill,
            );
            if x > anchor_x + gap + SLIDER_SEAM {
                paint_track_segment(
                    painter,
                    Rect::from_min_max(
                        Pos2::new(anchor_x + SLIDER_SEAM, track_top),
                        Pos2::new(x - gap, track_bottom),
                    ),
                    SLIDER_SEAM,
                    SLIDER_SEAM,
                    active_fill,
                );
            } else if x < anchor_x - gap - SLIDER_SEAM {
                paint_track_segment(
                    painter,
                    Rect::from_min_max(
                        Pos2::new(x + gap, track_top),
                        Pos2::new(anchor_x - SLIDER_SEAM, track_bottom),
                    ),
                    SLIDER_SEAM,
                    SLIDER_SEAM,
                    active_fill,
                );
            }
        } else {
            paint_track_segment(
                painter,
                Rect::from_min_max(Pos2::new(track_left, track_top), Pos2::new(x - gap, track_bottom)),
                outer_r,
                SLIDER_SEAM,
                active_fill,
            );
            paint_track_segment(
                painter,
                Rect::from_min_max(
                    Pos2::new(x + gap, track_top),
                    Pos2::new(track_right, track_bottom),
                ),
                SLIDER_SEAM,
                outer_r,
                inactive_fill,
            );
        }

        let icon_slot = match (self.icon, self.anchor, self.size.icon_metrics()) {
            (Some(icon), None, Some((icon_size, icon_pad))) => {
                let needed = icon_size + icon_pad * 2.0;
                let active_w = (x - gap) - track_left;
                let inactive_w = track_right - (x + gap);
                let fits_active = active_w >= needed;
                if fits_active || inactive_w >= needed {
                    let target_ix = if fits_active {
                        track_left + icon_pad + icon_size * 0.5
                    } else {
                        (x + gap + icon_pad + icon_size * 0.5)
                            .min(track_right - icon_pad - icon_size * 0.5)
                    };
                    let ix =
                        theme::spring(&ctx, id.with("icon-x"), target_ix, theme::SPRING_FAST_SPATIAL);
                    let on_act_t = theme::spring(
                        &ctx,
                        id.with("icon-c"),
                        if fits_active { 1.0 } else { 0.0 },
                        theme::SPRING_DEFAULT_EFFECTS,
                    )
                    .clamp(0.0, 1.0);
                    Some((icon, ix, icon_size, lerp_color(tick_inactive_color, tick_active_color, on_act_t)))
                } else {
                    None
                }
            }
            _ => None,
        };

        let paint_dot = |sx: f32, color: Color32| {
            let mut alpha = (((sx - x).abs() - gap - 2.0) / 4.0).clamp(0.0, 1.0);
            if let Some((_, ix, icon_size, _)) = icon_slot {
                let icon_alpha = (((sx - ix).abs() - icon_size * 0.5 - 2.0) / 4.0).clamp(0.0, 1.0);
                alpha = alpha.min(icon_alpha);
            }
            if alpha > 0.01 && sx >= track_left + 3.0 && sx <= track_right - 3.0 {
                painter.circle_filled(Pos2::new(sx, track_y), 2.0, color.gamma_multiply(alpha));
            }
        };

        if discrete {
            let anchor_x = self
                .anchor
                .map(|a| track_left + track_span * ((a.clamp(min, max) - min) as f32 / span));
            for step in 0..=steps {
                let sx = if step == 0 {
                    track_left + outer_r
                } else if step == steps {
                    track_right - outer_r
                } else {
                    track_left + track_span * (step as f32 / span)
                };
                let on_active = match anchor_x {
                    Some(ax) => sx >= ax.min(x) && sx <= ax.max(x),
                    None => sx < x,
                };
                paint_dot(
                    sx,
                    if on_active {
                        tick_active_color
                    } else {
                        tick_inactive_color
                    },
                );
            }
        } else if icon_slot.is_none() {
            paint_dot(track_right - outer_r, stop_color);
            if let Some(anchor_val) = self.anchor {
                paint_dot(track_left + outer_r, stop_color);
                let anchor_x =
                    track_left + track_span * ((anchor_val.clamp(min, max) - min) as f32 / span);
                if anchor_x > track_left + outer_r + 6.0 && anchor_x < track_right - outer_r - 6.0 {
                    paint_dot(anchor_x, tick_inactive_color);
                }
            }
        }

        if let Some((icon, ix, icon_size, icon_color)) = icon_slot {
            paint_icon(
                painter,
                Rect::from_center_size(Pos2::new(ix, track_y), Vec2::splat(icon_size)),
                icon,
                icon_color,
            );
        }

        let handle = Rect::from_center_size(
            Pos2::new(x, track_y),
            Vec2::new(handle_width, self.size.handle_height()),
        );
        painter.rect_filled(handle, RADIUS_FULL, handle_fill);
        if keyboard_focused {
            painter.rect_stroke(
                handle.expand(SPACE_4 / 2.0 + 1.5),
                Rounding::same(handle_width * 0.5 + 3.5),
                Stroke::new(3.0_f32, p.secondary),
            );
        }

        let bubble_scale = theme::spring(
            &ctx,
            id.with("bubble-s"),
            if active_state { 1.0 } else { 0.0 },
            theme::SPRING_FAST_SPATIAL,
        );
        let bubble_alpha = theme::spring(
            &ctx,
            id.with("bubble-a"),
            if active_state { 1.0 } else { 0.0 },
            theme::SPRING_FAST_EFFECTS,
        )
        .clamp(0.0, 1.0);
        if bubble_alpha > 0.01 {
            let text = value_text(current);
            let galley = layout(ui, &text, Type::LabelLarge, p.inverse_on_surface);
            let base = Vec2::new((galley.size().x + SPACE_24).max(48.0), 44.0);
            let scale = (0.75 + 0.25 * bubble_scale).max(0.5);
            let size = base * scale;
            let bottom = handle.top() - SPACE_12 * bubble_scale.max(0.0);
            let left_x =
                (x - size.x * 0.5).clamp(rect.left(), (rect.right() - size.x).max(rect.left()));
            let at = Rect::from_min_size(Pos2::new(left_x, bottom - size.y), size);
            let layer = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                id.with("bubble-layer"),
            ));
            layer.rect_filled(at, RADIUS_FULL, p.inverse_surface.gamma_multiply(bubble_alpha));
            let text_color = p.inverse_on_surface.gamma_multiply(bubble_alpha);
            layer.galley(at.center() - galley.size() * 0.5, galley, text_color);
        }

        resp
    }
}

/// Expressive slider with a split track, a vertical handle and discrete stops.
pub fn slider(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    value: &mut u32,
    min: u32,
    max: u32,
    suffix: &str,
) -> Response {
    Slider::new(label, value, min, max, suffix).show(ui, p)
}

// ---------------------------------------------------------------- text input

/// Paints the outline and floating label of an outlined text field. Focus,
/// hover and the label lift are eased so the field never jumps between states.
#[allow(clippy::too_many_arguments)]
fn paint_outlined_field(
    ui: &Ui,
    p: &Palette,
    id: egui::Id,
    rect: Rect,
    label: &str,
    floating: bool,
    focused: bool,
    hovered: bool,
    bg: Color32,
) {
    let enabled = ui.is_enabled();
    let painter = ui.painter();
    let focus = fade(ui, id.with("focus"), enabled && focused);
    let hover = fade(ui, id.with("hover"), enabled && hovered);
    let (stroke, label_color) = if enabled {
        let outline = lerp_color(lerp_color(p.outline, p.on_surface, hover), p.primary, focus);
        (
            Stroke::new(1.0 + focus, outline),
            lerp_color(p.on_surface_variant, p.primary, focus),
        )
    } else {
        (
            Stroke::new(1.0_f32, p.on_surface.gamma_multiply(DISABLED_CONTAINER)),
            disabled(p.on_surface),
        )
    };
    painter.rect_stroke(rect.shrink(stroke.width), RADIUS_XS, stroke);
    if label.is_empty() {
        return;
    }
    let lift = fade(ui, id.with("float"), floating);
    let (large, small) = (Type::BodyLarge.size(), Type::BodySmall.size());
    let font = egui::FontId::new((large + (small - large) * lift).round(), Type::BodyLarge.family());
    let galley = painter.layout_no_wrap(crate::i18n::tr(label).into_owned(), font, label_color);
    let pos = Pos2::new(
        rect.left() + SPACE_16,
        rect.center().y + (rect.top() - rect.center().y) * lift - galley.size().y / 2.0,
    );
    if lift > 0.0 {
        painter.rect_filled(
            Rect::from_min_size(
                pos - Vec2::new(SPACE_4, 0.0),
                galley.size() + Vec2::new(SPACE_8, 0.0),
            ),
            0.0,
            bg.gamma_multiply(lift),
        );
    }
    painter.galley(pos, galley, label_color);
}

/// M3 outlined text field: 56 dp tall, 4 dp corners, floating label.
/// `bg` is the colour behind the field (used for the label notch).
pub fn text_field(
    ui: &mut Ui,
    p: &Palette,
    id_salt: impl Hash,
    value: &mut String,
    label: &str,
    width: f32,
    bg: Color32,
) -> Response {
    let font = Type::BodyLarge.font();
    let row = ui.fonts(|fonts| fonts.row_height(&font));
    let width = width.min(ui.available_width());
    let padding = Margin::symmetric(SPACE_16, ((56.0 - row) / 2.0).max(0.0));
    let output = egui::TextEdit::singleline(value)
        .id_salt(id_salt)
        .frame(false)
        .font(font)
        .text_color(if ui.is_enabled() {
            p.on_surface
        } else {
            disabled(p.on_surface)
        })
        .char_limit(48)
        .margin(padding)
        .desired_width(width - SPACE_16 * 2.0)
        .show(ui);
    let resp = output.response;
    let focused = resp.has_focus();
    paint_outlined_field(
        ui,
        p,
        resp.id,
        resp.rect + padding,
        label,
        focused || !value.is_empty(),
        focused,
        resp.hovered(),
        bg,
    );
    resp
}

/// M3 exposed dropdown menu (outlined variant). Returns the result of
/// `add` while the menu is open.
#[allow(clippy::too_many_arguments)]
pub fn dropdown<R>(
    ui: &mut Ui,
    p: &Palette,
    id_salt: impl Hash,
    label: &str,
    selected: &str,
    width: f32,
    bg: Color32,
    add: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let enabled = ui.is_enabled();
    let width = width.min(ui.available_width());
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 56.0), Sense::click());
    let resp = pointer(resp, enabled);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, enabled, selected));
    let popup_id = ui.make_persistent_id(id_salt).with("menu");
    if resp.clicked() {
        ui.memory_mut(|memory| memory.toggle_popup(popup_id));
    }
    let mut open = ui.memory(|memory| memory.is_popup_open(popup_id));
    if open && !enabled {
        ui.memory_mut(|memory| memory.close_popup());
        open = false;
    }
    let opacity = theme::motion_progress(
        ui.ctx(),
        popup_id.with("opacity"),
        open,
        theme::MOTION_EFFECTS,
    );
    let fg = if enabled {
        p.on_surface
    } else {
        disabled(p.on_surface)
    };
    paint_outlined_field(
        ui,
        p,
        popup_id,
        rect,
        label,
        true,
        open || resp.has_focus(),
        resp.hovered(),
        bg,
    );
    let text_rect = Rect::from_min_max(
        Pos2::new(rect.left() + SPACE_16, rect.top()),
        Pos2::new(rect.right() - 48.0, rect.bottom()),
    );
    let galley = layout_line(ui, selected, Type::BodyLarge, fg, text_rect.width());
    if galley.elided {
        resp.clone().on_hover_text(crate::i18n::tr(selected));
    }
    ui.painter().with_clip_rect(text_rect).galley(
        Pos2::new(text_rect.left(), rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    let arrow = Rect::from_center_size(
        Pos2::new(rect.right() - 24.0, rect.center().y),
        Vec2::splat(24.0),
    );
    let arrow_color = if enabled { p.on_surface_variant } else { fg };
    for (icon, alpha) in [
        (Icon::ArrowDropDown, 1.0 - opacity),
        (Icon::ArrowDropUp, opacity),
    ] {
        if alpha > 0.0 {
            paint_icon(ui.painter(), arrow, icon, arrow_color.gamma_multiply(alpha));
        }
    }
    if !open {
        return None;
    }
    let mut host = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    host.spacing_mut().menu_margin = Margin::symmetric(0.0, SPACE_8);
    let screen = host.ctx().screen_rect();
    let below = screen.bottom() - rect.bottom();
    let above = rect.top() - screen.top();
    let placement = if below >= 336.0 + 2.0 * SPACE_8 || below >= above {
        egui::AboveOrBelow::Below
    } else {
        egui::AboveOrBelow::Above
    };
    egui::popup::popup_above_or_below_widget(
        &host,
        popup_id,
        &resp,
        placement,
        egui::PopupCloseBehavior::CloseOnClick,
        |ui| {
            ui.set_opacity(opacity);
            ui.set_min_width(width);
            ui.set_max_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical()
                .max_height((below.max(above) - 2.0 * SPACE_8).clamp(48.0, 336.0))
                .auto_shrink([false, true])
                .show(ui, add)
                .inner
        },
    )
}

/// M3 menu item: 48 dp tall, 12 dp padding, trailing check when selected.
pub fn menu_item(ui: &mut Ui, p: &Palette, label: &str, selected: bool) -> Response {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.0), Sense::click());
    let resp = pointer(resp, true);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, label)
    });
    let painter = ui.painter();
    let fg = if selected {
        p.on_secondary_container
    } else {
        p.on_surface
    };
    if selected {
        painter.rect_filled(rect, 0.0, p.secondary_container);
    }
    state_layer(painter, rect, 0.0, fg, &resp);
    let width = rect.width() - SPACE_12 * 2.0 - if selected { 24.0 + SPACE_8 } else { 0.0 };
    let galley = layout_line(ui, label, Type::LabelLarge, fg, width);
    let elided = galley.elided;
    painter.galley(
        Pos2::new(
            rect.left() + SPACE_12,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        fg,
    );
    if selected {
        paint_icon(
            painter,
            Rect::from_center_size(
                Pos2::new(rect.right() - SPACE_12 - 12.0, rect.center().y),
                Vec2::splat(24.0),
            ),
            Icon::Check,
            fg,
        );
    }
    if resp.has_focus() {
        painter.rect_stroke(rect.shrink(2.0), RADIUS_XS, Stroke::new(2.0_f32, p.primary));
    }
    if elided {
        resp.on_hover_text(crate::i18n::tr(label))
    } else {
        resp
    }
}

// ---------------------------------------------------------------- colour

pub const SWATCHES: [[u8; 3]; 10] = [
    [0xFF, 0xFF, 0xFF],
    [0xF4, 0x43, 0x36],
    [0xFF, 0x98, 0x00],
    [0xFF, 0xEB, 0x3B],
    [0x4C, 0xAF, 0x50],
    [0x00, 0xBC, 0xD4],
    [0x21, 0x96, 0xF3],
    [0x3F, 0x51, 0xB5],
    [0x9C, 0x27, 0xB0],
    [0xE9, 0x1E, 0x63],
];

/// Visible diameter of a colour swatch; its touch target is 4 dp larger on
/// every side and the 8 dp gaps are measured between visible circles.
const SWATCH: f32 = 32.0;

fn swatch(
    ui: &mut Ui,
    p: &Palette,
    color: Color32,
    selected: bool,
    icon: Option<Icon>,
    tooltip: &str,
) -> Response {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let id = ui.next_auto_id();
    ui.skip_ahead_auto_ids(1);
    let (target, _) = ui.allocate_exact_size(Vec2::splat(SWATCH), Sense::hover());
    let resp = pointer(ui.interact(target.expand(SPACE_4), id, sense), enabled);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::ColorButton, enabled, selected, tooltip)
    });
    let t = fade(ui, id.with("selected"), selected);
    let painter = ui.painter();
    let c = target.center();
    let radius = SWATCH / 2.0;
    state_layer(painter, target, RADIUS_FULL, p.on_surface, &resp);
    if t > 0.0 {
        painter.circle_stroke(
            c,
            radius - 1.0,
            Stroke::new(2.0_f32, p.primary.gamma_multiply(t)),
        );
    }
    painter.circle_filled(c, radius - 4.0 * t, color);
    painter.circle_stroke(
        c,
        radius - 0.5 - 4.0 * t,
        Stroke::new(1.0_f32, p.outline_variant),
    );
    let luminance = 0.299 * color.r() as f32 + 0.587 * color.g() as f32 + 0.114 * color.b() as f32;
    let ink = if luminance > 150.0 {
        Color32::from_rgb(0x1D, 0x1B, 0x20)
    } else {
        Color32::WHITE
    };
    if let Some(icon) = icon {
        paint_icon(painter, Rect::from_center_size(c, Vec2::splat(16.0)), icon, ink);
    } else if t > 0.0 {
        paint_icon(
            painter,
            Rect::from_center_size(c, Vec2::splat(16.0)),
            Icon::Check,
            ink.gamma_multiply(t),
        );
    }
    if resp.has_focus() {
        painter.circle_stroke(c, radius + 3.5, Stroke::new(3.0_f32, p.secondary));
    }
    resp.on_hover_text(crate::i18n::tr(tooltip))
}

/// Preset colour swatches plus a custom colour picker. Returns true when
/// the colour changed.
pub fn color_picker(ui: &mut Ui, p: &Palette, id_salt: impl Hash, rgb: &mut [u8; 3]) -> bool {
    let mut changed = false;
    ui.scope(|ui| {
        let width_for = |count: usize| count as f32 * (SWATCH + SPACE_8) - SPACE_8;
        let count = SWATCHES.len() + 1;
        if ui.available_width() < width_for(count) {
            ui.set_max_width(width_for(count.div_ceil(2)).min(ui.available_width()));
        }
        ui.spacing_mut().item_spacing = Vec2::splat(SPACE_8);
        ui.spacing_mut().interact_size.y = SWATCH;
        ui.horizontal_wrapped(|ui| {
            for preset in SWATCHES {
                let color = Color32::from_rgb(preset[0], preset[1], preset[2]);
                let hex = format!("#{:02X}{:02X}{:02X}", preset[0], preset[1], preset[2]);
                if swatch(ui, p, color, *rgb == preset, None, &hex).clicked() {
                    *rgb = preset;
                    changed = true;
                }
            }
            let custom = !SWATCHES.contains(rgb);
            let current = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
            let resp = swatch(
                ui,
                p,
                if custom {
                    current
                } else {
                    p.surface_container_highest
                },
                custom,
                Some(Icon::Palette),
                "Свой цвет",
            );
            let popup_id = ui.make_persistent_id(id_salt).with("picker");
            if resp.clicked() {
                ui.memory_mut(|memory| memory.toggle_popup(popup_id));
            }
            let open = ui.is_enabled() && ui.memory(|memory| memory.is_popup_open(popup_id));
            let opacity = fade(ui, popup_id.with("fade"), open);
            if open {
                let area = egui::Area::new(popup_id)
                    .kind(egui::UiKind::Picker)
                    .order(egui::Order::Foreground)
                    .fixed_pos(resp.rect.left_bottom() + Vec2::new(0.0, SPACE_4))
                    .constrain(true)
                    .show(ui.ctx(), |ui| {
                        ui.set_opacity(opacity);
                        Frame::popup(ui.style())
                            .inner_margin(Margin::same(SPACE_16))
                            .show(ui, |ui| {
                                changed |= picker_panel(ui, p, popup_id, rgb);
                            });
                    })
                    .response;
                if !resp.clicked()
                    && (ui.input(|input| input.key_pressed(egui::Key::Escape))
                        || area.clicked_elsewhere())
                {
                    ui.memory_mut(|memory| memory.close_popup());
                }
            }
        });
    });
    changed
}

/// Clips the corners of a rectangular paint job to a rounded rectangle by
/// covering what lies outside with the colour behind it.
fn round_corners(painter: &egui::Painter, rect: Rect, radius: f32, behind: Color32) {
    painter.rect_stroke(
        rect.expand(radius / 2.0),
        radius + radius / 2.0,
        Stroke::new(radius, behind),
    );
}

fn picker_handle(painter: &egui::Painter, center: Pos2, radius: f32, fill: Color32) {
    painter.circle_filled(center, radius + 1.0, Color32::from_black_alpha(60));
    painter.circle_filled(center, radius, Color32::WHITE);
    painter.circle_filled(center, radius - 3.0, fill);
}

/// HSV in gamma (sRGB) space, so the square and slider look the way users expect.
#[derive(Clone, Copy)]
struct Hsv {
    h: f32,
    s: f32,
    v: f32,
}

impl Hsv {
    fn new(h: f32, s: f32, v: f32) -> Self {
        Self { h, s, v }
    }

    fn from_rgb(rgb: [u8; 3]) -> Self {
        let [r, g, b] = rgb.map(|channel| f32::from(channel) / 255.0);
        let max = r.max(g).max(b);
        let delta = max - r.min(g).min(b);
        let hue = if delta == 0.0 {
            0.0
        } else if max == r {
            ((g - b) / delta).rem_euclid(6.0)
        } else if max == g {
            (b - r) / delta + 2.0
        } else {
            (r - g) / delta + 4.0
        };
        Self::new(hue / 6.0, if max == 0.0 { 0.0 } else { delta / max }, max)
    }

    fn to_rgb(self) -> [u8; 3] {
        let sector = self.h.rem_euclid(1.0) * 6.0;
        let fraction = sector.fract();
        let (p, q, t) = (
            self.v * (1.0 - self.s),
            self.v * (1.0 - self.s * fraction),
            self.v * (1.0 - self.s * (1.0 - fraction)),
        );
        let (r, g, b) = match sector as u32 {
            0 => (self.v, t, p),
            1 => (q, self.v, p),
            2 => (p, self.v, t),
            3 => (p, q, self.v),
            4 => (t, p, self.v),
            _ => (self.v, p, q),
        };
        [r, g, b].map(|channel| (channel * 255.0).round() as u8)
    }

    fn color(self) -> Color32 {
        let [r, g, b] = self.to_rgb();
        Color32::from_rgb(r, g, b)
    }
}

/// Saturation / value square, hue slider and hex field in the M3 style.
fn picker_panel(ui: &mut Ui, p: &Palette, id: egui::Id, rgb: &mut [u8; 3]) -> bool {
    const WIDTH: f32 = 280.0;
    const HEIGHT: f32 = 160.0;
    let behind = p.surface_container;
    let mut hsva = match ui.data(|data| data.get_temp::<[f32; 3]>(id)) {
        Some([h, s, v]) if Hsv::new(h, s, v).to_rgb() == *rgb => Hsv::new(h, s, v),
        _ => Hsv::from_rgb(*rgb),
    };
    let mut changed = false;
    ui.spacing_mut().item_spacing.y = SPACE_16;
    ui.set_width(WIDTH);

    let ctx = ui.ctx().clone();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(WIDTH, HEIGHT), Sense::click_and_drag());
    let resp = pointer(resp, true);
    if resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on() {
        if let Some(pos) = resp.interact_pointer_pos() {
            hsva.s = ((pos.x - rect.left()) / WIDTH).clamp(0.0, 1.0);
            hsva.v = 1.0 - ((pos.y - rect.top()) / HEIGHT).clamp(0.0, 1.0);
            changed = true;
        }
    }
    let anim_s =
        theme::spring(&ctx, id.with("sv-s"), hsva.s, theme::SPRING_SLIDER).clamp(0.0, 1.0);
    let anim_v =
        theme::spring(&ctx, id.with("sv-v"), hsva.v, theme::SPRING_SLIDER).clamp(0.0, 1.0);
    let sv_pressed = resp.is_pointer_button_down_on() || resp.dragged();
    let sv_radius = theme::spring(
        &ctx,
        id.with("sv-r"),
        if sv_pressed { 12.0 } else { 10.0 },
        theme::SPRING_FAST_SPATIAL,
    )
    .max(6.0);
    let (cols, rows) = (24_u32, 12_u32);
    let mut mesh = egui::epaint::Mesh::default();
    for row in 0..=rows {
        for col in 0..=cols {
            let (s, v) = (col as f32 / cols as f32, 1.0 - row as f32 / rows as f32);
            mesh.colored_vertex(
                Pos2::new(rect.left() + WIDTH * s, rect.top() + HEIGHT * (1.0 - v)),
                Hsv::new(hsva.h, s, v).color(),
            );
        }
    }
    for row in 0..rows {
        for col in 0..cols {
            let i = row * (cols + 1) + col;
            mesh.add_triangle(i, i + 1, i + cols + 1);
            mesh.add_triangle(i + 1, i + cols + 2, i + cols + 1);
        }
    }
    let painter = ui.painter();
    painter.add(Shape::mesh(mesh));
    round_corners(painter, rect, RADIUS_SM, behind);
    picker_handle(
        painter,
        Pos2::new(
            rect.left() + WIDTH * anim_s,
            rect.top() + HEIGHT * (1.0 - anim_v),
        ),
        sv_radius,
        Hsv::new(hsva.h, hsva.s, hsva.v).color(),
    );

    let (hue_rect, hue_resp) =
        ui.allocate_exact_size(Vec2::new(WIDTH, 44.0), Sense::click_and_drag());
    let hue_resp = pointer(hue_resp, true);
    let hue_left = hue_rect.left() + SLIDER_HANDLE_WIDTH * 0.5;
    let hue_right = hue_rect.right() - SLIDER_HANDLE_WIDTH * 0.5;
    let hue_span = (hue_right - hue_left).max(1.0);
    if hue_resp.dragged() || hue_resp.clicked() || hue_resp.is_pointer_button_down_on() {
        if let Some(pos) = hue_resp.interact_pointer_pos() {
            hsva.h = ((pos.x - hue_left) / hue_span).clamp(0.0, 1.0);
            changed = true;
        }
    }
    if hue_resp.has_focus() {
        ui.input_mut(|input| {
            use egui::{Key, Modifiers};
            if input.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                hsva.h = (hsva.h - 0.02).clamp(0.0, 1.0);
                changed = true;
            }
            if input.consume_key(Modifiers::NONE, Key::ArrowRight) {
                hsva.h = (hsva.h + 0.02).clamp(0.0, 1.0);
                changed = true;
            }
        });
    }
    let anim_h =
        theme::spring(&ctx, id.with("hue-pos"), hsva.h, theme::SPRING_SLIDER).clamp(0.0, 1.0);
    let hue_active =
        hue_resp.is_pointer_button_down_on() || hue_resp.dragged() || hue_resp.has_focus();
    let hue_handle_w = theme::spring(
        &ctx,
        id.with("hue-w"),
        if hue_active {
            SLIDER_HANDLE_ACTIVE_WIDTH
        } else {
            SLIDER_HANDLE_WIDTH
        },
        theme::SPRING_FAST_SPATIAL,
    )
    .max(1.5);
    let hue_x = hue_left + hue_span * anim_h;
    let hue_gap = hue_handle_w * 0.5 + SLIDER_GAP;
    let track = Rect::from_min_max(
        Pos2::new(hue_left, hue_rect.center().y - 8.0),
        Pos2::new(hue_right, hue_rect.center().y + 8.0),
    );
    let painter = ui.painter();
    for (seg, left_r, right_r) in [
        (track.with_max_x(hue_x - hue_gap), 8.0_f32, SLIDER_SEAM),
        (track.with_min_x(hue_x + hue_gap), SLIDER_SEAM, 8.0_f32),
    ] {
        let w = seg.width();
        if w <= 0.5 {
            continue;
        }
        let h0 = ((seg.left() - hue_left) / hue_span).clamp(0.0, 1.0);
        let h1 = ((seg.right() - hue_left) / hue_span).clamp(0.0, 1.0);
        let mut stops = Vec::with_capacity(8);
        stops.push(h0);
        for step in 1..6_u32 {
            let hs = step as f32 / 6.0;
            if hs > h0 + 1e-4 && hs < h1 - 1e-4 {
                stops.push(hs);
            }
        }
        stops.push(h1);
        let mut mesh = egui::epaint::Mesh::default();
        for &hs in &stops {
            let sx = hue_left + hue_span * hs;
            let color = Hsv::new(hs, 1.0, 1.0).color();
            mesh.colored_vertex(Pos2::new(sx, seg.top()), color);
            mesh.colored_vertex(Pos2::new(sx, seg.bottom()), color);
        }
        for idx in 0..(stops.len() as u32 - 1) {
            let i = idx * 2;
            mesh.add_triangle(i, i + 1, i + 2);
            mesh.add_triangle(i + 1, i + 3, i + 2);
        }
        painter.add(Shape::mesh(mesh));
        let h_half = seg.height() * 0.5;
        let (nw, ne) = if left_r >= right_r {
            let r_in = right_r.min(w * 0.5).min(h_half);
            let r_out = left_r.min((w - r_in).max(0.0)).min(h_half);
            (r_out, r_in)
        } else {
            let r_in = left_r.min(w * 0.5).min(h_half);
            let r_out = right_r.min((w - r_in).max(0.0)).min(h_half);
            (r_in, r_out)
        };
        let mask = 8.0_f32;
        painter.rect_stroke(
            seg.expand(mask * 0.5),
            Rounding {
                nw: nw + mask * 0.5,
                sw: nw + mask * 0.5,
                ne: ne + mask * 0.5,
                se: ne + mask * 0.5,
            },
            Stroke::new(mask, behind),
        );
    }
    let hue_handle = Rect::from_center_size(
        Pos2::new(hue_x, hue_rect.center().y),
        Vec2::new(hue_handle_w, 44.0),
    );
    painter.rect_filled(hue_handle, RADIUS_FULL, p.on_surface);
    focus_ring(painter, p, hue_handle, hue_handle_w * 0.5, &hue_resp);

    let hex_id = id.with("hex");
    let mut hex = ui
        .data(|data| data.get_temp::<String>(hex_id))
        .unwrap_or_default();
    let typed = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = SPACE_12;
        let (swatch, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
        let [r, g, b] = hsva.to_rgb();
        ui.painter()
            .circle_filled(swatch.center(), 20.0, Color32::from_rgb(r, g, b));
        ui.painter().circle_stroke(
            swatch.center(),
            19.5,
            Stroke::new(1.0_f32, p.outline_variant),
        );
        let field = text_field(ui, p, id.with("hex-field"), &mut hex, "HEX", WIDTH - 40.0 - SPACE_12, behind);
        (field.changed(), field.has_focus())
    });
    let (edited, focused) = typed.inner;
    if edited {
        let digits = hex.trim().trim_start_matches('#');
        if digits.len() == 6 {
            if let Ok(value) = u32::from_str_radix(digits, 16) {
                let [_, r, g, b] = value.to_be_bytes();
                hsva = Hsv::from_rgb([r, g, b]);
                changed = true;
            }
        }
    }
    if changed {
        *rgb = hsva.to_rgb();
    }
    if !focused || changed && !edited {
        let [r, g, b] = *rgb;
        hex = format!("{r:02X}{g:02X}{b:02X}");
    }
    ui.data_mut(|data| {
        data.insert_temp(id, [hsva.h, hsva.s, hsva.v]);
        data.insert_temp(hex_id, hex);
    });
    changed
}

// ---------------------------------------------------------------- misc

/// An outlined card whose header shares its outer silhouette and hit area.
/// Returns whether the card is currently collapsing.
pub fn disclosure_card(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    supporting: &str,
    open: &mut bool,
    body: impl FnOnce(&mut Ui),
) -> bool {
    let shown = card_frame(p, CardVariant::Outlined)
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let (header, progress) = expand_header(ui, p, title, supporting, open);
            reveal(ui, header.id.with("body"), *open, progress, Some(p.surface), |ui| {
                Frame::none()
                    .inner_margin(Margin {
                        left: SPACE_16,
                        right: SPACE_16,
                        top: 0.0,
                        bottom: SPACE_16,
                    })
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = SPACE_8;
                        body(ui);
                    });
            });
            !*open && progress > 0.0
        });
    card_outline(ui, p, shown.response.rect);
    shown.inner
}

/// Lay out the complete body, but reserve and paint only the animated slice.
pub fn reveal(
    ui: &mut Ui,
    id: egui::Id,
    open: bool,
    progress: f32,
    edge_fill: Option<Color32>,
    body: impl FnOnce(&mut Ui),
) {
    if !open && progress <= 0.0 {
        return;
    }
    let available = ui.available_rect_before_wrap();
    let height = ui.data(|data| data.get_temp::<f32>(id)).unwrap_or(0.0);
    // Use the same measurement for clipping and layout, even on the first
    // frame or when a resize makes the body reflow.
    let animating = progress < 1.0;
    let shown_height = height * progress;
    let edge_y = available.top()
        + if edge_fill.is_some() {
            (shown_height - SPACE_16).max(0.0)
        } else {
            shown_height
        };
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id)
            .max_rect(available)
            .layout(Layout::top_down(Align::Min)),
    );
    if animating {
        child.shrink_clip_rect(available.with_max_y(edge_y));
        if edge_fill.is_none() {
            child.set_opacity((progress * 1.6).min(1.0));
        }
    }
    body(&mut child);
    let full = child.min_rect();
    let shown = if animating {
        full.with_max_y(full.top() + shown_height)
    } else {
        full
    };
    if let Some(fill) = edge_fill.filter(|_| animating) {
        // Keep the feather inside the animated bottom inset and let it
        // disappear into the padding as the card reaches its full height.
        let feather = (height - shown_height).min(SPACE_24);
        let edge = Rect::from_min_max(
            Pos2::new(available.left() + SPACE_16, (edge_y - feather).max(available.top())),
            Pos2::new(available.right() - SPACE_16, edge_y),
        );
        if edge.is_positive() && child.is_rect_visible(edge) {
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(edge.left_top(), Color32::TRANSPARENT);
            mesh.colored_vertex(edge.right_top(), Color32::TRANSPARENT);
            mesh.colored_vertex(edge.right_bottom(), fill);
            mesh.colored_vertex(edge.left_bottom(), fill);
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            child.painter().add(Shape::mesh(mesh));
        }
    }
    if !open && child.clip_rect().is_positive() {
        child.interact(
            shown.intersect(child.clip_rect()),
            id.with("block"),
            Sense::click_and_drag(),
        );
    }
    if height != full.height() && animating {
        ui.ctx().request_repaint();
    }
    ui.data_mut(|data| data.insert_temp(id, full.height()));
    let spacing = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = spacing * progress;
    ui.advance_cursor_after_rect(shown);
    ui.spacing_mut().item_spacing.y = spacing;
}

fn expand_header(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    supporting: &str,
    open: &mut bool,
) -> (Response, f32) {
    let width = ui.available_width();
    let text_width = width - SPACE_16 * 3.0 - 24.0;
    let title_g = layout_wrapped(ui, title, Type::TitleMedium, p.on_surface, text_width);
    let sub_g = layout_wrapped(
        ui,
        supporting,
        Type::BodyMedium,
        p.on_surface_variant,
        text_width,
    );
    let total = title_g.size().y + SPACE_4 + sub_g.size().y;
    let height = (total + 2.0 * SPACE_16).max(72.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let resp = pointer(resp, true);
    if resp.clicked() {
        *open = !*open;
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::CollapsingHeader, true, *open, title)
    });
    let painter = ui.painter();
    let target = f32::from(*open);
    let duration = theme::motion_duration(ui.ctx(), theme::MOTION_DISCLOSURE);
    let value = ui.ctx().animate_value_with_time(resp.id, target, duration);
    let t = if duration == 0.0 { target } else { value };
    let progress = t * t * (3.0 - 2.0 * t);
    let bottom = theme::RADIUS_XL * (1.0 - progress);
    let rounding = Rounding {
        nw: theme::RADIUS_XL,
        ne: theme::RADIUS_XL,
        sw: bottom,
        se: bottom,
    };
    state_layer(painter, rect, rounding, p.on_surface, &resp);
    if resp.has_focus() {
        painter.rect_stroke(
            rect.shrink(3.0),
            rounding - Rounding::same(3.0),
            Stroke::new(2.0, p.secondary),
        );
    }
    let x = rect.left() + SPACE_16;
    let y = rect.center().y - total / 2.0;
    let sub_y = y + title_g.size().y + SPACE_4;
    painter.galley(Pos2::new(x, y), title_g, p.on_surface);
    painter.galley(Pos2::new(x, sub_y), sub_g, p.on_surface_variant);
    let center = Pos2::new(rect.right() - SPACE_16 - 12.0, rect.center().y);
    let rot = egui::emath::Rot2::from_angle(std::f32::consts::PI * progress);
    let points = [(-6.0, -3.0), (0.0, 3.0), (6.0, -3.0)]
        .map(|(x, y)| center + rot * Vec2::new(x, y))
        .to_vec();
    painter.add(Shape::line(
        points,
        Stroke::new(1.8_f32, p.on_surface_variant),
    ));
    (resp, progress)
}

pub fn keycap(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    index: u32,
    color: Option<Color32>,
    selected: bool,
    width: f32,
    accent_only: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 48.0), Sense::click_and_drag());
    let resp = pointer(resp, true);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, label)
    });
    let t = fade(ui, resp.id.with("selected"), selected);
    let (fill, fg) = match color.filter(|_| !accent_only) {
        Some(color) => {
            let luminance =
                0.299 * color.r() as f32 + 0.587 * color.g() as f32 + 0.114 * color.b() as f32;
            let ink = if luminance > 150.0 {
                Color32::from_rgb(0x1D, 0x1B, 0x20)
            } else {
                Color32::WHITE
            };
            (color, ink)
        }
        None => (
            lerp_color(p.surface_container_high, p.secondary_container, t),
            lerp_color(p.on_surface, p.on_secondary_container, t),
        ),
    };
    let painter = ui.painter();
    painter.rect_filled(rect, RADIUS_SM, fill);
    if color.is_some() {
        painter.rect_stroke(rect.shrink(0.5), RADIUS_SM, Stroke::new(1.0_f32, p.outline_variant));
    }
    if accent_only {
        if let Some(accent) = color {
            let strip = Rect::from_center_size(
                Pos2::new(rect.center().x, rect.bottom() - 6.0),
                Vec2::new((rect.width() - 14.0).max(4.0), 3.0),
            );
            painter.rect_filled(strip, RADIUS_FULL, accent);
        }
    }
    state_layer(painter, rect, RADIUS_SM, fg, &resp);
    if t > 0.0 {
        painter.rect_stroke(
            rect.shrink(2.0),
            RADIUS_SM,
            Stroke::new(2.5_f32, p.primary.gamma_multiply(t)),
        );
        painter.rect_stroke(
            rect.shrink(4.5),
            RADIUS_SM - 2.0,
            Stroke::new(1.0_f32, fg.gamma_multiply(t * 0.8)),
        );
    }
    let center = rect.center();
    let direction = match label {
        "←" => Some(-Vec2::X),
        "→" => Some(Vec2::X),
        "↑" => Some(-Vec2::Y),
        "↓" => Some(Vec2::Y),
        _ => None,
    };
    if let Some(direction) = direction {
        let perpendicular = Vec2::new(-direction.y, direction.x);
        let tip = center + direction * 5.0;
        let stroke = Stroke::new(1.5_f32, fg);
        painter.line_segment([center - direction * 5.0, tip], stroke);
        painter.add(Shape::line(
            vec![
                tip - direction * 4.0 + perpendicular * 3.5,
                tip,
                tip - direction * 4.0 - perpendicular * 3.5,
            ],
            stroke,
        ));
    } else {
        let role = if width < 40.0 {
            Type::LabelSmall
        } else {
            Type::LabelMedium
        };
        let galley = layout_line(ui, label, role, fg, rect.width() - SPACE_8);
        painter.galley(center - galley.size() / 2.0, galley, fg);
    }
    focus_ring(painter, p, rect, RADIUS_SM, &resp);
    resp.on_hover_text(format!("{} · {index}", crate::i18n::tr(label)))
}

/// Height `add` needs at `width`, measured in an invisible pass so that
/// siblings can be matched in height or centred without a frame of lag.
pub fn measure(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui)) -> f32 {
    let mut probe = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("measure")
            .max_rect(Rect::from_min_size(
                ui.next_widget_position(),
                Vec2::new(width, 10_000.0),
            ))
            .layout(Layout::top_down(Align::Min))
            .invisible(),
    );
    add(&mut probe);
    probe.min_rect().height()
}

/// Centered content column with a maximum width and equal outer gutters.
pub fn centered<R>(ui: &mut Ui, max_width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let available = ui.available_rect_before_wrap();
    let width = available.width().min(max_width);
    let origin = available.min + Vec2::new(((available.width() - width) / 2.0).floor(), 0.0);
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_size(
                origin,
                Vec2::new(width, available.height()),
            ))
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            ui.set_width(width);
            add(ui)
        },
    )
    .inner
}

// ---------------------------------------------------------------- icons

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Keyboard,
    Bulb,
    Grid,
    Layers,
    Activity,
    Refresh,
    Sun,
    Moon,
    Plug,
    Battery,
    Check,
    Close,
    Usb,
    Shield,
    Download,
    Info,
    Chevron,
    ArrowDropDown,
    ArrowDropUp,
    Copy,
    Add,
    Palette,
    Warning,
}

pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let w = rect.width().min(rect.height());
    let s = w / 24.0;
    let origin = Pos2::new(rect.center().x - 12.0 * s, rect.center().y - 12.0 * s);
    let at = |x: f32, y: f32| Pos2::new(origin.x + x * s, origin.y + y * s);
    let st = Stroke::new(1.8 * s, color);
    let r = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(at(x0, y0), at(x1, y1));
    match icon {
        Icon::Keyboard => {
            painter.rect_stroke(r(2.0, 5.0, 22.0, 19.0), Rounding::same(3.0 * s), st);
            for row in 0..2 {
                for col in 0..5 {
                    let x = 4.5 + col as f32 * 3.3;
                    let y = 8.0 + row as f32 * 3.2;
                    painter.rect_filled(r(x, y, x + 1.8, y + 1.6), Rounding::ZERO, color);
                }
            }
            painter.line_segment([at(7.0, 16.0), at(17.0, 16.0)], st);
        }
        Icon::Bulb => {
            painter.circle_stroke(at(12.0, 10.0), 5.0 * s, st);
            painter.line_segment([at(10.0, 16.0), at(10.0, 19.0)], st);
            painter.line_segment([at(14.0, 16.0), at(14.0, 19.0)], st);
            painter.line_segment([at(10.0, 20.0), at(14.0, 20.0)], st);
            painter.line_segment([at(12.0, 6.0), at(12.0, 14.0)], st);
        }
        Icon::Grid => {
            for (x, y) in [(3.0, 3.0), (13.0, 3.0), (3.0, 13.0), (13.0, 13.0)] {
                painter.rect_stroke(r(x, y, x + 8.0, y + 8.0), Rounding::same(2.0 * s), st);
            }
        }
        Icon::Layers => {
            painter.add(Shape::closed_line(
                vec![at(12.0, 3.0), at(21.0, 8.0), at(12.0, 13.0), at(3.0, 8.0)],
                st,
            ));
            painter.line_segment([at(3.0, 12.0), at(12.0, 17.0)], st);
            painter.line_segment([at(21.0, 12.0), at(12.0, 17.0)], st);
            painter.line_segment([at(3.0, 16.0), at(12.0, 21.0)], st);
            painter.line_segment([at(21.0, 16.0), at(12.0, 21.0)], st);
        }
        Icon::Activity => {
            painter.add(Shape::line(
                vec![
                    at(2.0, 13.0),
                    at(6.0, 13.0),
                    at(8.0, 6.0),
                    at(12.0, 19.0),
                    at(15.0, 10.0),
                    at(17.0, 13.0),
                    at(22.0, 13.0),
                ],
                st,
            ));
        }
        Icon::Refresh => {
            let mut points = Vec::new();
            for step in 0..=24 {
                let angle = -0.6 + step as f32 / 24.0 * 5.2;
                points.push(at(12.0 + 8.0 * angle.cos(), 12.0 + 8.0 * angle.sin()));
            }
            painter.add(Shape::line(points, st));
            painter.add(Shape::convex_polygon(
                vec![at(18.6, 3.6), at(21.4, 8.2), at(16.2, 8.6)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Sun => {
            painter.circle_stroke(at(12.0, 12.0), 4.2 * s, st);
            for n in 0..8 {
                let angle = n as f32 * std::f32::consts::PI / 4.0;
                painter.line_segment(
                    [
                        at(12.0 + 6.8 * angle.cos(), 12.0 + 6.8 * angle.sin()),
                        at(12.0 + 9.2 * angle.cos(), 12.0 + 9.2 * angle.sin()),
                    ],
                    st,
                );
            }
        }
        Icon::Moon => {
            painter.add(Shape::closed_line(
                vec![
                    at(13.0, 3.7),
                    at(9.4, 4.1),
                    at(6.0, 6.4),
                    at(4.2, 9.9),
                    at(4.5, 14.1),
                    at(7.0, 17.7),
                    at(10.6, 19.7),
                    at(14.8, 19.4),
                    at(18.3, 16.8),
                    at(20.0, 13.6),
                    at(16.4, 14.1),
                    at(13.5, 12.8),
                    at(11.7, 10.2),
                    at(11.6, 7.1),
                ],
                st,
            ));
        }
        Icon::Plug => {
            painter.rect_stroke(r(7.0, 10.0, 17.0, 19.0), Rounding::same(3.0 * s), st);
            painter.line_segment([at(10.0, 4.0), at(10.0, 10.0)], st);
            painter.line_segment([at(14.0, 4.0), at(14.0, 10.0)], st);
            painter.line_segment([at(12.0, 19.0), at(12.0, 22.0)], st);
        }
        Icon::Battery => {
            painter.rect_stroke(r(3.0, 7.0, 19.0, 17.0), Rounding::same(2.0 * s), st);
            painter.rect_filled(r(19.5, 10.0, 22.0, 14.0), Rounding::same(1.0), color);
            painter.rect_filled(r(5.0, 9.0, 12.0, 15.0), Rounding::ZERO, color);
        }
        Icon::Check => {
            painter.add(Shape::line(
                vec![at(5.0, 12.5), at(10.0, 17.5), at(19.0, 7.0)],
                Stroke::new(2.2 * s, color),
            ));
        }
        Icon::Close => {
            painter.line_segment([at(6.0, 6.0), at(18.0, 18.0)], st);
            painter.line_segment([at(18.0, 6.0), at(6.0, 18.0)], st);
        }
        Icon::Usb => {
            painter.line_segment([at(12.0, 3.0), at(12.0, 20.0)], st);
            painter.add(Shape::convex_polygon(
                vec![at(12.0, 2.0), at(9.5, 6.0), at(14.5, 6.0)],
                color,
                Stroke::NONE,
            ));
            painter.circle_filled(at(12.0, 20.0), 2.0 * s, color);
            painter.line_segment([at(12.0, 10.0), at(7.0, 14.0)], st);
            painter.circle_filled(at(6.0, 15.0), 1.8 * s, color);
            painter.line_segment([at(12.0, 13.0), at(17.0, 9.0)], st);
            painter.rect_filled(r(16.0, 6.5, 18.5, 9.0), Rounding::ZERO, color);
        }
        Icon::Shield => {
            painter.add(Shape::closed_line(
                vec![
                    at(12.0, 2.5),
                    at(20.0, 6.0),
                    at(20.0, 12.0),
                    at(12.0, 21.5),
                    at(4.0, 12.0),
                    at(4.0, 6.0),
                ],
                st,
            ));
            painter.add(Shape::line(
                vec![at(8.0, 12.0), at(11.0, 15.0), at(16.0, 9.0)],
                Stroke::new(1.8 * s, color),
            ));
        }
        Icon::Download => {
            painter.line_segment([at(12.0, 3.0), at(12.0, 15.0)], st);
            painter.add(Shape::line(
                vec![at(7.0, 10.0), at(12.0, 15.5), at(17.0, 10.0)],
                st,
            ));
            painter.add(Shape::line(
                vec![at(4.0, 19.0), at(4.0, 21.0), at(20.0, 21.0), at(20.0, 19.0)],
                st,
            ));
        }
        Icon::Info => {
            painter.circle_stroke(at(12.0, 12.0), 9.0 * s, st);
            painter.circle_filled(at(12.0, 7.5), 1.3 * s, color);
            painter.line_segment([at(12.0, 11.0), at(12.0, 17.0)], st);
        }
        Icon::Chevron => {
            painter.add(Shape::line(
                vec![at(9.0, 6.0), at(15.0, 12.0), at(9.0, 18.0)],
                st,
            ));
        }
        Icon::ArrowDropDown => {
            painter.add(Shape::convex_polygon(
                vec![at(7.0, 10.0), at(17.0, 10.0), at(12.0, 15.0)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::ArrowDropUp => {
            painter.add(Shape::convex_polygon(
                vec![at(7.0, 14.0), at(12.0, 9.0), at(17.0, 14.0)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Copy => {
            painter.rect_stroke(r(8.0, 8.0, 20.0, 20.0), Rounding::same(2.0 * s), st);
            painter.add(Shape::line(
                vec![
                    at(5.0, 16.0),
                    at(4.0, 16.0),
                    at(4.0, 4.0),
                    at(16.0, 4.0),
                    at(16.0, 5.0),
                ],
                st,
            ));
        }
        Icon::Add => {
            painter.line_segment([at(12.0, 5.0), at(12.0, 19.0)], st);
            painter.line_segment([at(5.0, 12.0), at(19.0, 12.0)], st);
        }
        Icon::Palette => {
            painter.circle_stroke(at(12.0, 12.0), 9.0 * s, st);
            for (x, y) in [(8.0, 10.0), (12.0, 7.5), (16.0, 10.0), (15.0, 15.0)] {
                painter.circle_filled(at(x, y), 1.4 * s, color);
            }
        }
        Icon::Warning => {
            painter.add(Shape::closed_line(
                vec![at(12.0, 3.0), at(22.0, 20.0), at(2.0, 20.0)],
                st,
            ));
            painter.line_segment([at(12.0, 9.0), at(12.0, 14.0)], st);
            painter.circle_filled(at(12.0, 17.0), 1.2 * s, color);
        }
    }
}
