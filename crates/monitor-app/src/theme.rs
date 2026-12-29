use std::sync::{Arc, OnceLock};

use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId, Rounding, Stroke, TextStyle, Vec2, Visuals};

pub const BG_CANVAS: Color32 = Color32::from_rgb(0x08, 0x0B, 0x11);
pub const BG_SIDEBAR: Color32 = Color32::from_rgb(0x0C, 0x11, 0x1B);
pub const BG_SURFACE: Color32 = Color32::from_rgb(0x10, 0x15, 0x20);
pub const BG_SURFACE_ALT: Color32 = Color32::from_rgb(0x14, 0x1B, 0x29);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(0x16, 0x1E, 0x2E);
pub const BG_INPUT: Color32 = Color32::from_rgb(0x0B, 0x0F, 0x18);
pub const BG_PANE: Color32 = Color32::from_rgb(0x05, 0x07, 0x0B);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x1C, 0x26, 0x38);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(0x2C, 0x3B, 0x55);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xF1, 0xF5, 0xF9);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0x94, 0xA3, 0xB8);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x64, 0x74, 0x8B);
pub const ACCENT: Color32 = Color32::from_rgb(0x38, 0xBD, 0xF8);
pub const ACCENT_STRONG: Color32 = Color32::from_rgb(0x02, 0x84, 0xC7);
pub const ACCENT_SOFT: Color32 = Color32::from_rgba_premultiplied(6, 21, 27, 28);
pub const STATUS_ONLINE: Color32 = Color32::from_rgb(0x22, 0xC5, 0x5E);
pub const STATUS_CONNECTING: Color32 = Color32::from_rgb(0xF5, 0x9E, 0x0B);
pub const STATUS_OFFLINE: Color32 = Color32::from_rgb(0xEF, 0x44, 0x44);
pub const DANGER_BG: Color32 = Color32::from_rgb(0x3B, 0x15, 0x19);
pub const DANGER_BORDER: Color32 = Color32::from_rgb(0x7F, 0x1D, 0x1D);
pub const DANGER_TEXT: Color32 = Color32::from_rgb(0xFC, 0xA5, 0xA5);
pub const SUCCESS_SOFT: Color32 = Color32::from_rgba_premultiplied(3, 20, 10, 26);
pub const WARN_SOFT: Color32 = Color32::from_rgba_premultiplied(27, 17, 1, 28);

pub fn font_semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn semibold_text(text: impl Into<String>, size: f32, color: Color32) -> egui::RichText {
    egui::RichText::new(text)
        .font(FontId::new(size, font_semibold()))
        .color(color)
}

fn shared_windows_fonts() -> &'static FontDefinitions {
    static FONTS: OnceLock<FontDefinitions> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut fonts = FontDefinitions::default();
        let default_prop = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();

        let mut has_segoe = false;
        if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
            fonts
                .font_data
                .insert("segoe_ui".to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, "segoe_ui".to_owned());
            has_segoe = true;
        }

        let mut semibold_chain = Vec::new();
        if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\seguisb.ttf") {
            fonts.font_data.insert(
                "segoe_semibold".to_owned(),
                Arc::new(FontData::from_owned(bytes)),
            );
            semibold_chain.push("segoe_semibold".to_owned());
        }
        if has_segoe {
            semibold_chain.push("segoe_ui".to_owned());
        }
        semibold_chain.extend(default_prop);
        fonts.families.insert(font_semibold(), semibold_chain);

        if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
            fonts
                .font_data
                .insert("consolas".to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .insert(0, "consolas".to_owned());
        }

        fonts
    })
}

pub fn apply_monitor_theme(ctx: &egui::Context) {
    ctx.set_fonts(shared_windows_fonts().clone());

    let mut style = (*ctx.style()).clone();
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::new(16.0, font_semibold()));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(12.5, FontFamily::Proportional));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::new(12.0, FontFamily::Proportional));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::new(10.5, FontFamily::Proportional));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::new(12.0, FontFamily::Monospace));

    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.floating = true;

    let mut visuals = Visuals::dark();
    visuals.window_fill = BG_SURFACE;
    visuals.panel_fill = BG_CANVAS;
    visuals.faint_bg_color = BG_SURFACE_ALT;
    visuals.extreme_bg_color = BG_INPUT;
    visuals.window_rounding = Rounding::same(8.0);
    visuals.menu_rounding = Rounding::same(6.0);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    visuals.selection.bg_fill = ACCENT_STRONG;
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);

    visuals.widgets.noninteractive.bg_fill = BG_SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.rounding = Rounding::same(6.0);

    visuals.widgets.inactive.bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.weak_bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.rounding = Rounding::same(6.0);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x22, 0x2F, 0x45);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x22, 0x2F, 0x45);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.hovered.rounding = Rounding::same(6.0);

    visuals.widgets.active.bg_fill = ACCENT_STRONG;
    visuals.widgets.active.weak_bg_fill = ACCENT_STRONG;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.rounding = Rounding::same(6.0);

    visuals.widgets.open.bg_fill = BG_ELEVATED;
    visuals.widgets.open.weak_bg_fill = BG_ELEVATED;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.open.rounding = Rounding::same(6.0);

    style.visuals = visuals;
    ctx.set_style(style);
}

pub fn apply_config_theme(ctx: &egui::Context) {
    ctx.set_fonts(shared_windows_fonts().clone());

    let mut style = (*ctx.style()).clone();
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::new(18.0, font_semibold()));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(13.0, FontFamily::Proportional));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::new(13.0, FontFamily::Proportional));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::new(11.5, FontFamily::Proportional));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace));

    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.interact_size = Vec2::new(40.0, 28.0);
    style.spacing.window_margin = egui::Margin::same(16.0);
    style.spacing.menu_margin = egui::Margin::same(6.0);
    style.spacing.combo_width = 210.0;
    style.spacing.scroll.bar_width = 7.0;
    style.spacing.scroll.floating = true;

    let mut visuals = Visuals::dark();
    visuals.window_fill = BG_SURFACE;
    visuals.panel_fill = BG_CANVAS;
    visuals.faint_bg_color = BG_SURFACE_ALT;
    visuals.extreme_bg_color = BG_INPUT;
    visuals.window_rounding = Rounding::same(10.0);
    visuals.menu_rounding = Rounding::same(8.0);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    visuals.selection.bg_fill = ACCENT_STRONG.gamma_multiply(0.55);
    visuals.selection.stroke = Stroke::new(1.2_f32, ACCENT);

    visuals.widgets.noninteractive.bg_fill = BG_SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.rounding = Rounding::same(6.0);

    visuals.widgets.inactive.bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.weak_bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.rounding = Rounding::same(6.0);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x22, 0x2F, 0x45);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x22, 0x2F, 0x45);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.hovered.rounding = Rounding::same(6.0);

    visuals.widgets.active.bg_fill = ACCENT_STRONG;
    visuals.widgets.active.weak_bg_fill = ACCENT_STRONG;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.rounding = Rounding::same(6.0);

    visuals.widgets.open.bg_fill = BG_ELEVATED;
    visuals.widgets.open.weak_bg_fill = BG_ELEVATED;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.open.rounding = Rounding::same(6.0);

    style.visuals = visuals;
    ctx.set_style(style);
}

pub fn status_color(state_name: &str) -> Color32 {
    match state_name {
        "online" => STATUS_ONLINE,
        "connecting" => STATUS_CONNECTING,
        _ => STATUS_OFFLINE,
    }
}
