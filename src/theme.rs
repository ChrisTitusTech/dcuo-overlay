//! Compact, modern dark/light styling and reusable HUD primitives for egui.
use eframe::egui::{self, Color32, CornerRadius, Margin, Stroke, Vec2};

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub bg: Color32,
    pub dock_bg: Color32,
    pub nav_bg: Color32,
    pub card_bg: Color32,
    pub card_stroke: Color32,
    pub elevated_bg: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_bg: Color32,
    pub green: Color32,
    pub green_bg: Color32,
    pub amber: Color32,
    pub amber_bg: Color32,
    pub red: Color32,
    pub red_fill: Color32,
    pub red_stroke: Color32,
    pub track_bg: Color32,
}

impl Palette {
    pub fn from_dark(dark: bool) -> Self {
        if dark {
            Self {
                bg: Color32::from_rgb(15, 19, 26),
                dock_bg: Color32::from_rgb(13, 17, 24),
                nav_bg: Color32::from_rgb(19, 24, 34),
                card_bg: Color32::from_rgb(22, 27, 36),
                card_stroke: Color32::from_rgb(37, 46, 62),
                elevated_bg: Color32::from_rgb(31, 41, 58),
                text: Color32::from_rgb(226, 232, 240),
                muted: Color32::from_rgb(131, 145, 167),
                accent: Color32::from_rgb(125, 211, 252),
                accent_bg: Color32::from_rgba_unmultiplied(56, 189, 248, 30),
                green: Color32::from_rgb(134, 239, 172),
                green_bg: Color32::from_rgba_unmultiplied(34, 197, 94, 30),
                amber: Color32::from_rgb(252, 211, 77),
                amber_bg: Color32::from_rgba_unmultiplied(245, 158, 11, 30),
                red: Color32::from_rgb(252, 165, 165),
                red_fill: Color32::from_rgb(153, 27, 27),
                red_stroke: Color32::from_rgb(220, 38, 38),
                track_bg: Color32::from_rgb(13, 17, 23),
            }
        } else {
            Self {
                bg: Color32::from_rgb(244, 246, 249),
                dock_bg: Color32::from_rgb(236, 240, 245),
                nav_bg: Color32::from_rgb(248, 250, 252),
                card_bg: Color32::from_rgb(255, 255, 255),
                card_stroke: Color32::from_rgb(212, 220, 231),
                elevated_bg: Color32::from_rgb(226, 232, 240),
                text: Color32::from_rgb(15, 23, 42),
                muted: Color32::from_rgb(71, 85, 105),
                accent: Color32::from_rgb(2, 132, 199),
                accent_bg: Color32::from_rgba_unmultiplied(2, 132, 199, 26),
                green: Color32::from_rgb(21, 128, 61),
                green_bg: Color32::from_rgba_unmultiplied(22, 163, 74, 26),
                amber: Color32::from_rgb(180, 83, 9),
                amber_bg: Color32::from_rgba_unmultiplied(217, 119, 6, 26),
                red: Color32::from_rgb(185, 28, 28),
                red_fill: Color32::from_rgb(185, 28, 28),
                red_stroke: Color32::from_rgb(153, 27, 27),
                track_bg: Color32::from_rgb(226, 232, 240),
            }
        }
    }

    pub fn of(ui: &egui::Ui) -> Self {
        Self::from_dark(ui.visuals().dark_mode)
    }
}

pub fn apply_theme(ctx: &egui::Context, dark_mode: bool) {
    let p = Palette::from_dark(dark_mode);
    let mut visuals = if dark_mode {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.panel_fill = p.bg;
    visuals.window_fill = p.card_bg;
    visuals.window_stroke = Stroke::new(1.0, p.card_stroke);
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.faint_bg_color = if dark_mode {
        Color32::from_rgb(26, 32, 44)
    } else {
        Color32::from_rgb(241, 245, 249)
    };
    visuals.extreme_bg_color = p.track_bg;
    visuals.override_text_color = Some(p.text);
    visuals.selection.bg_fill = p.accent_bg;
    visuals.selection.stroke = Stroke::new(1.0, p.accent);

    visuals.widgets.noninteractive.bg_fill = p.card_bg;
    visuals.widgets.noninteractive.weak_bg_fill = p.card_bg;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.card_stroke);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(5);

    visuals.widgets.inactive.bg_fill = if dark_mode {
        Color32::from_rgb(25, 31, 43)
    } else {
        Color32::from_rgb(241, 245, 249)
    };
    visuals.widgets.inactive.weak_bg_fill = visuals.widgets.inactive.bg_fill;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, p.card_stroke);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(5);

    visuals.widgets.hovered.bg_fill = p.elevated_bg;
    visuals.widgets.hovered.weak_bg_fill = p.elevated_bg;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(5);

    visuals.widgets.active.bg_fill = p.elevated_bg;
    visuals.widgets.active.weak_bg_fill = p.elevated_bg;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    visuals.widgets.active.corner_radius = CornerRadius::same(5);

    let theme = if dark_mode {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    ctx.set_theme(theme);
    ctx.set_visuals_of(theme, visuals);
    ctx.style_mut_of(theme, |style| {
        style.spacing.item_spacing = Vec2::new(6.0, 5.0);
        style.spacing.button_padding = Vec2::new(8.0, 3.5);
        style.spacing.window_margin = Margin::same(10);
        style.spacing.indent = 14.0;
        style.spacing.interact_size.y = 20.0;
    });
}

pub fn card<R>(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let p = Palette::of(ui);
    egui::Frame::new()
        .fill(p.card_bg)
        .stroke(Stroke::new(1.0, p.card_stroke))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(9, 7))
        .show(ui, add_contents)
        .inner
}

pub fn section_title(ui: &mut egui::Ui, text: &str) {
    let p = Palette::of(ui);
    ui.label(
        egui::RichText::new(text.to_uppercase())
            .size(10.0)
            .strong()
            .color(p.muted),
    );
}

pub fn status_dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

pub fn pill(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) -> egui::Response {
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, fg.linear_multiply(0.45)))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(10.5).strong().color(fg));
        })
        .response
}

pub fn toggle_switch(ui: &mut egui::Ui, on: &mut bool, enabled: bool) -> egui::Response {
    let desired = Vec2::new(30.0, 16.0);
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, mut response) = ui.allocate_exact_size(desired, sense);
    if enabled && response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let p = Palette::of(ui);
        let fill = if *on {
            Color32::from_rgb(34, 197, 94)
        } else if ui.visuals().dark_mode {
            Color32::from_rgb(51, 65, 85)
        } else {
            Color32::from_rgb(148, 163, 184)
        };
        let fill = if enabled {
            fill
        } else {
            fill.linear_multiply(0.55)
        };
        let radius = rect.height() * 0.5;
        ui.painter().rect_filled(rect, radius, fill);
        let knob_x = if *on {
            rect.right() - radius
        } else {
            rect.left() + radius
        };
        let knob = egui::pos2(knob_x, rect.center().y);
        ui.painter()
            .circle_filled(knob, radius - 2.0, Color32::WHITE);
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect,
                radius,
                Stroke::new(1.5, p.accent),
                egui::StrokeKind::Outside,
            );
        }
    }
    response
}

pub fn stop_button(ui: &mut egui::Ui, label: &str, full_width: bool) -> egui::Response {
    let p = Palette::of(ui);
    let button = egui::Button::new(
        egui::RichText::new(label)
            .size(11.0)
            .strong()
            .color(Color32::from_rgb(254, 242, 242)),
    )
    .fill(p.red_fill)
    .stroke(Stroke::new(1.0, p.red_stroke))
    .corner_radius(CornerRadius::same(5));
    if full_width {
        ui.add_sized([ui.available_width(), 24.0], button)
    } else {
        ui.add(button)
    }
}

pub fn cooldown_bar(ui: &mut egui::Ui, fraction: f32, color: Color32) {
    let p = Palette::of(ui);
    let width = ui.available_width().max(24.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 4.5), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        let radius = rect.height() * 0.5;
        ui.painter().rect_filled(rect, radius, p.track_bg);
        let frac = fraction.clamp(0.0, 1.0);
        if frac > 0.0 {
            let fill = egui::Rect::from_min_size(
                rect.min,
                Vec2::new((rect.width() * frac).max(rect.height()), rect.height()),
            );
            ui.painter().rect_filled(fill, radius, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_and_light_palettes_apply_without_panic() {
        let ctx = egui::Context::default();
        for dark in [true, false] {
            apply_theme(&ctx, dark);
            let theme = if dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            };
            assert_eq!(ctx.style_of(theme).visuals.dark_mode, dark);
        }
    }

    #[test]
    fn toggle_switch_renders_both_states() {
        let ctx = egui::Context::default();
        let mut on = false;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            toggle_switch(ui, &mut on, true);
            on = true;
            toggle_switch(ui, &mut on, false);
        });
        output.textures_delta.clear();
    }
}
