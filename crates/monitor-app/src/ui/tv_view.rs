use std::time::Instant;

use egui::{
    Align, Align2, Color32, FontId, Frame, Layout, Margin, Pos2, Rect, RichText, Rounding, Sense,
    Stroke, Ui, Vec2,
};
use monitor_core::{
    CameraFit, CameraMode, CardSplit, GridLayout, PdvConfig, StreamStatus, TvPublicState,
    VideoFrame,
};
use monitor_gpu::VideoPaintCallback;

use crate::theme::{
    font_semibold, semibold_text, status_color, ACCENT, ACCENT_SOFT, ACCENT_STRONG, BG_CANVAS,
    BG_ELEVATED, BG_PANE, BG_SIDEBAR, BG_SURFACE, BG_SURFACE_ALT, BORDER_STRONG, BORDER_SUBTLE,
    DANGER_BG, DANGER_BORDER, STATUS_CONNECTING, STATUS_OFFLINE, STATUS_ONLINE, SUCCESS_SOFT,
    TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY, WARN_SOFT,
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
        let total_cards = cards.len();
        let online_cards = cards
            .iter()
            .filter(|c| {
                c.vnc.status.is_online()
                    && (c.pdv.camera_mode == CameraMode::None || c.cam.status.is_online())
            })
            .count();

        egui::TopBottomPanel::bottom(format!("tv_bar_{}", state.tv_index))
            .exact_height(34.0)
            .frame(
                Frame::none()
                    .fill(BG_SIDEBAR)
                    .inner_margin(Margin::symmetric(10.0, 4.0))
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;

                    // TV Badge
                    Frame::none()
                        .fill(ACCENT_STRONG)
                        .stroke(Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.5)))
                        .rounding(Rounding::same(5.0))
                        .inner_margin(Margin::symmetric(8.0, 2.0))
                        .show(ui, |ui| {
                            ui.label(semibold_text(&state.tv_label, 11.5, Color32::WHITE));
                        });

                    // Live online counter pill
                    if total_cards > 0 {
                        let (dot_col, bg_col, bd_col) = if online_cards == total_cards {
                            (
                                STATUS_ONLINE,
                                SUCCESS_SOFT,
                                STATUS_ONLINE.gamma_multiply(0.4),
                            )
                        } else if online_cards > 0 {
                            (
                                STATUS_CONNECTING,
                                WARN_SOFT,
                                STATUS_CONNECTING.gamma_multiply(0.4),
                            )
                        } else {
                            (STATUS_OFFLINE, DANGER_BG, DANGER_BORDER)
                        };
                        Frame::none()
                            .fill(bg_col)
                            .stroke(Stroke::new(1.0_f32, bd_col))
                            .rounding(Rounding::same(10.0))
                            .inner_margin(Margin::symmetric(8.0, 2.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    let (dr, _) =
                                        ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                                    ui.painter().circle_filled(dr.center(), 3.0, dot_col);
                                    ui.label(semibold_text(
                                        format!("{online_cards}/{total_cards} OK"),
                                        10.5,
                                        dot_col,
                                    ));
                                });
                            });
                    }

                    // Range + Page info
                    let range_text = match state.pdvs.len() {
                        0 => "0 PDVs".to_string(),
                        1 => state.pdvs[0].name.clone(),
                        n => format!("{} — {}", state.pdvs[0].name, state.pdvs[n - 1].name),
                    };
                    let info_text = format!(
                        "{range_text}  •  Pág. {}/{}",
                        state.page_index + 1,
                        state.total_pages
                    );
                    ui.add(
                        egui::Label::new(RichText::new(info_text).size(11.5).color(TEXT_SECONDARY))
                            .truncate(),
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
                        ui.allocate_exact_size(Vec2::new(96.0, 5.0), Sense::hover());
                    ui.painter()
                        .rect_filled(bar_rect, Rounding::same(2.5), BG_ELEVATED);
                    let filled = Rect::from_min_size(
                        bar_rect.min,
                        Vec2::new((bar_rect.width() * pct).max(2.0), bar_rect.height()),
                    );
                    ui.painter()
                        .rect_filled(filled, Rounding::same(2.5), fill_col);

                    if state.total_pages <= 1 {
                        ui.label(RichText::new("Fixo").size(11.0).color(TEXT_MUTED));
                    } else if state.paused {
                        Frame::none()
                            .fill(WARN_SOFT)
                            .stroke(Stroke::new(1.0_f32, STATUS_CONNECTING.gamma_multiply(0.4)))
                            .rounding(Rounding::same(8.0))
                            .inner_margin(Margin::symmetric(6.0, 1.0))
                            .show(ui, |ui| {
                                ui.label(semibold_text(
                                    format!("PAUSADO ({}s)", state.remaining_sec),
                                    10.5,
                                    STATUS_CONNECTING,
                                ));
                            });
                    } else {
                        ui.label(
                            RichText::new(format!("{}s", state.remaining_sec))
                                .monospace()
                                .size(11.5)
                                .color(TEXT_SECONDARY),
                        );
                    }

                    // Right-side controls
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;

                        // Clock pill
                        Frame::none()
                            .fill(BG_SURFACE)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .rounding(Rounding::same(6.0))
                            .inner_margin(Margin::symmetric(8.0, 2.0))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(clock_text)
                                        .size(12.5)
                                        .monospace()
                                        .strong()
                                        .color(TEXT_PRIMARY),
                                );
                            });

                        ui.add_space(2.0);
                        let (div_r, _) =
                            ui.allocate_exact_size(Vec2::new(1.0, 16.0), Sense::hover());
                        ui.painter()
                            .rect_filled(div_r, Rounding::ZERO, BORDER_SUBTLE);
                        ui.add_space(2.0);

                        if bar_btn(ui, "Config (F2)", ACCENT_SOFT, ACCENT.gamma_multiply(0.4), TEXT_PRIMARY)
                            .clicked()
                        {
                            actions.push(TvAction::OpenConfig);
                        }
                        if bar_btn(ui, "Tela Cheia", BG_ELEVATED, BORDER_STRONG, TEXT_PRIMARY)
                            .on_hover_text("Alternar Tela Cheia (F11)")
                            .clicked()
                        {
                            actions.push(TvAction::ToggleFullscreen(state.tv_index));
                        }
                        let layout_lbl = if state.grid_layout == GridLayout::Grid3x2 {
                            "3×2"
                        } else {
                            "2×3"
                        };
                        if bar_btn(ui, layout_lbl, BG_ELEVATED, BORDER_STRONG, TEXT_PRIMARY)
                            .on_hover_text("Alternar grade 2×3 / 3×2")
                            .clicked()
                        {
                            actions.push(TvAction::ToggleLayout(state.tv_index));
                        }

                        if chevron_bar_btn(ui, false, "Próxima página (Seta Dir)").clicked() {
                            actions.push(TvAction::NextPage(state.tv_index));
                        }
                        let (pause_lbl, p_bg, p_bd, p_fg) = if state.paused {
                            (
                                "Retomar",
                                WARN_SOFT,
                                STATUS_CONNECTING.gamma_multiply(0.5),
                                STATUS_CONNECTING,
                            )
                        } else {
                            ("Pausar", BG_ELEVATED, BORDER_STRONG, TEXT_PRIMARY)
                        };
                        if bar_btn(ui, pause_lbl, p_bg, p_bd, p_fg)
                            .on_hover_text("Pausar/Retomar rotação (Espaço)")
                            .clicked()
                        {
                            actions.push(TvAction::TogglePause(state.tv_index));
                        }
                        if chevron_bar_btn(ui, true, "Página anterior (Seta Esq)").clicked() {
                            actions.push(TvAction::PrevPage(state.tv_index));
                        }
                    });
                });
            });
    }

    egui::CentralPanel::default()
        .frame(Frame::none().fill(BG_CANVAS).inner_margin(Margin::same(4.0)))
        .show(ctx, |ui| {
            if cards.is_empty() {
                ui.centered_and_justified(|ui| {
                    Frame::none()
                        .fill(BG_SURFACE)
                        .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
                        .rounding(Rounding::same(12.0))
                        .inner_margin(Margin::symmetric(32.0, 28.0))
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.label(semibold_text(
                                    "Nenhum PDV configurado para esta TV",
                                    17.0,
                                    TEXT_PRIMARY,
                                ));
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(
                                        "Cadastre os caixas (VNC + câmera Hikvision/Intelbras) nas Configurações para iniciar o monitoramento.",
                                    )
                                    .size(13.0)
                                    .color(TEXT_SECONDARY),
                                );
                                ui.add_space(16.0);
                                if ui
                                    .add(
                                        egui::Button::new(semibold_text(
                                            "Abrir Configurações (F2)",
                                            13.0,
                                            Color32::WHITE,
                                        ))
                                        .fill(ACCENT_STRONG)
                                        .stroke(Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.5)))
                                        .rounding(Rounding::same(6.0))
                                        .min_size(Vec2::new(220.0, 36.0)),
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
            let gap = 4.0f32;
            let cell_w =
                ((avail.width() - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(40.0);
            let cell_h =
                ((avail.height() - gap * (rows.saturating_sub(1) as f32)) / rows as f32).max(40.0);

            for idx in 0..target_slots {
                let c = idx % cols;
                let r = idx / cols;
                if r >= rows {
                    break;
                }
                let cell_rect = Rect::from_min_size(
                    Pos2::new(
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

fn bar_btn(
    ui: &mut Ui,
    label: &str,
    bg: Color32,
    border: Color32,
    fg: Color32,
) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = Vec2::new(8.0, 2.0);
        ui.add(
            egui::Button::new(semibold_text(label, 11.0, fg))
                .fill(bg)
                .stroke(Stroke::new(1.0_f32, border))
                .rounding(Rounding::same(5.0))
                .min_size(Vec2::new(26.0, 22.0)),
        )
    })
    .inner
}

fn chevron_bar_btn(ui: &mut Ui, left: bool, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(24.0, 22.0), Sense::click());
    let hovered = resp.hovered();
    let bg = if hovered {
        Color32::from_rgb(0x22, 0x2F, 0x45)
    } else {
        BG_ELEVATED
    };
    let bd = if hovered { ACCENT } else { BORDER_STRONG };
    let fg = if hovered { Color32::WHITE } else { TEXT_PRIMARY };
    ui.painter().rect_filled(rect, Rounding::same(5.0), bg);
    ui.painter()
        .rect_stroke(rect, Rounding::same(5.0), Stroke::new(1.0_f32, bd));
    let c = rect.center();
    let s = Stroke::new(1.6_f32, fg);
    if left {
        ui.painter()
            .line_segment([Pos2::new(c.x + 2.0, c.y - 4.0), Pos2::new(c.x - 2.0, c.y)], s);
        ui.painter()
            .line_segment([Pos2::new(c.x - 2.0, c.y), Pos2::new(c.x + 2.0, c.y + 4.0)], s);
    } else {
        ui.painter()
            .line_segment([Pos2::new(c.x - 2.0, c.y - 4.0), Pos2::new(c.x + 2.0, c.y)], s);
        ui.painter()
            .line_segment([Pos2::new(c.x + 2.0, c.y), Pos2::new(c.x - 2.0, c.y + 4.0)], s);
    }
    resp.on_hover_text(tip)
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
    painter.rect_filled(rect, Rounding::same(8.0), BG_SURFACE.gamma_multiply(0.35));
    painter.rect_stroke(
        rect,
        Rounding::same(8.0),
        Stroke::new(1.0_f32, BORDER_SUBTLE.gamma_multiply(0.6)),
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        "Slot disponível",
        FontId::proportional(11.5),
        TEXT_MUTED,
    );
}

fn draw_expand_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    let s = Stroke::new(1.4_f32, color);
    // Top-right corner arrow
    let tr = Pos2::new(center.x + 4.2, center.y - 4.2);
    painter.line_segment([Pos2::new(center.x + 1.0, center.y - 1.0), tr], s);
    painter.line_segment([Pos2::new(tr.x - 3.6, tr.y), tr], s);
    painter.line_segment([Pos2::new(tr.x, tr.y + 3.6), tr], s);
    // Bottom-left corner arrow
    let bl = Pos2::new(center.x - 4.2, center.y + 4.2);
    painter.line_segment([Pos2::new(center.x - 1.0, center.y + 1.0), bl], s);
    painter.line_segment([Pos2::new(bl.x + 3.6, bl.y), bl], s);
    painter.line_segment([Pos2::new(bl.x, bl.y - 3.6), bl], s);
}

fn draw_pdv_card(
    ui: &mut Ui,
    rect: Rect,
    card: &TvCardRenderData<'_>,
    state: &TvPublicState,
) -> Option<TvAction> {
    let mut action = None;
    let card_hovered = ui.rect_contains_pointer(rect);

    let vnc_state = card.vnc.status.state_name();
    let cam_configured = card.pdv.camera_mode != CameraMode::None;
    let cam_state = card.cam.status.state_name();

    let any_offline = vnc_state == "offline" || (cam_configured && cam_state == "offline");
    let any_connecting =
        vnc_state == "connecting" || (cam_configured && cam_state == "connecting");

    let accent_status_col = if any_offline {
        STATUS_OFFLINE
    } else if any_connecting {
        STATUS_CONNECTING
    } else {
        STATUS_ONLINE
    };

    let border_stroke = if card_hovered {
        Stroke::new(1.2_f32, ACCENT.gamma_multiply(0.75))
    } else if any_offline {
        Stroke::new(1.0_f32, STATUS_OFFLINE.gamma_multiply(0.5))
    } else {
        Stroke::new(1.0_f32, BORDER_SUBTLE)
    };

    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(8.0), BG_SURFACE);

    let header_h = 24.0f32;
    let header_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), header_h));
    painter.rect_filled(
        header_rect,
        Rounding {
            nw: 8.0,
            ne: 8.0,
            sw: 0.0,
            se: 0.0,
        },
        BG_SURFACE_ALT,
    );
    // Hairline bottom divider on header
    painter.line_segment(
        [
            Pos2::new(header_rect.min.x + 1.0, header_rect.max.y),
            Pos2::new(header_rect.max.x - 1.0, header_rect.max.y),
        ],
        Stroke::new(1.0_f32, BORDER_SUBTLE),
    );
    // Left 3px vertical status accent strip
    let strip = Rect::from_min_size(
        Pos2::new(header_rect.min.x + 1.0, header_rect.min.y + 5.0),
        Vec2::new(3.0, header_h - 10.0),
    );
    painter.rect_filled(strip, Rounding::same(1.5), accent_status_col);

    // Expand button on right side
    let expand_rect = Rect::from_min_size(
        Pos2::new(header_rect.max.x - 26.0, header_rect.min.y + 3.0),
        Vec2::new(22.0, header_h - 6.0),
    );
    let expand_resp = ui
        .interact(
            expand_rect,
            egui::Id::new(("expand", state.tv_index, &card.pdv.id)),
            Sense::click(),
        )
        .on_hover_text("Visão Ampliada (duplo clique)");
    if expand_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    painter.rect_filled(
        expand_rect,
        Rounding::same(4.0),
        if expand_resp.hovered() {
            ACCENT_STRONG
        } else {
            BG_SURFACE
        },
    );
    painter.rect_stroke(
        expand_rect,
        Rounding::same(4.0),
        Stroke::new(
            1.0_f32,
            if expand_resp.hovered() {
                ACCENT
            } else {
                BORDER_SUBTLE
            },
        ),
    );
    draw_expand_icon(
        painter,
        expand_rect.center(),
        if expand_resp.hovered() {
            Color32::WHITE
        } else {
            TEXT_SECONDARY
        },
    );
    if expand_resp.clicked() {
        action = Some(TvAction::OpenFocus(card.pdv.clone()));
    }

    // Status pills (CAM + VNC) with tooltips
    let cam_pill_rect = Rect::from_min_size(
        Pos2::new(expand_rect.min.x - 48.0, header_rect.center().y - 8.5),
        Vec2::new(44.0, 17.0),
    );
    let vnc_pill_rect = Rect::from_min_size(
        Pos2::new(cam_pill_rect.min.x - 48.0, header_rect.center().y - 8.5),
        Vec2::new(44.0, 17.0),
    );
    draw_status_pill(ui, cam_pill_rect, "CAM", cam_state, card.cam.status.message(), ("cam_tip", state.tv_index, &card.pdv.id));
    draw_status_pill(ui, vnc_pill_rect, "VNC", vnc_state, card.vnc.status.message(), ("vnc_tip", state.tv_index, &card.pdv.id));

    // Clipped PDV Title
    let title_clip = Rect::from_min_max(
        Pos2::new(header_rect.min.x + 10.0, header_rect.min.y),
        Pos2::new((vnc_pill_rect.min.x - 6.0).max(header_rect.min.x + 12.0), header_rect.max.y),
    );
    ui.painter().with_clip_rect(title_clip).text(
        Pos2::new(title_clip.min.x, header_rect.center().y),
        Align2::LEFT_CENTER,
        &card.pdv.name,
        FontId::new(11.5, font_semibold()),
        TEXT_PRIMARY,
    );

    // Content panes
    let body_rect = Rect::from_min_max(
        Pos2::new(rect.min.x + 3.0, header_rect.max.y + 3.0),
        Pos2::new(rect.max.x - 3.0, rect.max.y - 3.0),
    );
    let ratio = (state.vnc_ratio.clamp(20, 80) as f32) / 100.0;
    let pane_gap = 3.0f32;
    let (vnc_rect, cam_rect) = match state.card_split {
        CardSplit::Horizontal => {
            let split_w = (body_rect.width() - pane_gap) * ratio;
            (
                Rect::from_min_size(body_rect.min, Vec2::new(split_w, body_rect.height())),
                Rect::from_min_max(
                    Pos2::new(body_rect.min.x + split_w + pane_gap, body_rect.min.y),
                    body_rect.max,
                ),
            )
        }
        CardSplit::Vertical => {
            let split_h = (body_rect.height() - pane_gap) * ratio;
            (
                Rect::from_min_size(body_rect.min, Vec2::new(body_rect.width(), split_h)),
                Rect::from_min_max(
                    Pos2::new(body_rect.min.x, body_rect.min.y + split_h + pane_gap),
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
    draw_video_pane_ex(ui, vnc_rect, "TELA PDV", &card.vnc, vnc_fit, card_hovered);
    draw_video_pane_ex(
        ui,
        cam_rect,
        "CÂMERA",
        &card.cam,
        state.camera_fit,
        card_hovered,
    );

    // Outer card border painted last for crisp edges
    ui.painter()
        .rect_stroke(rect, Rounding::same(8.0), border_stroke);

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

fn draw_status_pill(
    ui: &mut Ui,
    rect: Rect,
    text: &str,
    state: &str,
    tooltip: &str,
    id_salt: (&str, usize, &str),
) {
    let dot_col = status_color(state);
    let (bg_col, bd_col) = match state {
        "online" => (SUCCESS_SOFT, STATUS_ONLINE.gamma_multiply(0.4)),
        "connecting" => (WARN_SOFT, STATUS_CONNECTING.gamma_multiply(0.4)),
        _ => (DANGER_BG, DANGER_BORDER),
    };
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(8.5), bg_col);
    painter.rect_stroke(rect, Rounding::same(8.5), Stroke::new(1.0_f32, bd_col));
    let dot_pos = Pos2::new(rect.min.x + 8.5, rect.center().y);
    painter.circle_filled(dot_pos, 4.6, dot_col.gamma_multiply(0.22));
    painter.circle_filled(dot_pos, 2.8, dot_col);
    painter.text(
        Pos2::new(rect.min.x + 14.5, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::new(9.5, font_semibold()),
        TEXT_PRIMARY,
    );
    ui.interact(rect, egui::Id::new(id_salt), Sense::hover())
        .on_hover_text(format!("{text}: {tooltip}"));
}

pub fn draw_video_pane(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    data: &PaneRenderData,
    fit: CameraFit,
) {
    draw_video_pane_ex(ui, rect, label, data, fit, true);
}

pub fn draw_video_pane_ex(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    data: &PaneRenderData,
    fit: CameraFit,
    show_label_when_online: bool,
) {
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(4.0), BG_PANE);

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

    let is_online = data.status.is_online();
    if show_label_when_online || !is_online {
        let lbl_font = FontId::new(9.0, font_semibold());
        let galley = painter.layout_no_wrap(label.to_string(), lbl_font, TEXT_PRIMARY);
        let lbl_rect = Rect::from_min_size(
            Pos2::new(rect.min.x + 5.0, rect.min.y + 5.0),
            Vec2::new(galley.size().x + 12.0, 16.0),
        );
        painter.rect_filled(
            lbl_rect,
            Rounding::same(4.0),
            Color32::from_rgba_unmultiplied(8, 11, 17, 200),
        );
        painter.rect_stroke(
            lbl_rect,
            Rounding::same(4.0),
            Stroke::new(1.0_f32, BORDER_STRONG.gamma_multiply(0.5)),
        );
        painter.galley(
            Pos2::new(
                lbl_rect.min.x + 6.0,
                lbl_rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            TEXT_PRIMARY,
        );
    }

    if !is_online {
        painter.rect_filled(
            rect,
            Rounding::same(4.0),
            Color32::from_rgba_unmultiplied(6, 9, 14, 195),
        );

        let st_name = data.status.state_name();
        let dot_col = status_color(st_name);
        let (heading, bd_col) = if st_name == "connecting" {
            ("Conectando...", STATUS_CONNECTING.gamma_multiply(0.45))
        } else {
            ("Sem sinal", STATUS_OFFLINE.gamma_multiply(0.45))
        };

        let box_w = (rect.width() - 18.0).clamp(90.0, 220.0);
        let box_h = if rect.height() >= 76.0 { 48.0 } else { 28.0 };
        let card_rect = Rect::from_center_size(rect.center(), Vec2::new(box_w, box_h));
        painter.rect_filled(
            card_rect,
            Rounding::same(8.0),
            BG_SURFACE.gamma_multiply(0.92),
        );
        painter.rect_stroke(card_rect, Rounding::same(8.0), Stroke::new(1.0_f32, bd_col));

        let clip = painter.with_clip_rect(card_rect.shrink(4.0));
        if box_h >= 40.0 {
            let title_y = card_rect.min.y + 16.0;
            let title_galley =
                clip.layout_no_wrap(heading.to_string(), FontId::new(11.5, font_semibold()), dot_col);
            let group_w = 11.0 + title_galley.size().x;
            let start_x = card_rect.center().x - group_w * 0.5;
            clip.circle_filled(Pos2::new(start_x + 3.5, title_y), 3.3, dot_col);
            clip.galley(
                Pos2::new(start_x + 11.0, title_y - title_galley.size().y * 0.5),
                title_galley,
                dot_col,
            );
            clip.text(
                Pos2::new(card_rect.center().x, card_rect.min.y + 33.0),
                Align2::CENTER_CENTER,
                data.status.message(),
                FontId::proportional(10.0),
                TEXT_SECONDARY,
            );
        } else {
            let title_galley =
                clip.layout_no_wrap(heading.to_string(), FontId::new(10.5, font_semibold()), dot_col);
            let group_w = 10.0 + title_galley.size().x;
            let start_x = card_rect.center().x - group_w * 0.5;
            clip.circle_filled(Pos2::new(start_x + 3.0, card_rect.center().y), 2.8, dot_col);
            clip.galley(
                Pos2::new(
                    start_x + 10.0,
                    card_rect.center().y - title_galley.size().y * 0.5,
                ),
                title_galley,
                dot_col,
            );
        }
    }
}
