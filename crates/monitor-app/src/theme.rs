use egui::{Color32, Rounding, Stroke, Visuals};

pub const BG_CANVAS: Color32 = Color32::from_rgb(0x08, 0x0B, 0x11);
pub const BG_SURFACE: Color32 = Color32::from_rgb(0x10, 0x15, 0x20);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(0x16, 0x1E, 0x2E);
pub const BG_PANE: Color32 = Color32::from_rgb(0x05, 0x07, 0x0B);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x1C, 0x26, 0x38);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(0x2C, 0x3B, 0x55);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xF1, 0xF5, 0xF9);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0x94, 0xA3, 0xB8);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x64, 0x74, 0x8B);
pub const ACCENT: Color32 = Color32::from_rgb(0x38, 0xBD, 0xF8);
pub const ACCENT_STRONG: Color32 = Color32::from_rgb(0x02, 0x84, 0xC7);
pub const STATUS_ONLINE: Color32 = Color32::from_rgb(0x22, 0xC5, 0x5E);
pub const STATUS_CONNECTING: Color32 = Color32::from_rgb(0xF5, 0x9E, 0x0B);
pub const STATUS_OFFLINE: Color32 = Color32::from_rgb(0xEF, 0x44, 0x44);

pub fn apply_monitor_theme(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();
    visuals.window_fill = BG_SURFACE;
    visuals.panel_fill = BG_CANVAS;
    visuals.faint_bg_color = BG_SURFACE;
    visuals.extreme_bg_color = BG_PANE;
    visuals.selection.bg_fill = ACCENT_STRONG;
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);

    visuals.widgets.noninteractive.bg_fill = BG_SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);

    visuals.widgets.inactive.bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.weak_bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.rounding = Rounding::same(6.0);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x1E, 0x29, 0x3B);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x1E, 0x29, 0x3B);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.rounding = Rounding::same(6.0);

    visuals.widgets.active.bg_fill = ACCENT_STRONG;
    visuals.widgets.active.weak_bg_fill = ACCENT_STRONG;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.rounding = Rounding::same(6.0);

    ctx.set_visuals(visuals);
}

pub fn status_color(state_name: &str) -> Color32 {
    match state_name {
        "online" => STATUS_ONLINE,
        "connecting" => STATUS_CONNECTING,
        _ => STATUS_OFFLINE,
    }
}
