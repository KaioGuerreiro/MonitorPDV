use std::collections::{BTreeSet, HashMap};

use egui::{
    Align, Align2, Color32, FontId, Frame, Layout, Margin, Pos2, Rect, RichText, Rounding,
    ScrollArea, Sense, Stroke, Ui, Vec2,
};
use monitor_core::{
    get_pdv_store_info, make_id, normalize_dvr, normalize_pdv, normalize_store, store_group_key,
    AppConfig, CameraFit, CameraMode, CameraResolution, CardSplit, DvrConfig, DvrPreset,
    GridLayout, HikChannelInfo, PdvConfig, RotationMode, StoreConfig, TvAssignment, TvConfig,
    VncResolution,
};

use crate::platform::MonitorInfo;
use crate::theme::{
    semibold_text, ACCENT, ACCENT_SOFT, ACCENT_STRONG, BG_CANVAS, BG_ELEVATED, BG_INPUT,
    BG_SIDEBAR, BG_SURFACE, BG_SURFACE_ALT, BORDER_STRONG, BORDER_SUBTLE, DANGER_BG, DANGER_BORDER,
    DANGER_TEXT, STATUS_CONNECTING, STATUS_OFFLINE, STATUS_ONLINE, SUCCESS_SOFT, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SECONDARY, WARN_SOFT,
};
use crate::ui::update_view::UpdateUiState;
use crate::updater::CURRENT_VERSION;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigTab {
    Pdvs,
    Dvrs,
    Tvs,
    Backup,
}

#[derive(Debug, Clone)]
pub enum ProbeStatus {
    Unknown,
    Checking,
    Online(String),
    Partial(String),
    Offline(String),
}

impl ProbeStatus {
    fn color(&self) -> Color32 {
        match self {
            ProbeStatus::Online(_) => STATUS_ONLINE,
            ProbeStatus::Partial(_) | ProbeStatus::Checking => STATUS_CONNECTING,
            ProbeStatus::Offline(_) => STATUS_OFFLINE,
            ProbeStatus::Unknown => TEXT_MUTED,
        }
    }

    fn tooltip(&self, disabled: bool) -> String {
        if disabled {
            return match self {
                ProbeStatus::Unknown => {
                    "Desativado (não verificado automaticamente)\nClique para testar".to_string()
                }
                ProbeStatus::Checking => "Verificando conexão...".to_string(),
                ProbeStatus::Online(d) => {
                    format!("Online (desativado na rotação)\n{d}\nClique para verificar novamente")
                }
                ProbeStatus::Partial(d) => {
                    format!("Parcial (desativado na rotação)\n{d}\nClique para verificar novamente")
                }
                ProbeStatus::Offline(d) => {
                    format!("Offline (desativado na rotação)\n{d}\nClique para verificar novamente")
                }
            };
        }
        match self {
            ProbeStatus::Unknown => "Aguardando verificação\nClique para verificar".to_string(),
            ProbeStatus::Checking => "Verificando conexão...".to_string(),
            ProbeStatus::Online(d) => format!("Online\n{d}\nClique para verificar novamente"),
            ProbeStatus::Partial(d) => format!("Parcial\n{d}\nClique para verificar novamente"),
            ProbeStatus::Offline(d) => format!("Offline\n{d}\nClique para verificar novamente"),
        }
    }
}

#[derive(Debug, Clone)]
pub enum ConfigAction {
    SaveAndApply,
    RelaunchTvs,
    RefreshDisplays,
    IdentifyDisplays,
    ExportJson,
    ImportJson,
    ExportCsv,
    ImportCsv,
    ImportIvmsCsv,
    CheckUpdates,
    OpenUpdateModal,
    TestPdv { pdv: PdvConfig, silent: bool },
    TestPdvModalVnc { host: String, port: u16 },
    TestPdvModalCam { pdv: PdvConfig },
    TestDvr { dvr: DvrConfig, silent: bool },
    LoadDvrChannels { dvr: DvrConfig, #[allow(dead_code)] force: bool },
}

#[derive(Debug, Clone)]
pub struct StoreModalState {
    pub editing_key: Option<String>,
    pub name: String,
    pub default_dvr_id: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PdvModalState {
    pub editing_id: Option<String>,
    pub draft: PdvConfig,
    pub test_output: Option<(bool, String)>,
    pub last_loaded_dvr_id: String,
    pub channel_status: String,
    pub name_auto: bool,
    pub inline_new_store: bool,
    pub inline_store_name: String,
}

#[derive(Debug, Clone)]
pub struct DvrModalState {
    pub editing_id: Option<String>,
    pub draft: DvrConfig,
}

#[derive(Debug, Clone)]
pub struct BatchModalState {
    pub store: String,
    pub prefix: String,
    pub start_num: u32,
    pub count: u32,
    pub dist: String, // "block-6" | "round-robin" | "auto"
    pub vnc_ip: String,
    pub vnc_port: u16,
    pub vnc_pass: String,
    pub inc_ip: bool,
    pub dvr_id: String,
    pub start_ch: u32,
    pub replace: bool,
}

impl Default for BatchModalState {
    fn default() -> Self {
        Self {
            store: String::new(),
            prefix: "PDV".to_string(),
            start_num: 1,
            count: 18,
            dist: "block-6".to_string(),
            vnc_ip: "192.168.1.101".to_string(),
            vnc_port: 5900,
            vnc_pass: String::new(),
            inc_ip: true,
            dvr_id: String::new(),
            start_ch: 1,
            replace: false,
        }
    }
}

pub struct ConfigUiState {
    pub active_tab: ConfigTab,
    pub draft: AppConfig,
    pub displays: Vec<MonitorInfo>,
    pub expanded_stores: BTreeSet<String>,
    pub toast: Option<(String, bool)>,
    pub dvr_channels_cache: HashMap<String, (Vec<HikChannelInfo>, String)>,
    pub pdv_status: HashMap<String, ProbeStatus>,
    pub dvr_status: HashMap<String, ProbeStatus>,
    pub live_pdv_status: HashMap<String, ProbeStatus>,
    pub live_dvr_status: HashMap<String, ProbeStatus>,
    pub store_modal: Option<StoreModalState>,
    pub pdv_modal: Option<PdvModalState>,
    pub dvr_modal: Option<DvrModalState>,
    pub batch_modal: Option<BatchModalState>,
    pub confirm_clear_pdvs: bool,
    pub confirm_delete_store: Option<(String, String)>,
    pub confirm_delete_pdv: Option<(String, String)>,
    pub confirm_delete_dvr: Option<(usize, String)>,
    pub dragging_pdv: Option<(String, usize)>,
    pub dragging_store: Option<String>,
    pub dragging_store_moved: bool,
}

impl ConfigUiState {
    pub fn new(config: AppConfig, displays: Vec<MonitorInfo>) -> Self {
        Self {
            active_tab: ConfigTab::Pdvs,
            draft: config,
            displays,
            expanded_stores: BTreeSet::new(),
            toast: None,
            dvr_channels_cache: HashMap::new(),
            pdv_status: HashMap::new(),
            dvr_status: HashMap::new(),
            live_pdv_status: HashMap::new(),
            live_dvr_status: HashMap::new(),
            store_modal: None,
            pdv_modal: None,
            dvr_modal: None,
            batch_modal: None,
            confirm_clear_pdvs: false,
            confirm_delete_store: None,
            confirm_delete_pdv: None,
            confirm_delete_dvr: None,
            dragging_pdv: None,
            dragging_store: None,
            dragging_store_moved: false,
        }
    }

    pub fn set_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.toast = Some((msg.into(), is_error));
    }

    pub fn sync_tvs(&mut self) {
        let count = self.draft.general.tv_count.clamp(1, 6);
        let mut next = Vec::with_capacity(count);
        for i in 0..count {
            if let Some(existing) = self.draft.tvs.iter().find(|t| t.tv_index == i) {
                next.push(existing.clone());
            } else {
                next.push(TvConfig::new_default(i));
            }
        }
        self.draft.tvs = next;
    }

    fn reindex_pdvs(&mut self) {
        for (idx, p) in self.draft.pdvs.iter_mut().enumerate() {
            p.order = idx as i64;
        }
    }
}

pub fn render_config_screen(
    ctx: &egui::Context,
    ui_state: &mut ConfigUiState,
    update_state: &UpdateUiState,
) -> Vec<ConfigAction> {
    let mut actions = Vec::new();
    let has_update = matches!(update_state, UpdateUiState::Available(_));

    // Left sidebar navigation
    egui::SidePanel::left("cfg_sidebar")
        .resizable(false)
        .exact_width(228.0)
        .frame(
            Frame::none()
                .fill(BG_SIDEBAR)
                .inner_margin(Margin::symmetric(14.0, 18.0))
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
        )
        .show(ctx, |ui| {
            // Brand header
            ui.horizontal(|ui| {
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::new(34.0, 34.0), Sense::hover());
                ui.painter()
                    .rect_filled(icon_rect, Rounding::same(9.0), ACCENT_STRONG);
                ui.painter().rect_stroke(
                    icon_rect,
                    Rounding::same(9.0),
                    Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.6)),
                );
                let inner = icon_rect.shrink(9.0);
                let gap = 2.0;
                let half = Vec2::new((inner.width() - gap) * 0.5, (inner.height() - gap) * 0.5);
                for (cx, cy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                    let cell = Rect::from_min_size(
                        Pos2::new(
                            inner.min.x + cx * (half.x + gap),
                            inner.min.y + cy * (half.y + gap),
                        ),
                        half,
                    );
                    ui.painter()
                        .rect_filled(cell, Rounding::same(1.5), Color32::WHITE);
                }

                ui.add_space(2.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.horizontal(|ui| {
                        ui.label(semibold_text("MonitorPDV", 15.5, TEXT_PRIMARY));
                        pill_badge(
                            ui,
                            &format!("v{CURRENT_VERSION}"),
                            ACCENT_SOFT,
                            ACCENT,
                            Some(ACCENT.gamma_multiply(0.35)),
                        );
                    });
                    ui.label(
                        RichText::new("Central de Configuração")
                            .size(11.0)
                            .color(TEXT_MUTED),
                    );
                });
            });

            ui.add_space(16.0);
            draw_divider(ui);
            ui.add_space(14.0);

            ui.label(semibold_text("GERENCIAMENTO", 10.0, TEXT_MUTED));
            ui.add_space(6.0);

            let pdv_count = ui_state.draft.pdvs.len();
            let active_pdvs = ui_state.draft.pdvs.iter().filter(|p| p.enabled).count();
            let dvr_count = ui_state.draft.dvrs.len();
            let tv_count = ui_state.draft.general.tv_count;
            let disp_count = ui_state.displays.len();

            if nav_item(
                ui,
                "PDVs / Caixas",
                Some(&pdv_count.to_string()),
                false,
                ui_state.active_tab == ConfigTab::Pdvs,
            ) {
                ui_state.active_tab = ConfigTab::Pdvs;
            }
            ui.add_space(4.0);
            if nav_item(
                ui,
                "DVRs / NVRs",
                Some(&dvr_count.to_string()),
                false,
                ui_state.active_tab == ConfigTab::Dvrs,
            ) {
                ui_state.active_tab = ConfigTab::Dvrs;
            }
            ui.add_space(4.0);
            if nav_item(
                ui,
                "TVs e Rotação",
                Some(&tv_count.to_string()),
                false,
                ui_state.active_tab == ConfigTab::Tvs,
            ) {
                ui_state.active_tab = ConfigTab::Tvs;
            }

            ui.add_space(14.0);
            ui.label(semibold_text("SISTEMA", 10.0, TEXT_MUTED));
            ui.add_space(6.0);

            if nav_item(
                ui,
                "Importar e Backup",
                None,
                has_update,
                ui_state.active_tab == ConfigTab::Backup,
            ) {
                ui_state.active_tab = ConfigTab::Backup;
            }

            // Bottom pinned status summary card
            ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                ui.add_space(2.0);
                ui.label(
                    RichText::new("Atalho: F2 ou Ctrl+Shift+F2")
                        .size(10.5)
                        .color(TEXT_MUTED),
                );
                ui.add_space(8.0);
                Frame::none()
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(Margin::symmetric(12.0, 10.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                            ui.spacing_mut().item_spacing.y = 6.0;
                            ui.label(semibold_text("RESUMO DO AMBIENTE", 10.0, TEXT_MUTED));
                            summary_row(
                                ui,
                                if active_pdvs > 0 {
                                    STATUS_ONLINE
                                } else {
                                    TEXT_MUTED
                                },
                                "PDVs ativos",
                                &format!("{active_pdvs} / {pdv_count}"),
                            );
                            summary_row(ui, ACCENT, "DVRs cadastrados", &dvr_count.to_string());
                            summary_row(
                                ui,
                                if disp_count > 0 {
                                    STATUS_ONLINE
                                } else {
                                    STATUS_CONNECTING
                                },
                                "Monitores",
                                &disp_count.to_string(),
                            );
                        });
                    });
            });
        });

    // Bottom action footer
    let mut clear_toast = false;
    egui::TopBottomPanel::bottom("cfg_footer")
        .exact_height(58.0)
        .frame(
            Frame::none()
                .fill(BG_SURFACE)
                .inner_margin(Margin::symmetric(20.0, 9.0))
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
        )
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if primary_btn(ui, "Salvar e Aplicar nas TVs", 196.0, 34.0).clicked() {
                        actions.push(ConfigAction::SaveAndApply);
                    }
                    if secondary_btn(ui, "Reabrir Telas das TVs", 168.0, 34.0).clicked() {
                        actions.push(ConfigAction::RelaunchTvs);
                    }
                    ui.add_space(10.0);

                    let rem_w = ui.available_width().max(80.0);
                    fixed_cell(ui, rem_w, 38.0, Layout::left_to_right(Align::Center), |ui| {
                        if let Some((msg, is_err)) = &ui_state.toast {
                            let (fg, bg, border) = if *is_err {
                                (STATUS_OFFLINE, DANGER_BG, DANGER_BORDER)
                            } else {
                                (STATUS_ONLINE, SUCCESS_SOFT, STATUS_ONLINE.gamma_multiply(0.45))
                            };
                            let frame_max = (rem_w - 22.0).max(60.0);
                            let text_max = (rem_w - 72.0).max(40.0);
                            Frame::none()
                                .fill(bg)
                                .stroke(Stroke::new(1.0_f32, border))
                                .rounding(Rounding::same(8.0))
                                .inner_margin(Margin::symmetric(10.0, 4.0))
                                .show(ui, |ui| {
                                    ui.set_max_width(frame_max);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        draw_status_dot(ui, fg, 3.5);
                                        ui.scope(|ui| {
                                            ui.set_max_width(text_max);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(msg)
                                                        .size(11.5)
                                                        .color(TEXT_PRIMARY),
                                                )
                                                .wrap(),
                                            )
                                            .on_hover_text(msg);
                                        });
                                        let close_resp = ui.add(
                                            egui::Button::new(
                                                RichText::new("×")
                                                    .size(14.0)
                                                    .color(TEXT_SECONDARY),
                                            )
                                            .frame(false)
                                            .min_size(Vec2::new(18.0, 18.0)),
                                        );
                                        if close_resp.on_hover_text("Fechar aviso").clicked() {
                                            clear_toast = true;
                                        }
                                    });
                                });
                        } else {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(
                                        "Clique em Salvar e Aplicar para atualizar as TVs",
                                    )
                                    .size(12.0)
                                    .color(TEXT_MUTED),
                                )
                                .truncate(),
                            );
                        }
                    });
                });
            });
        });
    if clear_toast {
        ui_state.toast = None;
    }

    // Main content area
    egui::CentralPanel::default()
        .frame(
            Frame::none()
                .fill(BG_CANVAS)
                .inner_margin(Margin::symmetric(24.0, 20.0)),
        )
        .show(ctx, |ui| {
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    Frame::none()
                        .inner_margin(Margin {
                            right: 12.0,
                            ..Margin::ZERO
                        })
                        .show(ui, |ui| match ui_state.active_tab {
                            ConfigTab::Pdvs => render_pdvs_tab(ui, ui_state, &mut actions),
                            ConfigTab::Dvrs => render_dvrs_tab(ui, ui_state, &mut actions),
                            ConfigTab::Tvs => render_tvs_tab(ui, ui_state, &mut actions),
                            ConfigTab::Backup => render_backup_tab(ui, update_state, &mut actions),
                        });
                });
        });

    // Modals
    render_store_modal(ctx, ui_state);
    render_pdv_modal(ctx, ui_state, &mut actions);
    render_dvr_modal(ctx, ui_state);
    render_batch_modal(ctx, ui_state);
    render_confirm_modals(ctx, ui_state);

    actions
}

// ---------------------------------------------------------------------------
// Reusable UI Primitives
// ---------------------------------------------------------------------------

fn nav_item(ui: &mut Ui, label: &str, count: Option<&str>, dot: bool, selected: bool) -> bool {
    let desired = Vec2::new(ui.available_width(), 38.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let hovered = resp.hovered();

    if selected {
        ui.painter()
            .rect_filled(rect, Rounding::same(8.0), ACCENT_SOFT);
        let strip = Rect::from_min_size(
            Pos2::new(rect.min.x, rect.min.y + 8.0),
            Vec2::new(3.0, rect.height() - 16.0),
        );
        ui.painter()
            .rect_filled(strip, Rounding::same(2.0), ACCENT);
    } else if hovered {
        ui.painter()
            .rect_filled(rect, Rounding::same(8.0), BG_SURFACE_ALT);
    }

    let text_col = if selected {
        Color32::WHITE
    } else if hovered {
        TEXT_PRIMARY
    } else {
        TEXT_SECONDARY
    };
    let font = if selected {
        FontId::new(13.0, crate::theme::font_semibold())
    } else {
        FontId::proportional(13.0)
    };
    ui.painter().text(
        Pos2::new(rect.min.x + 14.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        text_col,
    );

    if dot {
        ui.painter().circle_filled(
            Pos2::new(rect.max.x - 14.0, rect.center().y),
            4.0,
            ACCENT,
        );
    } else if let Some(c) = count {
        let pill_bg = if selected {
            ACCENT_STRONG.gamma_multiply(0.55)
        } else {
            BG_ELEVATED
        };
        let pill_fg = if selected { Color32::WHITE } else { TEXT_SECONDARY };
        let text_w = (c.len() as f32 * 6.8).max(12.0) + 12.0;
        let pill_rect = Rect::from_center_size(
            Pos2::new(rect.max.x - 10.0 - text_w * 0.5, rect.center().y),
            Vec2::new(text_w, 19.0),
        );
        ui.painter()
            .rect_filled(pill_rect, Rounding::same(9.5), pill_bg);
        ui.painter().text(
            pill_rect.center(),
            Align2::CENTER_CENTER,
            c,
            FontId::proportional(10.5),
            pill_fg,
        );
    }

    resp.clicked()
}

fn summary_row(ui: &mut Ui, dot_color: Color32, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        draw_status_dot(ui, dot_color, 3.2);
        ui.label(RichText::new(label).size(11.5).color(TEXT_SECONDARY));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(semibold_text(value, 11.5, TEXT_PRIMARY));
        });
    });
}

fn draw_status_dot(ui: &mut Ui, color: Color32, radius: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(radius * 2.4), Sense::hover());
    ui.painter().circle_filled(r.center(), radius, color);
}

fn draw_chevron(painter: &egui::Painter, center: Pos2, is_open: bool, color: Color32) {
    let stroke = Stroke::new(1.8_f32, color);
    if is_open {
        let p0 = Pos2::new(center.x - 4.5, center.y - 2.5);
        let p1 = Pos2::new(center.x, center.y + 2.5);
        let p2 = Pos2::new(center.x + 4.5, center.y - 2.5);
        painter.line_segment([p0, p1], stroke);
        painter.line_segment([p1, p2], stroke);
    } else {
        let p0 = Pos2::new(center.x - 2.5, center.y - 4.5);
        let p1 = Pos2::new(center.x + 2.5, center.y);
        let p2 = Pos2::new(center.x - 2.5, center.y + 4.5);
        painter.line_segment([p0, p1], stroke);
        painter.line_segment([p1, p2], stroke);
    }
}

fn draw_divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::ZERO, BORDER_SUBTLE);
}

fn pill_badge(
    ui: &mut Ui,
    text: &str,
    bg: Color32,
    fg: Color32,
    border: Option<Color32>,
) {
    let stroke = border
        .map(|c| Stroke::new(1.0_f32, c))
        .unwrap_or(Stroke::NONE);
    Frame::none()
        .fill(bg)
        .stroke(stroke)
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::symmetric(8.0, 2.0))
        .show(ui, |ui| {
            ui.label(semibold_text(text, 10.5, fg));
        });
}

fn primary_btn(ui: &mut Ui, label: &str, min_w: f32, min_h: f32) -> egui::Response {
    ui.add(
        egui::Button::new(semibold_text(label, 12.5, Color32::WHITE))
            .fill(ACCENT_STRONG)
            .stroke(Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.5)))
            .rounding(Rounding::same(6.0))
            .min_size(Vec2::new(min_w, min_h)),
    )
}

fn secondary_btn(ui: &mut Ui, label: &str, min_w: f32, min_h: f32) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(12.5).color(TEXT_PRIMARY))
            .fill(BG_ELEVATED)
            .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
            .rounding(Rounding::same(6.0))
            .min_size(Vec2::new(min_w, min_h)),
    )
}

fn danger_btn(ui: &mut Ui, label: &str, min_w: f32, min_h: f32) -> egui::Response {
    ui.add(
        egui::Button::new(semibold_text(label, 12.5, DANGER_TEXT))
            .fill(DANGER_BG)
            .stroke(Stroke::new(1.0_f32, DANGER_BORDER))
            .rounding(Rounding::same(6.0))
            .min_size(Vec2::new(min_w, min_h)),
    )
}

fn small_btn(ui: &mut Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(11.5).color(TEXT_PRIMARY))
            .fill(BG_ELEVATED)
            .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
            .rounding(Rounding::same(5.0))
            .min_size(Vec2::new(56.0, 24.0)),
    )
}

fn small_danger_btn(ui: &mut Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(11.5).color(DANGER_TEXT))
            .fill(DANGER_BG)
            .stroke(Stroke::new(1.0_f32, DANGER_BORDER))
            .rounding(Rounding::same(5.0))
            .min_size(Vec2::new(56.0, 24.0)),
    )
}

fn draw_drag_grip(painter: &egui::Painter, center: Pos2, color: Color32) {
    for dy in [-4.4_f32, 0.0_f32, 4.4_f32] {
        for dx in [-2.4_f32, 2.4_f32] {
            painter.circle_filled(Pos2::new(center.x + dx, center.y + dy), 1.35, color);
        }
    }
}

fn drag_handle_cell(
    ui: &mut Ui,
    width: f32,
    height: f32,
    active: bool,
    tip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click_and_drag());
    let hovered = resp.hovered();
    if active {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }

    if active || hovered {
        let box_rect = Rect::from_center_size(rect.center(), Vec2::new(22.0, 22.0));
        ui.painter()
            .rect_filled(box_rect, Rounding::same(5.0), BG_ELEVATED);
        ui.painter().rect_stroke(
            box_rect,
            Rounding::same(5.0),
            Stroke::new(1.0_f32, if active { ACCENT } else { BORDER_STRONG }),
        );
    }

    let dot_col = if active {
        ACCENT
    } else if hovered {
        TEXT_PRIMARY
    } else {
        TEXT_MUTED
    };
    draw_drag_grip(ui.painter(), rect.center(), dot_col);

    resp.on_hover_text(tip)
}

fn section_card(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    header_right: impl FnOnce(&mut Ui),
    body: impl FnOnce(&mut Ui),
) {
    Frame::none()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::same(16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(semibold_text(title, 14.5, TEXT_PRIMARY));
                    if let Some(sub) = subtitle {
                        ui.label(RichText::new(sub).size(12.0).color(TEXT_SECONDARY));
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), header_right);
            });
            ui.add_space(10.0);
            draw_divider(ui);
            ui.add_space(12.0);
            body(ui);
        });
}

fn page_header(
    ui: &mut Ui,
    title: &str,
    subtitle: &str,
    right_actions: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(semibold_text(title, 19.5, TEXT_PRIMARY));
            ui.label(RichText::new(subtitle).size(12.5).color(TEXT_SECONDARY));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            right_actions(ui);
        });
    });
    ui.add_space(16.0);
}

fn modal_frame() -> Frame {
    Frame::none()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::same(16.0))
}

fn render_modal_backdrop(ctx: &egui::Context, id: &str) {
    egui::Area::new(egui::Id::new(id))
        .fixed_pos(Pos2::ZERO)
        .order(egui::Order::Middle)
        .interactable(false)
        .show(ctx, |ui| {
            let rect = ctx.screen_rect();
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(4, 6, 12, 165));
        });
}

fn status_light_cell(
    ui: &mut Ui,
    width: f32,
    height: f32,
    status: &ProbeStatus,
    disabled: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let center = rect.center();
    let color = status.color();
    let painter = ui.painter();

    if hovered {
        painter.circle_filled(center, 10.5, BG_ELEVATED);
        painter.circle_stroke(center, 10.5, Stroke::new(1.0_f32, BORDER_STRONG));
    }
    painter.circle_filled(center, 7.5, color.gamma_multiply(0.25));
    painter.circle_filled(center, 4.2, color);
    painter.circle_filled(
        Pos2::new(center.x - 1.2, center.y - 1.2),
        1.2,
        Color32::WHITE.gamma_multiply(0.45),
    );

    resp.on_hover_text(status.tooltip(disabled))
}

fn fixed_cell(
    ui: &mut Ui,
    width: f32,
    height: f32,
    layout: Layout,
    body: impl FnOnce(&mut Ui),
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    child.set_clip_rect(rect.expand(2.5).intersect(child.clip_rect()));
    body(&mut child);
}

fn col_header(ui: &mut Ui, width: f32, text: &str) {
    fixed_cell(ui, width, 16.0, Layout::left_to_right(Align::Center), |ui| {
        ui.label(semibold_text(text, 10.0, TEXT_MUTED));
    });
}

fn col_header_centered(ui: &mut Ui, width: f32, text: &str) {
    fixed_cell(
        ui,
        width,
        16.0,
        Layout::centered_and_justified(egui::Direction::LeftToRight),
        |ui| {
            ui.label(semibold_text(text, 10.0, TEXT_MUTED));
        },
    );
}

fn cell_box(ui: &mut Ui, width: f32, height: f32, body: impl FnOnce(&mut Ui)) {
    fixed_cell(ui, width, height, Layout::left_to_right(Align::Center), body);
}

// ---------------------------------------------------------------------------
// Tab 1: PDVs / Caixas
// ---------------------------------------------------------------------------

fn collect_known_stores(draft: &AppConfig) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();

    for s in &draft.stores {
        let name = s.name.trim();
        if !name.is_empty() && seen.insert(store_group_key(name)) {
            out.push((name.to_string(), s.default_dvr_id.clone()));
        }
    }
    for p in &draft.pdvs {
        let (key, label, dvr_id) = get_pdv_store_info(p, &draft.dvrs);
        if key != "other" && seen.insert(key) {
            out.push((label, dvr_id));
        }
    }
    for d in &draft.dvrs {
        let name = d.name.trim();
        if !name.is_empty() && seen.insert(store_group_key(name)) {
            out.push((name.to_string(), d.id.clone()));
        }
    }
    out
}

fn resolve_store_default_dvr(draft: &AppConfig, store_name: &str) -> String {
    let target = store_name.trim().to_uppercase();
    if target.is_empty() {
        return String::new();
    }
    if let Some(s) = draft
        .stores
        .iter()
        .find(|s| s.name.trim().to_uppercase() == target && !s.default_dvr_id.trim().is_empty())
    {
        return s.default_dvr_id.clone();
    }
    if let Some(d) = draft
        .dvrs
        .iter()
        .find(|d| d.name.trim().to_uppercase() == target)
    {
        return d.id.clone();
    }
    String::new()
}

fn next_pdv_number_for_store(draft: &AppConfig, store_name: &str) -> usize {
    if store_name.trim().is_empty() {
        return draft.pdvs.len() + 1;
    }
    let key = store_group_key(store_name);
    draft
        .pdvs
        .iter()
        .filter(|p| get_pdv_store_info(p, &draft.dvrs).0 == key)
        .count()
        + 1
}

fn render_pdvs_tab(
    ui: &mut Ui,
    ui_state: &mut ConfigUiState,
    actions: &mut Vec<ConfigAction>,
) {
    struct StoreGroup {
        key: String,
        label: String,
        dvr_id: String,
        pdv_indices: Vec<usize>,
    }
    let mut groups: Vec<StoreGroup> = Vec::new();
    let mut by_key: HashMap<String, usize> = HashMap::new();
    for s in &ui_state.draft.stores {
        let name = s.name.trim();
        if name.is_empty() {
            continue;
        }
        let key = store_group_key(name);
        if !by_key.contains_key(&key) {
            by_key.insert(key.clone(), groups.len());
            groups.push(StoreGroup {
                key,
                label: name.to_string(),
                dvr_id: resolve_store_default_dvr(&ui_state.draft, name),
                pdv_indices: Vec::new(),
            });
        }
    }
    for (idx, pdv) in ui_state.draft.pdvs.iter().enumerate() {
        let (key, label, dvr_id) = get_pdv_store_info(pdv, &ui_state.draft.dvrs);
        if let Some(&g_idx) = by_key.get(&key) {
            groups[g_idx].pdv_indices.push(idx);
            if groups[g_idx].dvr_id.is_empty() && !dvr_id.is_empty() {
                groups[g_idx].dvr_id = dvr_id;
            }
        } else {
            by_key.insert(key.clone(), groups.len());
            groups.push(StoreGroup {
                key,
                label,
                dvr_id,
                pdv_indices: vec![idx],
            });
        }
    }

    let has_pdvs = !ui_state.draft.pdvs.is_empty();
    let all_open = !groups.is_empty()
        && groups
            .iter()
            .all(|g| ui_state.expanded_stores.contains(&g.key));

    let mut open_new_store = false;
    let mut open_new = false;
    let mut open_batch = false;
    let mut toggle_all = false;
    let mut clear_all = false;

    page_header(
        ui,
        "PDVs / Caixas",
        "Gerencie lojas e caixas (VNC + câmera) e sua ordem nas TVs",
        |ui| {
            ui.add_enabled_ui(has_pdvs, |ui| {
                if danger_btn(ui, "Limpar Todos", 104.0, 30.0).clicked() {
                    clear_all = true;
                }
            });
            if !groups.is_empty() {
                let lbl = if all_open {
                    "Recolher todas"
                } else {
                    "Expandir todas"
                };
                if secondary_btn(ui, lbl, 112.0, 30.0).clicked() {
                    toggle_all = true;
                }
            }
            if secondary_btn(ui, "Gerar em Lote", 112.0, 30.0).clicked() {
                open_batch = true;
            }
            if secondary_btn(ui, "+ Nova Loja", 104.0, 30.0).clicked() {
                open_new_store = true;
            }
            if primary_btn(ui, "+ Novo PDV", 108.0, 30.0).clicked() {
                open_new = true;
            }
        },
    );

    if open_new_store {
        ui_state.store_modal = Some(StoreModalState {
            editing_key: None,
            name: String::new(),
            default_dvr_id: String::new(),
            error: None,
        });
    }
    if open_new {
        open_pdv_modal(ui_state, None, None, actions);
    }
    if open_batch {
        let mut bm = BatchModalState::default();
        if let Some((store_name, dvr_id)) = collect_known_stores(&ui_state.draft).into_iter().next()
        {
            bm.store = store_name.clone();
            bm.prefix = format!("{store_name} PDV");
            bm.dvr_id = dvr_id;
        } else {
            bm.dvr_id = ui_state
                .draft
                .dvrs
                .first()
                .map(|d| d.id.clone())
                .unwrap_or_default();
        }
        ui_state.batch_modal = Some(bm);
    }
    if toggle_all {
        if all_open {
            ui_state.expanded_stores.clear();
        } else {
            for g in &groups {
                ui_state.expanded_stores.insert(g.key.clone());
            }
        }
    }
    if clear_all && has_pdvs {
        ui_state.confirm_clear_pdvs = true;
    }

    if groups.is_empty() {
        Frame::none()
            .fill(BG_SURFACE)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .rounding(Rounding::same(10.0))
            .inner_margin(Margin::symmetric(28.0, 36.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(semibold_text(
                        "Nenhuma loja ou PDV cadastrado",
                        15.5,
                        TEXT_PRIMARY,
                    ));
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Cadastre uma loja ou adicione um terminal diretamente para começar a monitorar nas TVs.",
                        )
                        .size(12.5)
                        .color(TEXT_SECONDARY),
                    );
                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        let total_w = 120.0 + 8.0 + 120.0 + 8.0 + 132.0;
                        let pad = ((ui.available_width() - total_w) * 0.5).max(0.0);
                        ui.add_space(pad);
                        if primary_btn(ui, "+ Nova Loja", 120.0, 32.0).clicked() {
                            ui_state.store_modal = Some(StoreModalState {
                                editing_key: None,
                                name: String::new(),
                                default_dvr_id: String::new(),
                                error: None,
                            });
                        }
                        if secondary_btn(ui, "+ Novo PDV", 120.0, 32.0).clicked() {
                            open_pdv_modal(ui_state, None, None, actions);
                        }
                        if secondary_btn(ui, "Gerar em Lote", 132.0, 32.0).clicked() {
                            let mut bm = BatchModalState::default();
                            bm.dvr_id = ui_state
                                .draft
                                .dvrs
                                .first()
                                .map(|d| d.id.clone())
                                .unwrap_or_default();
                            ui_state.batch_modal = Some(bm);
                        }
                    });
                });
            });
        return;
    }

    let mut swap_pdvs: Option<(usize, usize)> = None;
    let mut next_drag_pdv: Option<(String, usize)> = None;
    let mut move_store: Option<(usize, isize)> = None;
    let mut store_rects: Vec<(usize, Rect)> = Vec::with_capacity(groups.len());

    if ui_state.dragging_pdv.is_some() || ui_state.dragging_store.is_some() {
        ui.ctx().request_repaint();
    }

    for (g_idx, group) in groups.iter().enumerate() {
        let is_open = ui_state.expanded_stores.contains(&group.key);
        let is_dragging_store = ui_state.dragging_store.as_deref() == Some(group.key.as_str());
        let total_in_store = group.pdv_indices.len();
        let active_count = group
            .pdv_indices
            .iter()
            .filter(|&&i| ui_state.draft.pdvs[i].enabled)
            .count();

        let store_frame = Frame::none()
            .fill(if is_dragging_store {
                BG_SURFACE_ALT
            } else {
                BG_SURFACE
            })
            .stroke(Stroke::new(
                if is_dragging_store { 1.2_f32 } else { 1.0_f32 },
                if is_dragging_store {
                    ACCENT.gamma_multiply(0.8)
                } else {
                    BORDER_SUBTLE
                },
            ))
            .rounding(Rounding::same(10.0))
            .inner_margin(Margin::symmetric(14.0, 10.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let store_grip = drag_handle_cell(
                        ui,
                        24.0,
                        28.0,
                        is_dragging_store,
                        "Arraste para reordenar loja",
                    );
                    if store_grip.drag_started() {
                        ui_state.dragging_store = Some(group.key.clone());
                        ui_state.dragging_store_moved = false;
                        ui_state.dragging_pdv = None;
                    }

                    let font_id = FontId::new(14.0, crate::theme::font_semibold());
                    let galley = ui.painter().layout_no_wrap(
                        group.label.clone(),
                        font_id,
                        TEXT_PRIMARY,
                    );
                    let toggle_w = 24.0 + galley.size().x + 10.0;
                    let (toggle_rect, toggle_resp) =
                        ui.allocate_exact_size(Vec2::new(toggle_w, 28.0), Sense::click());
                    if toggle_resp.hovered() {
                        ui.painter().rect_filled(
                            toggle_rect,
                            Rounding::same(6.0),
                            BG_SURFACE_ALT,
                        );
                    }
                    let chev_color = if toggle_resp.hovered() {
                        ACCENT
                    } else {
                        TEXT_SECONDARY
                    };
                    draw_chevron(
                        ui.painter(),
                        Pos2::new(toggle_rect.min.x + 12.0, toggle_rect.center().y),
                        is_open,
                        chev_color,
                    );
                    ui.painter().galley(
                        Pos2::new(
                            toggle_rect.min.x + 24.0,
                            toggle_rect.center().y - galley.size().y * 0.5,
                        ),
                        galley,
                        TEXT_PRIMARY,
                    );
                    if toggle_resp.clicked() {
                        if is_open {
                            ui_state.expanded_stores.remove(&group.key);
                        } else {
                            ui_state.expanded_stores.insert(group.key.clone());
                        }
                    }

                    pill_badge(
                        ui,
                        &format!("{total_in_store} PDV(s)"),
                        BG_ELEVATED,
                        TEXT_SECONDARY,
                        Some(BORDER_SUBTLE),
                    );
                    pill_badge(
                        ui,
                        &format!("{active_count} ativo(s)"),
                        if active_count > 0 {
                            SUCCESS_SOFT
                        } else {
                            BG_ELEVATED
                        },
                        if active_count > 0 {
                            STATUS_ONLINE
                        } else {
                            TEXT_MUTED
                        },
                        Some(if active_count > 0 {
                            STATUS_ONLINE.gamma_multiply(0.35)
                        } else {
                            BORDER_SUBTLE
                        }),
                    );

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        if group.key != "other" && total_in_store == 0 {
                            if small_danger_btn(ui, "Excluir").clicked() {
                                ui_state.confirm_delete_store =
                                    Some((group.key.clone(), group.label.clone()));
                            }
                        }
                        if group.key != "other" && small_btn(ui, "Editar").clicked() {
                            ui_state.store_modal = Some(StoreModalState {
                                editing_key: Some(group.key.clone()),
                                name: group.label.clone(),
                                default_dvr_id: resolve_store_default_dvr(
                                    &ui_state.draft,
                                    &group.label,
                                ),
                                error: None,
                            });
                        }
                        if secondary_btn(ui, "+ PDV", 64.0, 24.0).clicked() {
                            ui_state.expanded_stores.insert(group.key.clone());
                            let tv_preset = group
                                .pdv_indices
                                .first()
                                .map(|&i| ui_state.draft.pdvs[i].tv_index.clone())
                                .unwrap_or(TvAssignment::Index(0));
                            open_pdv_modal(
                                ui_state,
                                None,
                                Some((group.dvr_id.clone(), group.label.clone(), tv_preset)),
                                actions,
                            );
                        }
                    });
                });

                if is_open && group.pdv_indices.is_empty() {
                    ui.add_space(8.0);
                    draw_divider(ui);
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(
                                "Nenhum PDV cadastrado nesta loja. Clique em + PDV para adicionar.",
                            )
                            .size(12.0)
                            .color(TEXT_MUTED),
                        );
                    });
                } else if is_open {
                    const PDV_COL_ORDER: f32 = 46.0;
                    const PDV_COL_STATUS: f32 = 54.0;
                    const PDV_COL_NAME: f32 = 160.0;
                    const PDV_COL_TV: f32 = 64.0;
                    const PDV_COL_VNC: f32 = 140.0;
                    const PDV_COL_CAM: f32 = 188.0;
                    const PDV_COL_ACTIVE: f32 = 50.0;
                    const PDV_ROW_GAP: f32 = 10.0;

                    ui.add_space(8.0);
                    draw_divider(ui);
                    ui.add_space(6.0);

                    // Column headers
                    Frame::none()
                        .inner_margin(Margin::symmetric(8.0, 2.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = PDV_ROW_GAP;
                                col_header_centered(ui, PDV_COL_ORDER, "ORDEM");
                                col_header_centered(ui, PDV_COL_STATUS, "STATUS");
                                col_header(ui, PDV_COL_NAME, "PDV");
                                col_header(ui, PDV_COL_TV, "TV");
                                col_header(ui, PDV_COL_VNC, "ENDEREÇO VNC");
                                col_header(ui, PDV_COL_CAM, "CÂMERA");
                                col_header_centered(ui, PDV_COL_ACTIVE, "ATIVO");
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(semibold_text("AÇÕES", 10.0, TEXT_MUTED));
                                });
                            });
                        });
                    ui.add_space(2.0);

                    let mut row_rects: Vec<(usize, Rect)> =
                        Vec::with_capacity(group.pdv_indices.len());
                    for (pos, &pdv_idx) in group.pdv_indices.iter().enumerate() {
                        let pdv_clone = ui_state.draft.pdvs[pdv_idx].clone();
                        let tv_lbl = format_tv_label(&ui_state.draft, &pdv_clone.tv_index);
                        let cam_sum = format_cam_summary(&ui_state.draft, &pdv_clone);
                        let vnc_str = if pdv_clone.vnc_host.is_empty() {
                            "—".to_string()
                        } else {
                            format!("{}:{}", pdv_clone.vnc_host, pdv_clone.vnc_port)
                        };
                        let is_dragging_pdv = ui_state
                            .dragging_pdv
                            .as_ref()
                            .is_some_and(|(k, idx)| k == &group.key && *idx == pdv_idx);
                        let row_bg = if is_dragging_pdv {
                            BG_ELEVATED
                        } else if pos % 2 == 1 {
                            BG_SURFACE_ALT
                        } else {
                            Color32::TRANSPARENT
                        };
                        let row_stroke = if is_dragging_pdv {
                            Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.75))
                        } else {
                            Stroke::NONE
                        };

                        // Determine effective status (prefer explicit Checking, then live TV status, then probed)
                        let probed = ui_state.pdv_status.get(&pdv_clone.id).cloned();
                        let live = ui_state.live_pdv_status.get(&pdv_clone.id).cloned();
                        let is_checking = matches!(probed, Some(ProbeStatus::Checking));
                        let effective_status = if is_checking {
                            ProbeStatus::Checking
                        } else if let Some(ls) = live.clone() {
                            ls
                        } else if let Some(ps) = probed.clone() {
                            ps
                        } else {
                            ProbeStatus::Unknown
                        };

                        // Trigger silent auto-probe once for enabled PDVs with no live or probed status
                        if pdv_clone.enabled && live.is_none() && probed.is_none() {
                            ui_state
                                .pdv_status
                                .insert(pdv_clone.id.clone(), ProbeStatus::Checking);
                            actions.push(ConfigAction::TestPdv {
                                pdv: pdv_clone.clone(),
                                silent: true,
                            });
                        }

                        let row_frame = Frame::none()
                            .fill(row_bg)
                            .stroke(row_stroke)
                            .rounding(Rounding::same(6.0))
                            .inner_margin(Margin::symmetric(8.0, 5.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = PDV_ROW_GAP;

                                    let grip_resp = drag_handle_cell(
                                        ui,
                                        PDV_COL_ORDER,
                                        24.0,
                                        is_dragging_pdv,
                                        "Arraste para reordenar PDV",
                                    );
                                    if grip_resp.drag_started() {
                                        ui_state.dragging_pdv = Some((group.key.clone(), pdv_idx));
                                        ui_state.dragging_store = None;
                                    }

                                    let light_resp = status_light_cell(
                                        ui,
                                        PDV_COL_STATUS,
                                        24.0,
                                        &effective_status,
                                        !pdv_clone.enabled,
                                    );
                                    if light_resp.clicked() && !is_checking {
                                        ui_state
                                            .pdv_status
                                            .insert(pdv_clone.id.clone(), ProbeStatus::Checking);
                                        actions.push(ConfigAction::TestPdv {
                                            pdv: pdv_clone.clone(),
                                            silent: false,
                                        });
                                    }

                                    cell_box(ui, PDV_COL_NAME, 24.0, |ui| {
                                        ui.add(
                                            egui::Label::new(semibold_text(
                                                &pdv_clone.name,
                                                12.5,
                                                TEXT_PRIMARY,
                                            ))
                                            .truncate(),
                                        );
                                    });

                                    cell_box(ui, PDV_COL_TV, 24.0, |ui| {
                                        pill_badge(
                                            ui,
                                            &tv_lbl,
                                            ACCENT_SOFT,
                                            ACCENT,
                                            Some(ACCENT.gamma_multiply(0.3)),
                                        );
                                    });

                                    cell_box(ui, PDV_COL_VNC, 24.0, |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(vnc_str)
                                                    .monospace()
                                                    .size(12.0)
                                                    .color(TEXT_SECONDARY),
                                            )
                                            .truncate(),
                                        );
                                    });

                                    cell_box(ui, PDV_COL_CAM, 24.0, |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(cam_sum)
                                                    .size(12.0)
                                                    .color(TEXT_SECONDARY),
                                            )
                                            .truncate(),
                                        );
                                    });

                                    fixed_cell(
                                        ui,
                                        PDV_COL_ACTIVE,
                                        24.0,
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            ui.add_space(((PDV_COL_ACTIVE - 18.0) * 0.5).max(0.0));
                                            ui.checkbox(
                                                &mut ui_state.draft.pdvs[pdv_idx].enabled,
                                                "",
                                            );
                                        },
                                    );

                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.spacing_mut().item_spacing.x = 5.0;
                                        if small_danger_btn(ui, "Excluir").clicked() {
                                            ui_state.confirm_delete_pdv = Some((
                                                pdv_clone.id.clone(),
                                                pdv_clone.name.clone(),
                                            ));
                                        }
                                        if small_btn(ui, "Editar").clicked() {
                                            open_pdv_modal(
                                                ui_state,
                                                Some(pdv_clone.clone()),
                                                None,
                                                actions,
                                            );
                                        }
                                    });
                                });
                            });
                        row_rects.push((pdv_idx, row_frame.response.rect));
                    }

                    if let Some((drag_key, active_pdv_idx)) = ui_state.dragging_pdv.clone() {
                        if drag_key == group.key {
                            if ui.ctx().input(|i| i.pointer.primary_down()) {
                                if let Some(pos) = ui.ctx().input(|i| i.pointer.interact_pos()) {
                                    if let Some(active_pos) =
                                        row_rects.iter().position(|(idx, _)| *idx == active_pdv_idx)
                                    {
                                        if active_pos > 0
                                            && pos.y < row_rects[active_pos - 1].1.center().y
                                        {
                                            let target_idx = row_rects[active_pos - 1].0;
                                            swap_pdvs = Some((active_pdv_idx, target_idx));
                                            next_drag_pdv = Some((group.key.clone(), target_idx));
                                        } else if active_pos + 1 < row_rects.len()
                                            && pos.y > row_rects[active_pos + 1].1.center().y
                                        {
                                            let target_idx = row_rects[active_pos + 1].0;
                                            swap_pdvs = Some((active_pdv_idx, target_idx));
                                            next_drag_pdv = Some((group.key.clone(), target_idx));
                                        }
                                    }
                                }
                            } else {
                                ui_state.dragging_pdv = None;
                            }
                        }
                    }
                }
            });
        store_rects.push((g_idx, store_frame.response.rect));
        ui.add_space(10.0);
    }

    if let Some(drag_key) = ui_state.dragging_store.clone() {
        if ui.ctx().input(|i| i.pointer.primary_down()) {
            if let Some(pos) = ui.ctx().input(|i| i.pointer.interact_pos()) {
                if let Some(active_g) = groups.iter().position(|g| g.key == drag_key) {
                    if let Some(rect_pos) = store_rects.iter().position(|(g, _)| *g == active_g) {
                        if rect_pos > 0 && pos.y < store_rects[rect_pos - 1].1.center().y {
                            move_store = Some((active_g, -1));
                            ui_state.dragging_store_moved = true;
                        } else if rect_pos + 1 < store_rects.len()
                            && pos.y > store_rects[rect_pos + 1].1.center().y
                        {
                            move_store = Some((active_g, 1));
                            ui_state.dragging_store_moved = true;
                        }
                    }
                }
            }
        } else {
            ui_state.dragging_store = None;
            if ui_state.dragging_store_moved {
                ui_state.dragging_store_moved = false;
                ui_state.set_toast(
                    "Ordem das lojas atualizada. Clique em \"Salvar e Aplicar nas TVs\" para confirmar.",
                    false,
                );
            }
        }
    }

    if let Some((a, b)) = swap_pdvs {
        ui_state.draft.pdvs.swap(a, b);
        ui_state.reindex_pdvs();
        if let Some(nd) = next_drag_pdv {
            ui_state.dragging_pdv = Some(nd);
        }
    }

    if let Some((g_idx, delta)) = move_store {
        let target = (g_idx as isize + delta) as usize;
        let mut order: Vec<usize> = (0..groups.len()).collect();
        order.swap(g_idx, target);
        let mut rebuilt = Vec::with_capacity(ui_state.draft.pdvs.len());
        let mut rebuilt_stores = Vec::with_capacity(ui_state.draft.stores.len());
        for oi in order {
            let g_key = &groups[oi].key;
            if let Some(s) = ui_state
                .draft
                .stores
                .iter()
                .find(|s| store_group_key(&s.name) == *g_key)
                .cloned()
            {
                rebuilt_stores.push(s);
            }
            for &pi in &groups[oi].pdv_indices {
                rebuilt.push(ui_state.draft.pdvs[pi].clone());
            }
        }
        ui_state.draft.stores = rebuilt_stores;
        ui_state.draft.pdvs = rebuilt;
        ui_state.reindex_pdvs();
    }
}

// ---------------------------------------------------------------------------
// Tab 2: DVRs / NVRs
// ---------------------------------------------------------------------------

fn render_dvrs_tab(
    ui: &mut Ui,
    ui_state: &mut ConfigUiState,
    actions: &mut Vec<ConfigAction>,
) {
    let mut open_new = false;
    let mut import_ivms = false;

    page_header(
        ui,
        "DVRs / NVRs",
        "Cadastre gravadores Hikvision (SDK/RTSP), Intelbras ou templates RTSP personalizados",
        |ui| {
            if secondary_btn(ui, "Importar iVMS-4200 (.CSV)", 188.0, 30.0).clicked() {
                import_ivms = true;
            }
            if primary_btn(ui, "+ Novo DVR / NVR", 142.0, 30.0).clicked() {
                open_new = true;
            }
        },
    );

    if open_new {
        let idx = ui_state.draft.dvrs.len() + 1;
        ui_state.dvr_modal = Some(DvrModalState {
            editing_id: None,
            draft: DvrConfig {
                id: make_id("dvr"),
                name: format!("DVR {idx}"),
                ip: String::new(),
                port: 8000,
                sdk_port: Some(8000),
                serial_no: String::new(),
                user: "admin".to_string(),
                pass: String::new(),
                preset: DvrPreset::HikvisionSdk,
                custom_sub_template: String::new(),
                custom_main_template: String::new(),
            },
        });
    }
    if import_ivms {
        actions.push(ConfigAction::ImportIvmsCsv);
    }

    if ui_state.draft.dvrs.is_empty() {
        Frame::none()
            .fill(BG_SURFACE)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .rounding(Rounding::same(10.0))
            .inner_margin(Margin::symmetric(28.0, 36.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(semibold_text("Nenhum DVR / NVR cadastrado", 15.5, TEXT_PRIMARY));
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Cadastre um gravador manualmente ou importe um arquivo CSV exportado do iVMS-4200.",
                        )
                        .size(12.5)
                        .color(TEXT_SECONDARY),
                    );
                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        let total_w = 148.0 + 8.0 + 196.0;
                        let pad = ((ui.available_width() - total_w) * 0.5).max(0.0);
                        ui.add_space(pad);
                        if primary_btn(ui, "+ Novo DVR / NVR", 148.0, 32.0).clicked() {
                            let idx = ui_state.draft.dvrs.len() + 1;
                            ui_state.dvr_modal = Some(DvrModalState {
                                editing_id: None,
                                draft: DvrConfig {
                                    id: make_id("dvr"),
                                    name: format!("DVR {idx}"),
                                    ip: String::new(),
                                    port: 8000,
                                    sdk_port: Some(8000),
                                    serial_no: String::new(),
                                    user: "admin".to_string(),
                                    pass: String::new(),
                                    preset: DvrPreset::HikvisionSdk,
                                    custom_sub_template: String::new(),
                                    custom_main_template: String::new(),
                                },
                            });
                        }
                        if secondary_btn(ui, "Importar iVMS-4200 (.CSV)", 196.0, 32.0).clicked() {
                            actions.push(ConfigAction::ImportIvmsCsv);
                        }
                    });
                });
            });
        return;
    }

    const DVR_COL_STATUS: f32 = 54.0;
    const DVR_COL_NAME: f32 = 195.0;
    const DVR_COL_PROTO: f32 = 148.0;
    const DVR_COL_ADDR: f32 = 165.0;
    const DVR_COL_USER: f32 = 105.0;
    const DVR_ROW_GAP: f32 = 12.0;

    let dvrs_snapshot = ui_state.draft.dvrs.clone();
    Frame::none()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::symmetric(14.0, 12.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            Frame::none()
                .inner_margin(Margin::symmetric(10.0, 4.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = DVR_ROW_GAP;
                        col_header_centered(ui, DVR_COL_STATUS, "STATUS");
                        col_header(ui, DVR_COL_NAME, "DISPOSITIVO");
                        col_header(ui, DVR_COL_PROTO, "PROTOCOLO");
                        col_header(ui, DVR_COL_ADDR, "ENDEREÇO");
                        col_header(ui, DVR_COL_USER, "USUÁRIO");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(semibold_text("AÇÕES", 10.0, TEXT_MUTED));
                        });
                    });
                });
            ui.add_space(4.0);
            draw_divider(ui);
            ui.add_space(6.0);

            for (idx, dvr) in dvrs_snapshot.iter().enumerate() {
                let (preset_lbl, p_bg, p_fg, p_bd) = match dvr.preset {
                    DvrPreset::HikvisionSdk => (
                        "Hikvision SDK",
                        ACCENT_SOFT,
                        ACCENT,
                        ACCENT.gamma_multiply(0.35),
                    ),
                    DvrPreset::Hikvision => (
                        "Hikvision RTSP",
                        BG_ELEVATED,
                        TEXT_SECONDARY,
                        BORDER_SUBTLE,
                    ),
                    DvrPreset::Intelbras => (
                        "Intelbras / Dahua",
                        SUCCESS_SOFT,
                        STATUS_ONLINE,
                        STATUS_ONLINE.gamma_multiply(0.35),
                    ),
                    DvrPreset::Custom => (
                        "Personalizado",
                        WARN_SOFT,
                        STATUS_CONNECTING,
                        STATUS_CONNECTING.gamma_multiply(0.35),
                    ),
                };
                let row_bg = if idx % 2 == 1 {
                    BG_SURFACE_ALT
                } else {
                    Color32::TRANSPARENT
                };

                let probed = ui_state.dvr_status.get(&dvr.id).cloned();
                let live = ui_state.live_dvr_status.get(&dvr.id).cloned();
                let is_checking = matches!(probed, Some(ProbeStatus::Checking));
                let effective_status = if is_checking {
                    ProbeStatus::Checking
                } else if let Some(ls) = live.clone() {
                    ls
                } else if let Some(ps) = probed.clone() {
                    ps
                } else {
                    ProbeStatus::Unknown
                };

                if live.is_none() && probed.is_none() {
                    ui_state
                        .dvr_status
                        .insert(dvr.id.clone(), ProbeStatus::Checking);
                    actions.push(ConfigAction::TestDvr {
                        dvr: dvr.clone(),
                        silent: true,
                    });
                }

                Frame::none()
                    .fill(row_bg)
                    .rounding(Rounding::same(6.0))
                    .inner_margin(Margin::symmetric(10.0, 7.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = DVR_ROW_GAP;

                            let light_resp = status_light_cell(
                                ui,
                                DVR_COL_STATUS,
                                24.0,
                                &effective_status,
                                false,
                            );
                            if light_resp.clicked() && !is_checking {
                                ui_state
                                    .dvr_status
                                    .insert(dvr.id.clone(), ProbeStatus::Checking);
                                actions.push(ConfigAction::TestDvr {
                                    dvr: dvr.clone(),
                                    silent: false,
                                });
                            }

                            cell_box(ui, DVR_COL_NAME, 24.0, |ui| {
                                ui.add(
                                    egui::Label::new(semibold_text(&dvr.name, 13.0, TEXT_PRIMARY))
                                        .truncate(),
                                );
                            });
                            cell_box(ui, DVR_COL_PROTO, 24.0, |ui| {
                                pill_badge(ui, preset_lbl, p_bg, p_fg, Some(p_bd));
                            });
                            cell_box(ui, DVR_COL_ADDR, 24.0, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!("{}:{}", dvr.ip, dvr.port))
                                            .monospace()
                                            .size(12.0)
                                            .color(TEXT_SECONDARY),
                                    )
                                    .truncate(),
                                );
                            });
                            cell_box(ui, DVR_COL_USER, 24.0, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&dvr.user).size(12.0).color(TEXT_SECONDARY),
                                    )
                                    .truncate(),
                                );
                            });

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                if small_danger_btn(ui, "Excluir").clicked() {
                                    ui_state.confirm_delete_dvr = Some((idx, dvr.name.clone()));
                                }
                                if small_btn(ui, "Editar").clicked() {
                                    ui_state.dvr_modal = Some(DvrModalState {
                                        editing_id: Some(dvr.id.clone()),
                                        draft: dvr.clone(),
                                    });
                                }
                            });
                        });
                    });
            }
        });
}

// ---------------------------------------------------------------------------
// Tab 3: TVs e Rotação
// ---------------------------------------------------------------------------

fn render_tvs_tab(
    ui: &mut Ui,
    ui_state: &mut ConfigUiState,
    actions: &mut Vec<ConfigAction>,
) {
    page_header(
        ui,
        "TVs e Rotação",
        "Configure grade de exibição, proporção VNC/câmera, alternância automática e monitores físicos",
        |_| {},
    );

    let mut tv_count_changed = false;
    section_card(
        ui,
        "Parâmetros de Grade e Alternância",
        Some("Ajustes globais aplicados a todas as janelas de monitoramento"),
        |_| {},
        |ui| {
            let g = &mut ui_state.draft.general;
            egui::Grid::new("general_grid")
                .num_columns(4)
                .spacing([18.0, 10.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("Quantidade de TVs:").color(TEXT_SECONDARY));
                    if ui
                        .add(egui::DragValue::new(&mut g.tv_count).range(1..=6))
                        .changed()
                    {
                        tv_count_changed = true;
                    }
                    ui.label(RichText::new("PDVs por TV (por página):").color(TEXT_SECONDARY));
                    ui.add(egui::DragValue::new(&mut g.pdvs_per_tv).range(1..=12));
                    ui.end_row();

                    ui.label(RichText::new("Tempo para alternar (seg):").color(TEXT_SECONDARY));
                    ui.add(egui::DragValue::new(&mut g.rotation_seconds).range(5..=3600));
                    ui.label(RichText::new("Ocultar mouse após (seg):").color(TEXT_SECONDARY));
                    ui.add(egui::DragValue::new(&mut g.hide_cursor_seconds).range(0..=300));
                    ui.end_row();

                    ui.label(RichText::new("Modo de rotação:").color(TEXT_SECONDARY));
                    egui::ComboBox::from_id_salt("rot_mode")
                        .width(190.0)
                        .selected_text(match g.rotation_mode {
                            RotationMode::PerTv => "Por TV",
                            RotationMode::Global => "Pool Global",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut g.rotation_mode,
                                RotationMode::PerTv,
                                "Por TV",
                            );
                            ui.selectable_value(
                                &mut g.rotation_mode,
                                RotationMode::Global,
                                "Pool Global",
                            );
                        });
                    ui.label(RichText::new("Grade por TV:").color(TEXT_SECONDARY));
                    egui::ComboBox::from_id_salt("grid_layout")
                        .width(190.0)
                        .selected_text(g.grid_layout.as_str())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut g.grid_layout, GridLayout::Grid2x3, "2×3");
                            ui.selectable_value(&mut g.grid_layout, GridLayout::Grid3x2, "3×2");
                        });
                    ui.end_row();

                    ui.label(RichText::new("Divisão do card:").color(TEXT_SECONDARY));
                    egui::ComboBox::from_id_salt("card_split")
                        .width(190.0)
                        .selected_text(match g.card_split {
                            CardSplit::Horizontal => "Lado a lado",
                            CardSplit::Vertical => "Empilhado",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut g.card_split,
                                CardSplit::Horizontal,
                                "Lado a lado",
                            );
                            ui.selectable_value(
                                &mut g.card_split,
                                CardSplit::Vertical,
                                "Empilhado",
                            );
                        });
                    ui.label(RichText::new("Proporção VNC (%):").color(TEXT_SECONDARY));
                    egui::ComboBox::from_id_salt("vnc_ratio")
                        .width(190.0)
                        .selected_text(format!(
                            "{}% VNC / {}% Câmera",
                            g.vnc_ratio,
                            100 - g.vnc_ratio
                        ))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut g.vnc_ratio,
                                35,
                                "35% VNC / 65% Câmera",
                            );
                            ui.selectable_value(
                                &mut g.vnc_ratio,
                                50,
                                "50% VNC / 50% Câmera",
                            );
                            ui.selectable_value(
                                &mut g.vnc_ratio,
                                65,
                                "65% VNC / 35% Câmera",
                            );
                        });
                    ui.end_row();

                    ui.label(RichText::new("Preenchimento da câmera:").color(TEXT_SECONDARY));
                    egui::ComboBox::from_id_salt("cam_fit")
                        .width(190.0)
                        .selected_text(match g.camera_fit {
                            CameraFit::Fill => "Preencher painel",
                            CameraFit::Cover => "Recortar (sem distorcer)",
                            CameraFit::Contain => "Manter proporção",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut g.camera_fit,
                                CameraFit::Fill,
                                "Preencher painel",
                            );
                            ui.selectable_value(
                                &mut g.camera_fit,
                                CameraFit::Cover,
                                "Recortar (sem distorcer)",
                            );
                            ui.selectable_value(
                                &mut g.camera_fit,
                                CameraFit::Contain,
                                "Manter proporção",
                            );
                        });
                    ui.label("");
                    ui.label("");
                    ui.end_row();
                });

            ui.add_space(12.0);
            draw_divider(ui);
            ui.add_space(10.0);

            egui::Grid::new("general_toggles_grid")
                .num_columns(2)
                .spacing([28.0, 8.0])
                .show(ui, |ui| {
                    ui.checkbox(
                        &mut g.keep_streams_alive,
                        "Manter câmeras e VNC conectados entre trocas de página",
                    );
                    ui.checkbox(
                        &mut g.vnc_fill,
                        "Esticar tela VNC para preencher 100% do painel",
                    );
                    ui.end_row();

                    ui.checkbox(
                        &mut g.auto_hide_bar,
                        "Ocultar barra inferior automaticamente na TV",
                    );
                    ui.checkbox(&mut g.fullscreen, "Abrir em Tela Cheia nas TVs");
                    ui.end_row();

                    ui.checkbox(
                        &mut g.simulate_missing_tvs,
                        "Simular TVs faltantes em janelas (modo teste)",
                    );
                    ui.checkbox(&mut g.force_rtsp_tcp, "Forçar transporte RTSP sobre TCP");
                    ui.end_row();

                    ui.checkbox(
                        &mut g.auto_start_windows,
                        "Iniciar automaticamente com o Windows",
                    );
                    ui.label("");
                    ui.end_row();
                });
        },
    );

    if tv_count_changed {
        ui_state.sync_tvs();
    }

    ui.add_space(14.0);
    section_card(
        ui,
        "Resolução e Taxa de Quadros (Câmeras e VNC)",
        Some("Aplicado a todos os PDVs na grade das TVs (a Visão Ampliada mantém alta resolução)"),
        |_| {},
        |ui| {
            let g = &mut ui_state.draft.general;
            ui.columns(2, |cols| {
                // Left card: Cameras
                Frame::none()
                    .fill(BG_SURFACE_ALT)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::same(12.0))
                    .show(&mut cols[0], |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            draw_status_dot(ui, ACCENT, 3.2);
                            ui.label(semibold_text("CÂMERAS (DVR / RTSP)", 11.5, ACCENT));
                        });
                        ui.add_space(8.0);
                        egui::Grid::new("cfg_cam_res_grid")
                            .num_columns(2)
                            .spacing([12.0, 8.0])
                            .show(ui, |ui| {
                                ui.label(RichText::new("Resolução:").color(TEXT_SECONDARY));
                                egui::ComboBox::from_id_salt("cfg_cam_res")
                                    .width(220.0)
                                    .selected_text(g.camera_resolution.label())
                                    .show_ui(ui, |ui| {
                                        for opt in [
                                            CameraResolution::SubStream,
                                            CameraResolution::Sd480p,
                                            CameraResolution::Hd720p,
                                            CameraResolution::FullHd,
                                        ] {
                                            ui.selectable_value(
                                                &mut g.camera_resolution,
                                                opt,
                                                opt.label(),
                                            );
                                        }
                                    });
                                ui.end_row();

                                ui.label(
                                    RichText::new("Quadros por segundo:").color(TEXT_SECONDARY),
                                );
                                egui::ComboBox::from_id_salt("cfg_cam_fps")
                                    .width(220.0)
                                    .selected_text(format!("{} FPS", g.camera_fps))
                                    .show_ui(ui, |ui| {
                                        for fps in [3u32, 5, 8, 10, 15, 20, 25, 30] {
                                            ui.selectable_value(
                                                &mut g.camera_fps,
                                                fps,
                                                format!("{fps} FPS"),
                                            );
                                        }
                                    });
                                ui.end_row();
                            });
                    });

                // Right card: VNC
                Frame::none()
                    .fill(BG_SURFACE_ALT)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::same(12.0))
                    .show(&mut cols[1], |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            draw_status_dot(ui, STATUS_ONLINE, 3.2);
                            ui.label(semibold_text("VNC (TELA DO PDV)", 11.5, STATUS_ONLINE));
                        });
                        ui.add_space(8.0);
                        egui::Grid::new("cfg_vnc_res_grid")
                            .num_columns(2)
                            .spacing([12.0, 8.0])
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("Resolução / Nitidez:").color(TEXT_SECONDARY),
                                );
                                egui::ComboBox::from_id_salt("cfg_vnc_res")
                                    .width(220.0)
                                    .selected_text(g.vnc_resolution.label())
                                    .show_ui(ui, |ui| {
                                        for opt in [
                                            VncResolution::Low,
                                            VncResolution::Medium,
                                            VncResolution::High,
                                            VncResolution::Native,
                                        ] {
                                            ui.selectable_value(
                                                &mut g.vnc_resolution,
                                                opt,
                                                opt.label(),
                                            );
                                        }
                                    });
                                ui.end_row();

                                ui.label(
                                    RichText::new("Quadros por segundo:").color(TEXT_SECONDARY),
                                );
                                egui::ComboBox::from_id_salt("cfg_vnc_fps")
                                    .width(220.0)
                                    .selected_text(format!("{} FPS", g.vnc_fps))
                                    .show_ui(ui, |ui| {
                                        for fps in [2u32, 5, 10, 15, 20, 30] {
                                            ui.selectable_value(
                                                &mut g.vnc_fps,
                                                fps,
                                                format!("{fps} FPS"),
                                            );
                                        }
                                    });
                                ui.end_row();
                            });
                    });
            });
        },
    );

    ui.add_space(14.0);
    let mut identify_clicked = false;
    let mut refresh_clicked = false;

    let displays_summary = if ui_state.displays.is_empty() {
        "Nenhum monitor detectado.".to_string()
    } else {
        let items: Vec<&str> = ui_state
            .displays
            .iter()
            .map(|d| d.summary.as_str())
            .collect();
        format!(
            "Detectados {} monitor(es): {}",
            items.len(),
            items.join("  •  ")
        )
    };
    let displays = ui_state.displays.clone();
    let default_rot = ui_state.draft.general.rotation_seconds;

    section_card(
        ui,
        "Mapeamento de Monitores / TVs Conectados",
        Some("Associe cada TV ao monitor físico desejado e personalize rótulo, tempo e grade"),
        |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if primary_btn(ui, "Identificar Telas", 128.0, 28.0).clicked() {
                identify_clicked = true;
            }
            if secondary_btn(ui, "Atualizar Monitores", 140.0, 28.0).clicked() {
                refresh_clicked = true;
            }
        },
        |ui| {
            Frame::none()
                .fill(BG_SURFACE_ALT)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .rounding(Rounding::same(8.0))
                .inner_margin(Margin::symmetric(12.0, 8.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        draw_status_dot(
                            ui,
                            if displays.is_empty() {
                                STATUS_CONNECTING
                            } else {
                                STATUS_ONLINE
                            },
                            3.5,
                        );
                        ui.label(
                            RichText::new(&displays_summary)
                                .size(12.0)
                                .color(TEXT_SECONDARY),
                        );
                    });
                });

            const TV_COL_TV: f32 = 58.0;
            const TV_COL_LABEL: f32 = 148.0;
            const TV_COL_DISP: f32 = 270.0;
            const TV_COL_ROT: f32 = 122.0;
            const TV_COL_GRID: f32 = 150.0;
            const TV_ROW_GAP: f32 = 10.0;

            ui.add_space(10.0);
            Frame::none()
                .inner_margin(Margin::symmetric(8.0, 2.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = TV_ROW_GAP;
                        col_header(ui, TV_COL_TV, "TV");
                        col_header(ui, TV_COL_LABEL, "RÓTULO");
                        col_header(ui, TV_COL_DISP, "MONITOR FÍSICO");
                        col_header(ui, TV_COL_ROT, "ROTAÇÃO (s)");
                        col_header(ui, TV_COL_GRID, "GRADE");
                    });
                });
            ui.add_space(4.0);

            for (i, tv) in ui_state.draft.tvs.iter_mut().enumerate() {
                let row_bg = if i % 2 == 1 {
                    BG_SURFACE_ALT
                } else {
                    Color32::TRANSPARENT
                };
                Frame::none()
                    .fill(row_bg)
                    .rounding(Rounding::same(6.0))
                    .inner_margin(Margin::symmetric(8.0, 5.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = TV_ROW_GAP;
                            cell_box(ui, TV_COL_TV, 32.0, |ui| {
                                pill_badge(
                                    ui,
                                    &format!("TV {}", tv.tv_index + 1),
                                    ACCENT_SOFT,
                                    ACCENT,
                                    Some(ACCENT.gamma_multiply(0.3)),
                                );
                            });

                            cell_box(ui, TV_COL_LABEL, 32.0, |ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut tv.label).desired_width(132.0),
                                );
                            });

                            cell_box(ui, TV_COL_DISP, 32.0, |ui| {
                                let current_disp_lbl = tv
                                    .display_id
                                    .and_then(|id| displays.iter().find(|d| d.id == id))
                                    .map(|d| d.summary.as_str())
                                    .unwrap_or("Automático (esq -> dir)");
                                egui::ComboBox::from_id_salt(("tv_disp", tv.tv_index))
                                    .selected_text(current_disp_lbl)
                                    .width(254.0)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut tv.display_id,
                                            None,
                                            "Automático (esq -> dir)",
                                        );
                                        for d in &displays {
                                            ui.selectable_value(
                                                &mut tv.display_id,
                                                Some(d.id),
                                                &d.summary,
                                            );
                                        }
                                    });
                            });

                            cell_box(ui, TV_COL_ROT, 32.0, |ui| {
                                let mut rot_str = tv
                                    .rotation_seconds
                                    .map(|v| v.to_string())
                                    .unwrap_or_default();
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(&mut rot_str)
                                            .desired_width(106.0)
                                            .hint_text(format!("Padrão ({default_rot}s)")),
                                    )
                                    .changed()
                                {
                                    tv.rotation_seconds = rot_str
                                        .trim()
                                        .parse::<u32>()
                                        .ok()
                                        .map(|v| v.clamp(5, 3600));
                                }
                            });

                            cell_box(ui, TV_COL_GRID, 32.0, |ui| {
                                egui::ComboBox::from_id_salt(("tv_grid", tv.tv_index))
                                    .width(134.0)
                                    .selected_text(match tv.grid_layout {
                                        None => "Padrão geral",
                                        Some(GridLayout::Grid2x3) => "2×3",
                                        Some(GridLayout::Grid3x2) => "3×2",
                                    })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut tv.grid_layout,
                                            None,
                                            "Padrão geral",
                                        );
                                        ui.selectable_value(
                                            &mut tv.grid_layout,
                                            Some(GridLayout::Grid2x3),
                                            "2×3",
                                        );
                                        ui.selectable_value(
                                            &mut tv.grid_layout,
                                            Some(GridLayout::Grid3x2),
                                            "3×2",
                                        );
                                    });
                            });
                        });
                    });
            }
        },
    );

    if identify_clicked {
        actions.push(ConfigAction::IdentifyDisplays);
    }
    if refresh_clicked {
        actions.push(ConfigAction::RefreshDisplays);
    }
}

// ---------------------------------------------------------------------------
// Tab 4: Importar, Backup e Atualizações
// ---------------------------------------------------------------------------

fn render_backup_tab(
    ui: &mut Ui,
    update_state: &UpdateUiState,
    actions: &mut Vec<ConfigAction>,
) {
    page_header(
        ui,
        "Importar, Backup e Atualizações",
        "Gerencie versões do aplicativo, backups completos em JSON e planilhas CSV",
        |_| {},
    );

    // Card 1: Updates
    let (status_msg, status_col, status_bg, busy) = match update_state {
        UpdateUiState::Idle => (
            "Verificação automática ativa (a cada 6 horas).".to_string(),
            TEXT_SECONDARY,
            BG_SURFACE_ALT,
            false,
        ),
        UpdateUiState::Checking => (
            "Verificando novas versões no GitHub...".to_string(),
            ACCENT,
            ACCENT_SOFT,
            true,
        ),
        UpdateUiState::UpToDate => (
            "Você já está na versão mais recente.".to_string(),
            STATUS_ONLINE,
            SUCCESS_SOFT,
            false,
        ),
        UpdateUiState::Available(info) => (
            format!("Nova versão disponível: {}", info.tag_name),
            ACCENT,
            ACCENT_SOFT,
            false,
        ),
        UpdateUiState::Downloading { info, progress } => {
            let pct = (progress.fraction() * 100.0).round();
            (
                format!("Baixando {} ({pct:.0}%)...", info.tag_name),
                STATUS_CONNECTING,
                WARN_SOFT,
                true,
            )
        }
        UpdateUiState::Applying => (
            "Aplicando atualização e reiniciando...".to_string(),
            STATUS_CONNECTING,
            WARN_SOFT,
            true,
        ),
        UpdateUiState::Error(err) => (
            format!("Erro ao verificar: {err}"),
            STATUS_OFFLINE,
            DANGER_BG,
            false,
        ),
    };

    section_card(
        ui,
        "Atualizações (GitHub Releases)",
        Some("Mantém o MonitorPDV atualizado preservando config.json e hiksdk\\"),
        |ui| {
            pill_badge(
                ui,
                &format!("v{CURRENT_VERSION}"),
                ACCENT_SOFT,
                ACCENT,
                Some(ACCENT.gamma_multiply(0.35)),
            );
        },
        |ui| {
            Frame::none()
                .fill(status_bg)
                .stroke(Stroke::new(1.0_f32, status_col.gamma_multiply(0.35)))
                .rounding(Rounding::same(8.0))
                .inner_margin(Margin::symmetric(12.0, 8.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        draw_status_dot(ui, status_col, 3.5);
                        ui.label(RichText::new(status_msg).size(12.5).color(TEXT_PRIMARY));
                    });
                });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if secondary_btn(ui, "Verificar Atualizações", 164.0, 32.0).clicked() {
                        actions.push(ConfigAction::CheckUpdates);
                    }
                });
                if let UpdateUiState::Available(info) = update_state {
                    if primary_btn(
                        ui,
                        &format!("Baixar e Instalar ({})", info.tag_name),
                        196.0,
                        32.0,
                    )
                    .clicked()
                    {
                        actions.push(ConfigAction::OpenUpdateModal);
                    }
                }
            });
        },
    );

    ui.add_space(12.0);
    section_card(
        ui,
        "Backup Completo da Configuração (.JSON)",
        Some("Salve ou restaure DVRs, PDVs e TVs (mesmo formato compatível com a versão Electron)"),
        |_| {},
        |ui| {
            ui.horizontal(|ui| {
                if primary_btn(ui, "Exportar JSON", 136.0, 32.0).clicked() {
                    actions.push(ConfigAction::ExportJson);
                }
                if secondary_btn(ui, "Importar JSON", 136.0, 32.0).clicked() {
                    actions.push(ConfigAction::ImportJson);
                }
            });
        },
    );

    ui.add_space(12.0);
    section_card(
        ui,
        "Importar DVRs do iVMS-4200 (.CSV)",
        Some("Importa dispositivos CSV do iVMS-4200 diretamente no modo Hikvision SDK (porta 8000 / NAT)"),
        |_| {},
        |ui| {
            if secondary_btn(ui, "Importar CSV do iVMS-4200", 204.0, 32.0).clicked() {
                actions.push(ConfigAction::ImportIvmsCsv);
            }
        },
    );

    ui.add_space(12.0);
    section_card(
        ui,
        "Planilha de PDVs em Massa (.CSV)",
        Some("Exporte ou substitua toda a lista de caixas usando planilha separada por ponto-e-vírgula (;)"),
        |_| {},
        |ui| {
            Frame::none()
                .fill(BG_INPUT)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .rounding(Rounding::same(8.0))
                .inner_margin(Margin::symmetric(12.0, 9.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(
                            "nome;tv;vnc_host;vnc_port;vnc_password;camera_modo;dvr_nome;canal;rtsp_sub;rtsp_main;ativo",
                        )
                        .monospace()
                        .size(11.5)
                        .color(TEXT_SECONDARY),
                    );
                });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if secondary_btn(ui, "Exportar CSV", 130.0, 32.0).clicked() {
                    actions.push(ConfigAction::ExportCsv);
                }
                if secondary_btn(ui, "Importar CSV (substitui lista)", 214.0, 32.0).clicked() {
                    actions.push(ConfigAction::ImportCsv);
                }
            });
        },
    );
}

// ---------------------------------------------------------------------------
// Modals
// ---------------------------------------------------------------------------

fn render_store_modal(ctx: &egui::Context, ui_state: &mut ConfigUiState) {
    let Some(mut modal) = ui_state.store_modal.take() else {
        return;
    };
    render_modal_backdrop(ctx, "store_modal_backdrop");

    let mut keep_open = true;
    let mut save = false;
    let title = if modal.editing_key.is_some() {
        "Editar Loja"
    } else {
        "Nova Loja"
    };

    egui::Window::new(semibold_text(title, 15.0, TEXT_PRIMARY))
        .id(egui::Id::new("store_modal_window"))
        .collapsible(false)
        .auto_sized()
        .min_width(440.0)
        .max_width(500.0)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(modal_frame())
        .show(ctx, |ui| {
            ui.set_min_width(404.0);
            egui::Grid::new("store_modal_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("Nome da Loja:").color(TEXT_SECONDARY));
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut modal.name)
                            .hint_text("Ex.: LOJA 40 ou Matriz")
                            .desired_width(260.0),
                    );
                    if resp.changed() {
                        modal.error = None;
                    }
                    ui.end_row();

                    ui.label(RichText::new("DVR padrão:").color(TEXT_SECONDARY));
                    let dvr_lbl = if modal.default_dvr_id.is_empty() {
                        "Nenhum (opcional)".to_string()
                    } else {
                        ui_state
                            .draft
                            .dvrs
                            .iter()
                            .find(|d| d.id == modal.default_dvr_id)
                            .map(|d| format!("{} ({})", d.name, d.ip))
                            .unwrap_or_else(|| "Nenhum (opcional)".to_string())
                    };
                    egui::ComboBox::from_id_salt("modal_store_dvr")
                        .width(260.0)
                        .selected_text(dvr_lbl)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut modal.default_dvr_id,
                                String::new(),
                                "Nenhum (opcional)",
                            );
                            for d in &ui_state.draft.dvrs {
                                ui.selectable_value(
                                    &mut modal.default_dvr_id,
                                    d.id.clone(),
                                    format!("{} ({})", d.name, d.ip),
                                );
                            }
                        });
                    ui.end_row();
                });

            if let Some(err) = &modal.error {
                ui.add_space(6.0);
                ui.label(RichText::new(err).size(11.5).color(STATUS_OFFLINE));
            }

            ui.add_space(12.0);
            draw_divider(ui);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if primary_btn(ui, "Salvar Loja", 112.0, 30.0).clicked() {
                        save = true;
                    }
                    if secondary_btn(ui, "Cancelar", 92.0, 30.0).clicked() {
                        keep_open = false;
                    }
                });
            });
        });

    if save {
        let trimmed = modal.name.trim().to_string();
        if trimmed.is_empty() {
            modal.error = Some("Informe o nome da loja.".to_string());
            ui_state.store_modal = Some(modal);
            return;
        }
        let new_key = store_group_key(&trimmed);
        let conflict = collect_known_stores(&ui_state.draft).iter().any(|(n, _)| {
            let k = store_group_key(n);
            k == new_key && modal.editing_key.as_deref() != Some(k.as_str())
        });
        if conflict {
            modal.error = Some(format!("Já existe uma loja chamada \"{trimmed}\"."));
            ui_state.store_modal = Some(modal);
            return;
        }

        if let Some(old_key) = modal.editing_key {
            if let Some(slot) = ui_state
                .draft
                .stores
                .iter_mut()
                .find(|s| store_group_key(&s.name) == old_key)
            {
                slot.name = trimmed.clone();
                slot.default_dvr_id = modal.default_dvr_id.clone();
            } else {
                ui_state.draft.stores.push(normalize_store(
                    StoreConfig {
                        id: make_id("store"),
                        name: trimmed.clone(),
                        default_dvr_id: modal.default_dvr_id.clone(),
                    },
                    ui_state.draft.stores.len(),
                ));
            }
            for pdv in &mut ui_state.draft.pdvs {
                if get_pdv_store_info(pdv, &ui_state.draft.dvrs).0 == old_key {
                    pdv.store = trimmed.clone();
                }
            }
            if ui_state.expanded_stores.remove(&old_key) {
                ui_state.expanded_stores.insert(new_key);
            }
            ui_state.set_toast(format!("Loja atualizada para \"{trimmed}\"."), false);
        } else {
            ui_state.draft.stores.push(normalize_store(
                StoreConfig {
                    id: make_id("store"),
                    name: trimmed.clone(),
                    default_dvr_id: modal.default_dvr_id,
                },
                ui_state.draft.stores.len(),
            ));
            ui_state.expanded_stores.insert(new_key);
            ui_state.set_toast(
                format!("Loja \"{trimmed}\" cadastrada! Clique em + PDV para adicionar caixas."),
                false,
            );
        }
    } else if keep_open {
        ui_state.store_modal = Some(modal);
    }
}

fn open_pdv_modal(
    ui_state: &mut ConfigUiState,
    pdv: Option<PdvConfig>,
    preset: Option<(String, String, TvAssignment)>,
    actions: &mut Vec<ConfigAction>,
) {
    let editing_id = pdv.as_ref().map(|p| p.id.clone());
    let mut name_auto = false;
    let draft = if let Some(mut p) = pdv {
        if p.store.trim().is_empty() {
            let (k, label, _) = get_pdv_store_info(&p, &ui_state.draft.dvrs);
            if k != "other" {
                p.store = label;
            }
        }
        p
    } else {
        name_auto = true;
        let (store, dvr_id, tv_index) = if let Some((did, store_lbl, tv)) = preset {
            let resolved_dvr = if !did.is_empty() {
                did
            } else {
                resolve_store_default_dvr(&ui_state.draft, &store_lbl)
            };
            (store_lbl, resolved_dvr, tv)
        } else {
            let first_store = collect_known_stores(&ui_state.draft)
                .into_iter()
                .next()
                .unwrap_or_default();
            let did = if !first_store.1.is_empty() {
                first_store.1
            } else {
                ui_state
                    .draft
                    .dvrs
                    .first()
                    .map(|d| d.id.clone())
                    .unwrap_or_default()
            };
            (first_store.0, did, TvAssignment::Index(0))
        };
        let next_num = next_pdv_number_for_store(&ui_state.draft, &store);
        let name = if store.is_empty() {
            format!("PDV {next_num:02}")
        } else {
            format!("{store} PDV {next_num:02}")
        };
        PdvConfig {
            id: make_id("pdv"),
            store,
            name,
            tv_index,
            order: ui_state.draft.pdvs.len() as i64,
            enabled: true,
            vnc_host: String::new(),
            vnc_port: 5900,
            vnc_password: String::new(),
            camera_mode: if dvr_id.is_empty() {
                CameraMode::Url
            } else {
                CameraMode::Dvr
            },
            dvr_id,
            dvr_channel: 1,
            rtsp_sub_url: String::new(),
            rtsp_main_url: String::new(),
        }
    };

    let dvr_id = draft.dvr_id.clone();
    if draft.camera_mode == CameraMode::Dvr
        && !dvr_id.is_empty()
        && !ui_state.dvr_channels_cache.contains_key(&dvr_id)
    {
        if let Some(dvr) = ui_state
            .draft
            .dvrs
            .iter()
            .find(|d| d.id == dvr_id)
            .cloned()
        {
            actions.push(ConfigAction::LoadDvrChannels { dvr, force: false });
        }
    }

    ui_state.pdv_modal = Some(PdvModalState {
        editing_id,
        draft,
        test_output: None,
        last_loaded_dvr_id: dvr_id,
        channel_status: String::new(),
        name_auto,
        inline_new_store: false,
        inline_store_name: String::new(),
    });
}

fn render_pdv_modal(
    ctx: &egui::Context,
    ui_state: &mut ConfigUiState,
    actions: &mut Vec<ConfigAction>,
) {
    let Some(mut modal) = ui_state.pdv_modal.take() else {
        return;
    };
    render_modal_backdrop(ctx, "pdv_modal_backdrop");

    let mut keep_open = true;
    let mut save = false;
    let title = if modal.editing_id.is_some() {
        format!("Editar {}", modal.draft.name)
    } else {
        "Novo PDV".to_string()
    };

    let max_body_h = (ctx.screen_rect().height() - 165.0).max(220.0);
    egui::Window::new(semibold_text(title, 15.0, TEXT_PRIMARY))
        .id(egui::Id::new("pdv_modal_window"))
        .collapsible(false)
        .auto_sized()
        .min_width(520.0)
        .max_width(560.0)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(modal_frame())
        .show(ctx, |ui| {
            ui.set_min_width(484.0);
            ScrollArea::vertical()
                .max_height(max_body_h)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    egui::Grid::new("pdv_modal_grid_top")
                        .num_columns(2)
                        .spacing([12.0, 7.0])
                        .show(ui, |ui| {
                            let known_stores = collect_known_stores(&ui_state.draft);
                            let prev_store = modal.draft.store.clone();
                            ui.label(RichText::new("Loja:").color(TEXT_SECONDARY));
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let store_lbl = if modal.draft.store.trim().is_empty() {
                                    "Sem loja (Outros)".to_string()
                                } else {
                                    modal.draft.store.clone()
                                };
                                egui::ComboBox::from_id_salt("modal_pdv_store")
                                    .width(214.0)
                                    .selected_text(store_lbl)
                                    .show_ui(ui, |ui| {
                                        for (s_name, _) in &known_stores {
                                            ui.selectable_value(
                                                &mut modal.draft.store,
                                                s_name.clone(),
                                                s_name,
                                            );
                                        }
                                        ui.selectable_value(
                                            &mut modal.draft.store,
                                            String::new(),
                                            "Sem loja (Outros)",
                                        );
                                    });
                                if secondary_btn(ui, "+ Nova", 68.0, 24.0).clicked() {
                                    modal.inline_new_store = !modal.inline_new_store;
                                }
                            });
                            ui.end_row();

                            if modal.draft.store != prev_store {
                                if modal.draft.camera_mode == CameraMode::Dvr {
                                    let def_dvr = resolve_store_default_dvr(
                                        &ui_state.draft,
                                        &modal.draft.store,
                                    );
                                    if !def_dvr.is_empty() {
                                        modal.draft.dvr_id = def_dvr;
                                    }
                                }
                                if modal.editing_id.is_none() && modal.name_auto {
                                    let n = next_pdv_number_for_store(
                                        &ui_state.draft,
                                        &modal.draft.store,
                                    );
                                    modal.draft.name = if modal.draft.store.trim().is_empty() {
                                        format!("PDV {n:02}")
                                    } else {
                                        format!("{} PDV {n:02}", modal.draft.store.trim())
                                    };
                                }
                            }

                            if modal.inline_new_store {
                                ui.label("");
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    ui.add(
                                        egui::TextEdit::singleline(&mut modal.inline_store_name)
                                            .hint_text("Nome da nova loja...")
                                            .desired_width(214.0),
                                    );
                                    if primary_btn(ui, "Criar", 68.0, 24.0).clicked() {
                                        let name = modal.inline_store_name.trim().to_string();
                                        if !name.is_empty() {
                                            let key = store_group_key(&name);
                                            if !ui_state
                                                .draft
                                                .stores
                                                .iter()
                                                .any(|s| store_group_key(&s.name) == key)
                                            {
                                                ui_state.draft.stores.push(normalize_store(
                                                    StoreConfig {
                                                        id: make_id("store"),
                                                        name: name.clone(),
                                                        default_dvr_id: String::new(),
                                                    },
                                                    ui_state.draft.stores.len(),
                                                ));
                                            }
                                            ui_state.expanded_stores.insert(key);
                                            modal.draft.store = name.clone();
                                            if modal.editing_id.is_none() && modal.name_auto {
                                                let n = next_pdv_number_for_store(
                                                    &ui_state.draft,
                                                    &name,
                                                );
                                                modal.draft.name = format!("{name} PDV {n:02}");
                                            }
                                            modal.inline_store_name.clear();
                                            modal.inline_new_store = false;
                                        }
                                    }
                                });
                                ui.end_row();
                            }

                            ui.label(RichText::new("Nome do PDV:").color(TEXT_SECONDARY));
                            let name_resp = ui.add(
                                egui::TextEdit::singleline(&mut modal.draft.name)
                                    .desired_width(290.0),
                            );
                            if name_resp.changed() {
                                modal.name_auto = false;
                            }
                            ui.end_row();

                            ui.label(RichText::new("TV de Exibição:").color(TEXT_SECONDARY));
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                let tv_lbl = format_tv_label(&ui_state.draft, &modal.draft.tv_index);
                                egui::ComboBox::from_id_salt("modal_pdv_tv")
                                    .width(190.0)
                                    .selected_text(tv_lbl)
                                    .show_ui(ui, |ui| {
                                        for i in 0..ui_state.draft.general.tv_count {
                                            let lbl = ui_state
                                                .draft
                                                .tvs
                                                .get(i)
                                                .map(|t| t.label.as_str())
                                                .unwrap_or("TV");
                                            ui.selectable_value(
                                                &mut modal.draft.tv_index,
                                                TvAssignment::Index(i),
                                                lbl,
                                            );
                                        }
                                        ui.selectable_value(
                                            &mut modal.draft.tv_index,
                                            TvAssignment::Auto,
                                            "Automático",
                                        );
                                    });
                                ui.checkbox(&mut modal.draft.enabled, "PDV ativo");
                            });
                            ui.end_row();
                        });

                    ui.add_space(6.0);
                    draw_divider(ui);
                    ui.add_space(6.0);
                    ui.label(semibold_text("Conexão VNC", 12.0, ACCENT));
                    ui.add_space(4.0);

                    egui::Grid::new("pdv_modal_grid_vnc")
                        .num_columns(2)
                        .spacing([12.0, 7.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("IP / Host do VNC:").color(TEXT_SECONDARY));
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.add(
                                    egui::TextEdit::singleline(&mut modal.draft.vnc_host)
                                        .desired_width(210.0),
                                );
                                ui.label(RichText::new(":").color(TEXT_MUTED));
                                ui.add(
                                    egui::DragValue::new(&mut modal.draft.vnc_port).range(1..=65535),
                                );
                            });
                            ui.end_row();

                            ui.label(RichText::new("Senha VNC:").color(TEXT_SECONDARY));
                            ui.add(
                                egui::TextEdit::singleline(&mut modal.draft.vnc_password)
                                    .password(true)
                                    .desired_width(290.0),
                            );
                            ui.end_row();
                        });

                    ui.add_space(6.0);
                    draw_divider(ui);
                    ui.add_space(6.0);
                    ui.label(semibold_text("Câmera", 12.0, ACCENT));
                    ui.add_space(4.0);

                    egui::Grid::new("pdv_modal_grid_cam")
                        .num_columns(2)
                        .spacing([12.0, 7.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Origem da Câmera:").color(TEXT_SECONDARY));
                            egui::ComboBox::from_id_salt("modal_pdv_cam_mode")
                                .width(290.0)
                                .selected_text(match modal.draft.camera_mode {
                                    CameraMode::Dvr => "DVR / NVR cadastrado",
                                    CameraMode::Url => "URL RTSP Direta",
                                    CameraMode::None => "Sem câmera (só VNC)",
                                })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut modal.draft.camera_mode,
                                        CameraMode::Dvr,
                                        "DVR / NVR cadastrado",
                                    );
                                    ui.selectable_value(
                                        &mut modal.draft.camera_mode,
                                        CameraMode::Url,
                                        "URL RTSP Direta",
                                    );
                                    ui.selectable_value(
                                        &mut modal.draft.camera_mode,
                                        CameraMode::None,
                                        "Sem câmera (só VNC)",
                                    );
                                });
                            ui.end_row();

                            if modal.draft.camera_mode == CameraMode::Dvr {
                                ui.label(RichText::new("DVR / NVR:").color(TEXT_SECONDARY));
                                let dvr_lbl = ui_state
                                    .draft
                                    .dvrs
                                    .iter()
                                    .find(|d| d.id == modal.draft.dvr_id)
                                    .map(|d| format!("{} ({})", d.name, d.ip))
                                    .unwrap_or_else(|| "Selecione o DVR...".to_string());
                                egui::ComboBox::from_id_salt("modal_pdv_dvr")
                                    .selected_text(dvr_lbl)
                                    .width(290.0)
                                    .show_ui(ui, |ui| {
                                        for d in &ui_state.draft.dvrs {
                                            ui.selectable_value(
                                                &mut modal.draft.dvr_id,
                                                d.id.clone(),
                                                format!("{} ({})", d.name, d.ip),
                                            );
                                        }
                                    });
                                ui.end_row();

                                if modal.draft.dvr_id != modal.last_loaded_dvr_id {
                                    modal.last_loaded_dvr_id = modal.draft.dvr_id.clone();
                                    if let Some(dvr) = ui_state
                                        .draft
                                        .dvrs
                                        .iter()
                                        .find(|d| d.id == modal.draft.dvr_id)
                                        .cloned()
                                    {
                                        actions.push(ConfigAction::LoadDvrChannels {
                                            dvr,
                                            force: false,
                                        });
                                    }
                                }

                                ui.label(RichText::new("Canal / Câmera:").color(TEXT_SECONDARY));
                                ui.horizontal(|ui| {
                                    let cached =
                                        ui_state.dvr_channels_cache.get(&modal.draft.dvr_id);
                                    let ch_lbl = cached
                                        .and_then(|(list, _)| {
                                            list.iter().find(|c| c.id == modal.draft.dvr_channel)
                                        })
                                        .map(|c| format!("Canal {:02} — {}", c.id, c.name))
                                        .unwrap_or_else(|| {
                                            format!("Canal {:02}", modal.draft.dvr_channel)
                                        });
                                    egui::ComboBox::from_id_salt("modal_pdv_ch")
                                        .selected_text(ch_lbl)
                                        .width(206.0)
                                        .show_ui(ui, |ui| {
                                            if let Some((list, _)) = cached {
                                                for c in list {
                                                    ui.selectable_value(
                                                        &mut modal.draft.dvr_channel,
                                                        c.id,
                                                        format!("Canal {:02} — {}", c.id, c.name),
                                                    );
                                                }
                                            } else {
                                                for ch in 1..=32u32 {
                                                    ui.selectable_value(
                                                        &mut modal.draft.dvr_channel,
                                                        ch,
                                                        format!("Canal {ch:02}"),
                                                    );
                                                }
                                            }
                                        });
                                    if secondary_btn(ui, "Atualizar", 76.0, 26.0).clicked() {
                                        if let Some(dvr) = ui_state
                                            .draft
                                            .dvrs
                                            .iter()
                                            .find(|d| d.id == modal.draft.dvr_id)
                                            .cloned()
                                        {
                                            ui_state.dvr_channels_cache.remove(&dvr.id);
                                            actions.push(ConfigAction::LoadDvrChannels {
                                                dvr,
                                                force: true,
                                            });
                                        }
                                    }
                                });
                                ui.end_row();
                                if !modal.channel_status.is_empty() {
                                    ui.label("");
                                    ui.label(
                                        RichText::new(&modal.channel_status)
                                            .size(11.0)
                                            .color(TEXT_SECONDARY),
                                    );
                                    ui.end_row();
                                }
                            } else if modal.draft.camera_mode == CameraMode::Url {
                                ui.label(RichText::new("RTSP Sub-stream:").color(TEXT_SECONDARY));
                                ui.add(
                                    egui::TextEdit::singleline(&mut modal.draft.rtsp_sub_url)
                                        .desired_width(290.0),
                                );
                                ui.end_row();

                                ui.label(RichText::new("RTSP Main-stream:").color(TEXT_SECONDARY));
                                ui.add(
                                    egui::TextEdit::singleline(&mut modal.draft.rtsp_main_url)
                                        .desired_width(290.0),
                                );
                                ui.end_row();
                            }
                        });

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if secondary_btn(ui, "Testar Conexão VNC", 156.0, 28.0).clicked() {
                            modal.test_output = Some((true, "Testando VNC...".to_string()));
                            actions.push(ConfigAction::TestPdvModalVnc {
                                host: modal.draft.vnc_host.clone(),
                                port: modal.draft.vnc_port,
                            });
                        }
                        if secondary_btn(ui, "Testar Câmera", 124.0, 28.0).clicked() {
                            modal.test_output = Some((true, "Testando câmera...".to_string()));
                            actions.push(ConfigAction::TestPdvModalCam {
                                pdv: modal.draft.clone(),
                            });
                        }
                    });

                    if let Some((ok, msg)) = &modal.test_output {
                        let (fg, bg, bd) = if *ok {
                            (
                                STATUS_ONLINE,
                                SUCCESS_SOFT,
                                STATUS_ONLINE.gamma_multiply(0.4),
                            )
                        } else {
                            (STATUS_OFFLINE, DANGER_BG, DANGER_BORDER)
                        };
                        ui.add_space(6.0);
                        Frame::none()
                            .fill(bg)
                            .stroke(Stroke::new(1.0_f32, bd))
                            .rounding(Rounding::same(8.0))
                            .inner_margin(Margin::symmetric(10.0, 6.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    draw_status_dot(ui, fg, 3.5);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(msg).color(TEXT_PRIMARY).size(12.0),
                                        )
                                        .wrap(),
                                    );
                                });
                            });
                    }
                });

            ui.add_space(8.0);
            draw_divider(ui);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if primary_btn(ui, "Salvar PDV", 118.0, 32.0).clicked() {
                        save = true;
                        keep_open = false;
                    }
                    if secondary_btn(ui, "Cancelar", 96.0, 32.0).clicked() {
                        keep_open = false;
                    }
                });
            });
        });

    if save {
        let next_idx = ui_state.draft.pdvs.len();
        let saved_pdv = normalize_pdv(modal.draft, next_idx);
        ui_state.pdv_status.remove(&saved_pdv.id);
        let (store_key, _, _) = get_pdv_store_info(&saved_pdv, &ui_state.draft.dvrs);
        ui_state.expanded_stores.insert(store_key);
        if let Some(eid) = modal.editing_id {
            if let Some(slot) = ui_state.draft.pdvs.iter_mut().find(|p| p.id == eid) {
                *slot = saved_pdv;
            }
        } else {
            ui_state.draft.pdvs.push(saved_pdv);
        }
        ui_state.reindex_pdvs();
    } else if keep_open {
        ui_state.pdv_modal = Some(modal);
    }
}

fn render_dvr_modal(ctx: &egui::Context, ui_state: &mut ConfigUiState) {
    let Some(mut modal) = ui_state.dvr_modal.take() else {
        return;
    };
    render_modal_backdrop(ctx, "dvr_modal_backdrop");

    let mut keep_open = true;
    let mut save = false;
    let title = if modal.editing_id.is_some() {
        format!("Editar {}", modal.draft.name)
    } else {
        "Novo DVR / NVR".to_string()
    };

    let max_body_h = (ctx.screen_rect().height() - 165.0).max(220.0);
    egui::Window::new(semibold_text(title, 15.0, TEXT_PRIMARY))
        .id(egui::Id::new("dvr_modal_window"))
        .collapsible(false)
        .auto_sized()
        .min_width(480.0)
        .max_width(540.0)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(modal_frame())
        .show(ctx, |ui| {
            ui.set_min_width(444.0);
            ScrollArea::vertical()
                .max_height(max_body_h)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    egui::Grid::new("dvr_modal_grid")
                        .num_columns(2)
                        .spacing([12.0, 7.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Nome do DVR:").color(TEXT_SECONDARY));
                            ui.add(
                                egui::TextEdit::singleline(&mut modal.draft.name)
                                    .desired_width(290.0),
                            );
                            ui.end_row();

                            ui.label(RichText::new("Padrão / Fabricante:").color(TEXT_SECONDARY));
                            let prev_preset = modal.draft.preset;
                            egui::ComboBox::from_id_salt("modal_dvr_preset")
                                .width(290.0)
                                .selected_text(match modal.draft.preset {
                                    DvrPreset::HikvisionSdk => "Hikvision SDK / iVMS-4200 (8000)",
                                    DvrPreset::Hikvision => "Hikvision RTSP (554)",
                                    DvrPreset::Intelbras => "Intelbras / Dahua (554)",
                                    DvrPreset::Custom => "Personalizado (Template RTSP)",
                                })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut modal.draft.preset,
                                        DvrPreset::HikvisionSdk,
                                        "Hikvision SDK / iVMS-4200 (8000)",
                                    );
                                    ui.selectable_value(
                                        &mut modal.draft.preset,
                                        DvrPreset::Hikvision,
                                        "Hikvision RTSP (554)",
                                    );
                                    ui.selectable_value(
                                        &mut modal.draft.preset,
                                        DvrPreset::Intelbras,
                                        "Intelbras / Dahua (554)",
                                    );
                                    ui.selectable_value(
                                        &mut modal.draft.preset,
                                        DvrPreset::Custom,
                                        "Personalizado (Template RTSP)",
                                    );
                                });
                            if prev_preset != modal.draft.preset {
                                if modal.draft.preset == DvrPreset::HikvisionSdk
                                    && modal.draft.port == 554
                                {
                                    modal.draft.port = 8000;
                                } else if modal.draft.preset != DvrPreset::HikvisionSdk
                                    && modal.draft.port == 8000
                                {
                                    modal.draft.port = 554;
                                }
                            }
                            ui.end_row();

                            ui.label(RichText::new("IP do DVR:").color(TEXT_SECONDARY));
                            ui.add(
                                egui::TextEdit::singleline(&mut modal.draft.ip)
                                    .desired_width(290.0),
                            );
                            ui.end_row();

                            ui.label(
                                RichText::new(if modal.draft.preset == DvrPreset::HikvisionSdk {
                                    "Porta SDK (8000):"
                                } else {
                                    "Porta RTSP (554):"
                                })
                                .color(TEXT_SECONDARY),
                            );
                            ui.add(egui::DragValue::new(&mut modal.draft.port).range(1..=65535));
                            ui.end_row();

                            ui.label(RichText::new("Usuário:").color(TEXT_SECONDARY));
                            ui.add(
                                egui::TextEdit::singleline(&mut modal.draft.user)
                                    .desired_width(290.0),
                            );
                            ui.end_row();

                            ui.label(RichText::new("Senha:").color(TEXT_SECONDARY));
                            ui.add(
                                egui::TextEdit::singleline(&mut modal.draft.pass)
                                    .password(true)
                                    .desired_width(290.0),
                            );
                            ui.end_row();

                            if modal.draft.preset == DvrPreset::Custom {
                                ui.label(RichText::new("Template Sub:").color(TEXT_SECONDARY));
                                ui.add(
                                    egui::TextEdit::singleline(
                                        &mut modal.draft.custom_sub_template,
                                    )
                                    .desired_width(290.0),
                                );
                                ui.end_row();
                                ui.label(RichText::new("Template Main:").color(TEXT_SECONDARY));
                                ui.add(
                                    egui::TextEdit::singleline(
                                        &mut modal.draft.custom_main_template,
                                    )
                                    .desired_width(290.0),
                                );
                                ui.end_row();
                            }
                        });
                });

            ui.add_space(10.0);
            draw_divider(ui);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if primary_btn(ui, "Salvar DVR", 118.0, 32.0).clicked() {
                        save = true;
                        keep_open = false;
                    }
                    if secondary_btn(ui, "Cancelar", 96.0, 32.0).clicked() {
                        keep_open = false;
                    }
                });
            });
        });

    if save {
        let idx = ui_state.draft.dvrs.len();
        let saved = normalize_dvr(modal.draft, idx);
        ui_state.dvr_channels_cache.remove(&saved.id);
        ui_state.dvr_status.remove(&saved.id);
        if let Some(eid) = modal.editing_id {
            if let Some(slot) = ui_state.draft.dvrs.iter_mut().find(|d| d.id == eid) {
                *slot = saved;
            }
        } else {
            ui_state.draft.dvrs.push(saved);
        }
    } else if keep_open {
        ui_state.dvr_modal = Some(modal);
    }
}

fn render_batch_modal(ctx: &egui::Context, ui_state: &mut ConfigUiState) {
    let Some(mut bm) = ui_state.batch_modal.take() else {
        return;
    };
    render_modal_backdrop(ctx, "batch_modal_backdrop");

    let mut keep_open = true;
    let mut generate = false;

    let max_body_h = (ctx.screen_rect().height() - 165.0).max(220.0);
    egui::Window::new(semibold_text("Gerar PDVs em Lote", 15.0, TEXT_PRIMARY))
        .id(egui::Id::new("batch_modal_window"))
        .collapsible(false)
        .auto_sized()
        .min_width(480.0)
        .max_width(540.0)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(modal_frame())
        .show(ctx, |ui| {
            ui.set_min_width(444.0);
            ScrollArea::vertical()
                .max_height(max_body_h)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    egui::Grid::new("batch_grid")
                        .num_columns(2)
                        .spacing([12.0, 7.0])
                        .show(ui, |ui| {
                            let known_stores = collect_known_stores(&ui_state.draft);
                            let prev_store = bm.store.clone();
                            ui.label(RichText::new("Loja:").color(TEXT_SECONDARY));
                            let s_lbl = if bm.store.trim().is_empty() {
                                "Sem loja (Outros)".to_string()
                            } else {
                                bm.store.clone()
                            };
                            egui::ComboBox::from_id_salt("batch_store")
                                .width(290.0)
                                .selected_text(s_lbl)
                                .show_ui(ui, |ui| {
                                    for (s_name, _) in &known_stores {
                                        ui.selectable_value(
                                            &mut bm.store,
                                            s_name.clone(),
                                            s_name,
                                        );
                                    }
                                    ui.selectable_value(
                                        &mut bm.store,
                                        String::new(),
                                        "Sem loja (Outros)",
                                    );
                                });
                            ui.end_row();
                            if bm.store != prev_store {
                                bm.prefix = if bm.store.trim().is_empty() {
                                    "PDV".to_string()
                                } else {
                                    format!("{} PDV", bm.store.trim())
                                };
                                let def_dvr = resolve_store_default_dvr(&ui_state.draft, &bm.store);
                                if !def_dvr.is_empty() {
                                    bm.dvr_id = def_dvr;
                                }
                            }

                            ui.label(RichText::new("Prefixo do nome:").color(TEXT_SECONDARY));
                            ui.add(
                                egui::TextEdit::singleline(&mut bm.prefix).desired_width(290.0),
                            );
                            ui.end_row();
                            ui.label(RichText::new("Número inicial:").color(TEXT_SECONDARY));
                            ui.add(egui::DragValue::new(&mut bm.start_num).range(1..=999));
                            ui.end_row();
                            ui.label(RichText::new("Quantidade:").color(TEXT_SECONDARY));
                            ui.add(egui::DragValue::new(&mut bm.count).range(1..=100));
                            ui.end_row();
                            ui.label(RichText::new("Distribuição:").color(TEXT_SECONDARY));
                            egui::ComboBox::from_id_salt("batch_dist")
                                .width(290.0)
                                .selected_text(match bm.dist.as_str() {
                                    "round-robin" => "Alternado (TV1, TV2, TV3...)",
                                    "auto" => "Automático (Pool Global)",
                                    _ => "Sequencial (6 por TV)",
                                })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut bm.dist,
                                        "block-6".to_string(),
                                        "Sequencial (6 por TV)",
                                    );
                                    ui.selectable_value(
                                        &mut bm.dist,
                                        "round-robin".to_string(),
                                        "Alternado (TV1, TV2, TV3...)",
                                    );
                                    ui.selectable_value(
                                        &mut bm.dist,
                                        "auto".to_string(),
                                        "Automático (Pool Global)",
                                    );
                                });
                            ui.end_row();
                            ui.label(RichText::new("IP inicial VNC:").color(TEXT_SECONDARY));
                            ui.add(
                                egui::TextEdit::singleline(&mut bm.vnc_ip).desired_width(290.0),
                            );
                            ui.end_row();
                            ui.label(RichText::new("Porta VNC:").color(TEXT_SECONDARY));
                            ui.add(egui::DragValue::new(&mut bm.vnc_port).range(1..=65535));
                            ui.end_row();
                            ui.label(RichText::new("Senha VNC:").color(TEXT_SECONDARY));
                            ui.add(
                                egui::TextEdit::singleline(&mut bm.vnc_pass)
                                    .password(true)
                                    .desired_width(290.0),
                            );
                            ui.end_row();
                            ui.label("");
                            ui.checkbox(&mut bm.inc_ip, "Incrementar último octeto (+1 por PDV)");
                            ui.end_row();
                            ui.label(RichText::new("DVR das Câmeras:").color(TEXT_SECONDARY));
                            let dvr_lbl = ui_state
                                .draft
                                .dvrs
                                .iter()
                                .find(|d| d.id == bm.dvr_id)
                                .map(|d| d.name.as_str())
                                .unwrap_or("Nenhum");
                            egui::ComboBox::from_id_salt("batch_dvr")
                                .width(290.0)
                                .selected_text(dvr_lbl)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut bm.dvr_id, String::new(), "Nenhum");
                                    for d in &ui_state.draft.dvrs {
                                        ui.selectable_value(&mut bm.dvr_id, d.id.clone(), &d.name);
                                    }
                                });
                            ui.end_row();
                            ui.label(RichText::new("Canal inicial:").color(TEXT_SECONDARY));
                            ui.add(egui::DragValue::new(&mut bm.start_ch).range(1..=256));
                            ui.end_row();
                            ui.label("");
                            ui.checkbox(&mut bm.replace, "Substituir lista atual de PDVs");
                            ui.end_row();
                        });
                });

            ui.add_space(10.0);
            draw_divider(ui);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if primary_btn(ui, "Gerar PDVs", 118.0, 32.0).clicked() {
                        generate = true;
                        keep_open = false;
                    }
                    if secondary_btn(ui, "Cancelar", 96.0, 32.0).clicked() {
                        keep_open = false;
                    }
                });
            });
        });

    if generate {
        let tv_count = ui_state.draft.general.tv_count.max(1);
        let per_tv = ui_state.draft.general.pdvs_per_tv.max(1);
        let ip_parts: Vec<&str> = bm.vnc_ip.trim().split('.').collect();
        let base_last = if ip_parts.len() == 4 {
            ip_parts[3].parse::<u32>().ok()
        } else {
            None
        };

        let mut created = Vec::with_capacity(bm.count as usize);
        for i in 0..bm.count {
            let num = bm.start_num + i;
            let tv_index = match bm.dist.as_str() {
                "auto" => TvAssignment::Auto,
                "round-robin" => TvAssignment::Index((i as usize) % tv_count),
                _ => TvAssignment::Index(((i as usize) / per_tv) % tv_count),
            };
            let vnc_host = if bm.inc_ip {
                if let Some(last) = base_last {
                    let next_last = (last + i).min(254);
                    format!("{}.{}.{}.{next_last}", ip_parts[0], ip_parts[1], ip_parts[2])
                } else {
                    bm.vnc_ip.trim().to_string()
                }
            } else {
                bm.vnc_ip.trim().to_string()
            };
            created.push(PdvConfig {
                id: make_id("pdv"),
                store: bm.store.trim().to_string(),
                name: format!("{} {num:02}", bm.prefix.trim()),
                tv_index,
                order: i as i64,
                enabled: true,
                vnc_host,
                vnc_port: bm.vnc_port,
                vnc_password: bm.vnc_pass.clone(),
                camera_mode: if bm.dvr_id.is_empty() {
                    CameraMode::None
                } else {
                    CameraMode::Dvr
                },
                dvr_id: bm.dvr_id.clone(),
                dvr_channel: (bm.start_ch + i).clamp(1, 256),
                rtsp_sub_url: String::new(),
                rtsp_main_url: String::new(),
            });
        }

        let count = created.len();
        if !bm.store.trim().is_empty() {
            ui_state.expanded_stores.insert(store_group_key(&bm.store));
        }
        if bm.replace {
            ui_state.draft.pdvs = created;
        } else {
            ui_state.draft.pdvs.extend(created);
        }
        ui_state.reindex_pdvs();
        ui_state.set_toast(
            format!("{count} PDVs gerados! Clique em \"Salvar e Aplicar nas TVs\" para ativar."),
            false,
        );
    } else if keep_open {
        ui_state.batch_modal = Some(bm);
    }
}

fn render_confirm_modals(ctx: &egui::Context, ui_state: &mut ConfigUiState) {
    if ui_state.confirm_clear_pdvs {
        render_modal_backdrop(ctx, "confirm_clear_backdrop");
        egui::Window::new(semibold_text("Limpar todos os PDVs", 15.0, TEXT_PRIMARY))
            .id(egui::Id::new("confirm_clear_window"))
            .collapsible(false)
            .auto_sized()
            .min_width(380.0)
            .max_width(420.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(modal_frame())
            .show(ctx, |ui| {
                ui.set_min_width(360.0);
                ui.label(
                    RichText::new("Deseja remover todos os PDVs da lista? Essa ação só será gravada ao salvar.")
                        .size(13.0)
                        .color(TEXT_SECONDARY),
                );
                ui.add_space(14.0);
                draw_divider(ui);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if danger_btn(ui, "Confirmar Exclusão", 148.0, 30.0).clicked() {
                            ui_state.draft.pdvs.clear();
                            ui_state.confirm_clear_pdvs = false;
                        }
                        if secondary_btn(ui, "Cancelar", 92.0, 30.0).clicked() {
                            ui_state.confirm_clear_pdvs = false;
                        }
                    });
                });
            });
    }

    if let Some((id, name)) = ui_state.confirm_delete_pdv.clone() {
        render_modal_backdrop(ctx, "confirm_del_pdv_backdrop");
        egui::Window::new(semibold_text("Excluir PDV", 15.0, TEXT_PRIMARY))
            .id(egui::Id::new("confirm_del_pdv_window"))
            .collapsible(false)
            .auto_sized()
            .min_width(380.0)
            .max_width(420.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(modal_frame())
            .show(ctx, |ui| {
                ui.set_min_width(360.0);
                ui.label(
                    RichText::new(format!("Deseja remover \"{name}\"?"))
                        .size(13.0)
                        .color(TEXT_SECONDARY),
                );
                ui.add_space(14.0);
                draw_divider(ui);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if danger_btn(ui, "Confirmar Exclusão", 148.0, 30.0).clicked() {
                            ui_state.draft.pdvs.retain(|p| p.id != id);
                            ui_state.reindex_pdvs();
                            ui_state.confirm_delete_pdv = None;
                        }
                        if secondary_btn(ui, "Cancelar", 92.0, 30.0).clicked() {
                            ui_state.confirm_delete_pdv = None;
                        }
                    });
                });
            });
    }

    if let Some((idx, name)) = ui_state.confirm_delete_dvr.clone() {
        render_modal_backdrop(ctx, "confirm_del_dvr_backdrop");
        egui::Window::new(semibold_text("Excluir DVR", 15.0, TEXT_PRIMARY))
            .id(egui::Id::new("confirm_del_dvr_window"))
            .collapsible(false)
            .auto_sized()
            .min_width(380.0)
            .max_width(420.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(modal_frame())
            .show(ctx, |ui| {
                ui.set_min_width(360.0);
                ui.label(
                    RichText::new(format!("Deseja remover \"{name}\"?"))
                        .size(13.0)
                        .color(TEXT_SECONDARY),
                );
                ui.add_space(14.0);
                draw_divider(ui);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if danger_btn(ui, "Confirmar Exclusão", 148.0, 30.0).clicked() {
                            if idx < ui_state.draft.dvrs.len() {
                                ui_state.draft.dvrs.remove(idx);
                            }
                            ui_state.confirm_delete_dvr = None;
                        }
                        if secondary_btn(ui, "Cancelar", 92.0, 30.0).clicked() {
                            ui_state.confirm_delete_dvr = None;
                        }
                    });
                });
            });
    }

    if let Some((store_key, store_name)) = ui_state.confirm_delete_store.clone() {
        render_modal_backdrop(ctx, "confirm_del_store_backdrop");
        egui::Window::new(semibold_text("Excluir Loja", 15.0, TEXT_PRIMARY))
            .id(egui::Id::new("confirm_del_store_window"))
            .collapsible(false)
            .auto_sized()
            .min_width(380.0)
            .max_width(420.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(modal_frame())
            .show(ctx, |ui| {
                ui.set_min_width(360.0);
                ui.label(
                    RichText::new(format!("Deseja remover a loja \"{store_name}\"?"))
                        .size(13.0)
                        .color(TEXT_SECONDARY),
                );
                ui.add_space(14.0);
                draw_divider(ui);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if danger_btn(ui, "Confirmar Exclusão", 148.0, 30.0).clicked() {
                            ui_state
                                .draft
                                .stores
                                .retain(|s| store_group_key(&s.name) != store_key);
                            ui_state.expanded_stores.remove(&store_key);
                            ui_state.confirm_delete_store = None;
                        }
                        if secondary_btn(ui, "Cancelar", 92.0, 30.0).clicked() {
                            ui_state.confirm_delete_store = None;
                        }
                    });
                });
            });
    }
}

fn format_tv_label(cfg: &AppConfig, tv_index: &TvAssignment) -> String {
    match tv_index {
        TvAssignment::Auto => "Auto".to_string(),
        TvAssignment::Index(i) => cfg
            .tvs
            .get(*i)
            .map(|t| t.label.clone())
            .unwrap_or_else(|| format!("TV {}", i + 1)),
    }
}

fn format_cam_summary(cfg: &AppConfig, pdv: &PdvConfig) -> String {
    match pdv.camera_mode {
        CameraMode::None => "Sem câmera".to_string(),
        CameraMode::Url => {
            if !pdv.rtsp_sub_url.is_empty() || !pdv.rtsp_main_url.is_empty() {
                "URL RTSP direta".to_string()
            } else {
                "URL não informada".to_string()
            }
        }
        CameraMode::Dvr => cfg
            .dvrs
            .iter()
            .find(|d| d.id == pdv.dvr_id)
            .map(|d| format!("{} • Canal {}", d.name, pdv.dvr_channel))
            .unwrap_or_else(|| format!("DVR não selecionado (Canal {})", pdv.dvr_channel)),
    }
}
