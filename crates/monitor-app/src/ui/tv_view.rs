use std::time::Instant;

use egui::{
    Align, Align2, Color32, FontId, Layout, Rect, Rounding, Sense, Stroke, Ui, Vec2,
};
use monitor_core::{CameraFit, CardSplit, GridLayout, PdvConfig, StreamStatus, TvPublicState, VideoFrame};
use monitor_gpu::VideoPaintCallback;

use crate::theme::{
    status_color, ACCENT, ACCENT_STRONG, BG_CANVAS, BG_ELEVATED, BG_PANE, BG_SURFACE,
    BORDER_STRONG, BORDER_SUBTLE, STATUS_CONNECTING, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

pub enum TvAction {
    PrevPage(usize),
    NextPage(usize),
    TogglePause(usize),
    ToggleLayout(usize),
    ToggleFullscreen(usize),
    OpenConfig,
    OpenFocus(PdvConfig),
}

pub struct PaneRenderData {
    pub slot_id: String,
    pub frame: Option<VideoFrame>,
    pub has_content: bool,
    pub status: StreamStatus,
}

pub struct TvCardRenderData<'a> {
    pub pdv: &'a PdvConfig,
    pub vnc: PaneRenderData,
    pub cam: PaneRenderData,
}

pub fn render_tv_screen(
    ctx: &egui::Context,
    state: &TvPublicState,
    cards: &[TvCardRenderData<'_>],
    last_pointer_move: Instant,
    clock_text: &str,
) -> Vec<TvAction> {
    let mut actions = Vec::new();

    let show_bar = if state.auto_hide_bar {
        last_pointer_move.elapsed().as_secs_f32() < 3.0
    } else {
        true
    };

    if show_bar {
        egui::TopBottomPanel::bottom(format!("tv_bar_{}", state.tv_index))
            .exact_height(30.0)
            .frame(
                egui::Frame::none()
                    .fill(BG_SURFACE)
                    .inner_margin(egui::Margin::symmetric(8.0, 3.0))
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;

                    // TV Badge
                    egui::Frame::none()
                        .fill(ACCENT_STRONG)
                        .rounding(Rounding::same(4.0))
                        .inner_margin(egui::Margin::symmetric(7.0, 2.0))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(&state.tv_label)
                                    .size(11.5)
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                        });

                    // Range
                    let range_text = match state.pdvs.len() {
                        0 => "0 PDVs".to_string(),
                        1 => state.pdvs[0].name.clone(),
                        n => format!(
                            "{} — {} ({n})",
                            state.pdvs[0].name,
                            state.pdvs[n - 1].name
                        ),
                    };
                    ui.label(
                        egui::RichText::new(range_text)
                            .size(11.5)
                            .color(TEXT_SECONDARY),
                    );
                    ui.label(
                        egui::RichText::new(format!(
                            "Página {} / {}",
                            state.page_index + 1,
                            state.total_pages
                        ))
                        .size(11.5)
                        .color(TEXT_SECONDARY),
                    );

                    // Progress bar + countdown
                    let total_sec = state.total_sec.max(1) as f32;
                    let rem_sec = state.remaining_sec.min(state.total_sec) as f32;
                    let pct = if state.total_pages <= 1 {
                        1.0
                    } else {
                        (rem_sec / total_sec).clamp(0.0, 1.0)
                    };
                    let fill_col = if state.paused {
                        STATUS_CONNECTING
                    } else {
                        ACCENT
                    };
                    let (bar_rect, _) =
                        ui.allocate_exact_size(Vec2::new(110.0, 6.0), Sense::hover());
                    ui.painter()
                        .rect_filled(bar_rect, Rounding::same(3.0), BG_ELEVATED);
                    let filled = Rect::from_min_size(
                        bar_rect.min,
                        Vec2::new(bar_rect.width() * pct, bar_rect.height()),
                    );
                    ui.painter()
                        .rect_filled(filled, Rounding::same(3.0), fill_col);

                    let countdown = if state.total_pages <= 1 {
                        "Fixo (sem troca)".to_string()
                    } else if state.paused {
                        format!("PAUSADO ({}s)", state.remaining_sec)
                    } else {
                        format!("Próxima troca em {}s", state.remaining_sec)
                    };
                    ui.label(
                        egui::RichText::new(countdown)
                            .size(11.5)
                            .color(if state.paused {
                                STATUS_CONNECTING
                            } else {
                                TEXT_SECONDARY
                            }),
                    );

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(
                            egui::RichText::new(clock_text)
                                .size(12.0)
                                .monospace()
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.separator();

                        if small_bar_btn(ui, "Config (F2)").clicked() {
                            actions.push(TvAction::OpenConfig);
                        }
                        if small_bar_btn(ui, "Tela Cheia").on_hover_text("Tela Cheia (F11)").clicked() {
                            actions.push(TvAction::ToggleFullscreen(state.tv_index));
                        }
                        let layout_lbl = if state.grid_layout == GridLayout::Grid3x2 {
                            "3x2"
                        } else {
                            "2x3"
                        };
                        if small_bar_btn(ui, layout_lbl)
                            .on_hover_text("Alternar grade 2x3 / 3x2")
                            .clicked()
                        {
                            actions.push(TvAction::ToggleLayout(state.tv_index));
                        }
                        if small_bar_btn(ui, ">")
                            .on_hover_text("Próxima página (Seta Dir)")
                            .clicked()
                        {
                            actions.push(TvAction::NextPage(state.tv_index));
                        }
                        let pause_lbl = if state.paused { "Retomar" } else { "Pausar" };
                        if small_bar_btn(ui, pause_lbl)
                            .on_hover_text("Pausar/Retomar rotação (Espaço)")
                            .clicked()
                        {
                            actions.push(TvAction::TogglePause(state.tv_index));
                        }
                        if small_bar_btn(ui, "<")
                            .on_hover_text("Página anterior (Seta Esq)")
                            .clicked()
                        {
                            actions.push(TvAction::PrevPage(state.tv_index));
                        }
                    });
                });
            });
    }

    egui::CentralPanel::default()
        .frame(
            egui::Frame::none()
                .fill(BG_CANVAS)
                .inner_margin(egui::Margin::same(3.0)),
        )
        .show(ctx, |ui| {
            if cards.is_empty() {
                ui.centered_and_justified(|ui| {
                    egui::Frame::none()
                        .fill(BG_SURFACE)
                        .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
                        .rounding(Rounding::same(12.0))
                        .inner_margin(egui::Margin::same(28.0))
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.heading(
                                    egui::RichText::new("Nenhum PDV configurado para esta TV")
                                        .color(TEXT_PRIMARY),
                                );
                                ui.add_space(6.0);
                                ui.label(
                                    egui::RichText::new(
                                        "Cadastre os caixas (VNC + câmera Hikvision/Intelbras) nas Configurações para iniciar o monitoramento.",
                                    )
                                    .color(TEXT_SECONDARY),
                                );
                                ui.add_space(12.0);
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("Abrir Configurações (F2)")
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(ACCENT_STRONG)
                                        .min_size(Vec2::new(220.0, 34.0)),
                                    )
                                    .clicked()
                                {
                                    actions.push(TvAction::OpenConfig);
                                }
                            });
                        });
                });
                return;
            }

            let target_slots = state.pdvs_per_tv.max(1);
            let (cols, rows) = compute_grid_dims(target_slots, state.grid_layout);
            let avail = ui.available_rect_before_wrap();
            let gap = 3.0f32;
            let cell_w = ((avail.width() - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(40.0);
            let cell_h = ((avail.height() - gap * (rows.saturating_sub(1) as f32)) / rows as f32).max(40.0);

            for idx in 0..target_slots {
                let c = idx % cols;
                let r = idx / cols;
                if r >= rows {
                    break;
                }
                let cell_rect = Rect::from_min_size(
                    egui::pos2(
                        avail.min.x + c as f32 * (cell_w + gap),
                        avail.min.y + r as f32 * (cell_h + gap),
                    ),
                    Vec2::new(cell_w, cell_h),
                );
                if let Some(card) = cards.get(idx) {
                    if let Some(act) = draw_pdv_card(ui, cell_rect, card, state) {
                        actions.push(act);
                    }
                } else {
                    draw_empty_slot(ui, cell_rect);
                }
            }
        });

    actions
}

fn small_bar_btn(ui: &mut Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(egui::RichText::new(label).size(11.0).color(TEXT_PRIMARY))
            .fill(BG_ELEVATED)
            .min_size(Vec2::new(24.0, 20.0)),
    )
}

pub fn compute_grid_dims(target_slots: usize, layout: GridLayout) -> (usize, usize) {
    if target_slots == 6 {
        match layout {
            GridLayout::Grid3x2 => (3, 2),
            GridLayout::Grid2x3 => (2, 3),
        }
    } else if target_slots <= 2 {
        (target_slots.max(1), 1)
    } else if target_slots <= 4 {
        (2, 2)
    } else {
        let cols = (target_slots as f32).sqrt().ceil() as usize;
        let rows = target_slots.div_ceil(cols);
        (cols, rows)
    }
}

fn draw_empty_slot(ui: &mut Ui, rect: Rect) {
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(6.0), BG_SURFACE.gamma_multiply(0.4));
    painter.rect_stroke(rect, Rounding::same(6.0), Stroke::new(1.0_f32, BORDER_SUBTLE));
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        "Slot livre",
        FontId::proportional(11.0),
        TEXT_MUTED,
    );
}

fn draw_pdv_card(
    ui: &mut Ui,
    rect: Rect,
    card: &TvCardRenderData<'_>,
    state: &TvPublicState,
) -> Option<TvAction> {
    let mut action = None;
    let painter = ui.painter();

    painter.rect_filled(rect, Rounding::same(6.0), BG_SURFACE);
    painter.rect_stroke(rect, Rounding::same(6.0), Stroke::new(1.0_f32, BORDER_SUBTLE));

    let header_h = 22.0f32;
    let header_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), header_h));
    painter.rect_filled(header_rect, Rounding::same(4.0), BG_ELEVATED);

    // Title
    painter.text(
        egui::pos2(header_rect.min.x + 8.0, header_rect.center().y),
        Align2::LEFT_CENTER,
        &card.pdv.name,
        FontId::proportional(11.5),
        TEXT_PRIMARY,
    );

    // Status pills on right side of header
    let expand_rect = Rect::from_min_size(
        egui::pos2(header_rect.max.x - 24.0, header_rect.min.y + 2.0),
        Vec2::new(20.0, header_h - 4.0),
    );
    let expand_resp = ui.interact(
        expand_rect,
        egui::Id::new(("expand", state.tv_index, &card.pdv.id)),
        Sense::click(),
    );
    painter.rect_filled(
        expand_rect,
        Rounding::same(3.0),
        if expand_resp.hovered() {
            ACCENT_STRONG
        } else {
            BG_SURFACE
        },
    );
    painter.text(
        expand_rect.center(),
        Align2::CENTER_CENTER,
        "+",
        FontId::proportional(13.0),
        TEXT_PRIMARY,
    );
    if expand_resp.clicked() {
        action = Some(TvAction::OpenFocus(card.pdv.clone()));
    }

    draw_status_pill(
        painter,
        egui::pos2(expand_rect.min.x - 46.0, header_rect.center().y),
        "CAM",
        card.cam.status.state_name(),
    );
    draw_status_pill(
        painter,
        egui::pos2(expand_rect.min.x - 94.0, header_rect.center().y),
        "VNC",
        card.vnc.status.state_name(),
    );

    // Content panes
    let body_rect = Rect::from_min_max(
        egui::pos2(rect.min.x + 2.0, header_rect.max.y + 1.0),
        egui::pos2(rect.max.x - 2.0, rect.max.y - 2.0),
    );
    let ratio = (state.vnc_ratio.clamp(20, 80) as f32) / 100.0;
    let pane_gap = 2.0f32;
    let (vnc_rect, cam_rect) = match state.card_split {
        CardSplit::Horizontal => {
            let split_w = (body_rect.width() - pane_gap) * ratio;
            (
                Rect::from_min_size(body_rect.min, Vec2::new(split_w, body_rect.height())),
                Rect::from_min_max(
                    egui::pos2(body_rect.min.x + split_w + pane_gap, body_rect.min.y),
                    body_rect.max,
                ),
            )
        }
        CardSplit::Vertical => {
            let split_h = (body_rect.height() - pane_gap) * ratio;
            (
                Rect::from_min_size(body_rect.min, Vec2::new(body_rect.width(), split_h)),
                Rect::from_min_max(
                    egui::pos2(body_rect.min.x, body_rect.min.y + split_h + pane_gap),
                    body_rect.max,
                ),
            )
        }
    };

    let vnc_fit = if state.vnc_fill {
        CameraFit::Fill
    } else {
        CameraFit::Contain
    };
    draw_video_pane(ui, vnc_rect, "TELA PDV", &card.vnc, vnc_fit);
    draw_video_pane(ui, cam_rect, "CÂMERA", &card.cam, state.camera_fit);

    // Double-click anywhere on card opens Focus view
    let card_resp = ui.interact(
        body_rect,
        egui::Id::new(("card_dbl", state.tv_index, &card.pdv.id)),
        Sense::click(),
    );
    if card_resp.double_clicked() {
        action = Some(TvAction::OpenFocus(card.pdv.clone()));
    }

    action
}

fn draw_status_pill(painter: &egui::Painter, right_center: egui::Pos2, text: &str, state: &str) {
    let dot_col = status_color(state);
    let pill_w = 42.0f32;
    let pill_rect = Rect::from_min_size(
        egui::pos2(right_center.x, right_center.y - 8.0),
        Vec2::new(pill_w, 16.0),
    );
    painter.rect_filled(pill_rect, Rounding::same(8.0), BG_SURFACE);
    painter.circle_filled(egui::pos2(pill_rect.min.x + 8.0, pill_rect.center().y), 3.2, dot_col);
    painter.text(
        egui::pos2(pill_rect.min.x + 14.0, pill_rect.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(9.5),
        TEXT_SECONDARY,
    );
}

pub fn draw_video_pane(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    data: &PaneRenderData,
    fit: CameraFit,
) {
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(3.0), BG_PANE);

    if data.has_content || data.frame.is_some() {
        let cb = egui_wgpu::Callback::new_paint_callback(
            rect,
            VideoPaintCallback {
                slot_id: data.slot_id.clone(),
                frame: data.frame.clone(),
                fit,
                dst_width: rect.width(),
                dst_height: rect.height(),
            },
        );
        painter.add(cb);
    }

    // Small pane label badge
    let lbl_rect = Rect::from_min_size(
        egui::pos2(rect.min.x + 4.0, rect.min.y + 4.0),
        Vec2::new((label.len() as f32) * 5.8 + 10.0, 14.0),
    );
    painter.rect_filled(
        lbl_rect,
        Rounding::same(3.0),
        Color32::from_rgba_unmultiplied(8, 11, 17, 195),
    );
    painter.text(
        lbl_rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(8.8),
        TEXT_SECONDARY,
    );

    if !data.status.is_online() {
        painter.rect_filled(
            rect,
            Rounding::same(3.0),
            Color32::from_rgba_unmultiplied(5, 7, 11, 185),
        );
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            data.status.message(),
            FontId::proportional(11.0),
            TEXT_SECONDARY,
        );
    }
}
