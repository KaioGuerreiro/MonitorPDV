use egui::{
    Align, Color32, FontId, Frame, Layout, Margin, Pos2, Rect, RichText, Rounding, Sense, Stroke,
    Vec2,
};
use monitor_core::{CameraFit, PdvConfig};

use crate::theme::{
    font_semibold, semibold_text, status_color, ACCENT, ACCENT_SOFT, ACCENT_STRONG, BG_CANVAS,
    BG_ELEVATED, BG_SIDEBAR, BG_SURFACE, BORDER_STRONG, BORDER_SUBTLE, DANGER_BG, DANGER_BORDER,
    STATUS_CONNECTING, STATUS_OFFLINE, STATUS_ONLINE, SUCCESS_SOFT, TEXT_PRIMARY, TEXT_SECONDARY,
    WARN_SOFT,
};
use crate::ui::tv_view::{draw_video_pane, PaneRenderData};

pub enum FocusAction {
    Close,
    ToggleControl,
    SaveSnapshot,
    Pointer { button_mask: u8, x: u16, y: u16 },
}

#[allow(clippy::too_many_arguments)]
pub fn render_focus_modal(
    ctx: &egui::Context,
    pdv: &PdvConfig,
    status_text: &str,
    view_only: bool,
    vnc: &PaneRenderData,
    cam: &PaneRenderData,
    vnc_frame_size: Option<(u32, u32)>,
    cam_fit: CameraFit,
    vnc_fill: bool,
) -> Vec<FocusAction> {
    let mut actions = Vec::new();

    egui::TopBottomPanel::top("focus_header")
        .exact_height(46.0)
        .frame(
            Frame::none()
                .fill(BG_SIDEBAR)
                .inner_margin(Margin::symmetric(14.0, 6.0))
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
        )
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;

                ui.label(semibold_text(&pdv.name, 15.5, TEXT_PRIMARY));
                Frame::none()
                    .fill(ACCENT_SOFT)
                    .stroke(Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.35)))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(Margin::symmetric(8.0, 2.0))
                    .show(ui, |ui| {
                        ui.label(semibold_text("VISÃO AMPLIADA", 10.0, ACCENT));
                    });

                header_status_pill(ui, "VNC", vnc.status.state_name(), vnc.status.message());
                header_status_pill(ui, "CAM", cam.status.state_name(), cam.status.message());

                if !status_text.trim().is_empty() {
                    Frame::none()
                        .fill(BG_SURFACE)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .rounding(Rounding::same(8.0))
                        .inner_margin(Margin::symmetric(8.0, 2.0))
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(status_text).size(11.5).color(TEXT_SECONDARY),
                                )
                                .truncate(),
                            );
                        });
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if ui
                        .add(
                            egui::Button::new(semibold_text("Fechar", 12.0, Color32::WHITE))
                                .fill(ACCENT_STRONG)
                                .stroke(Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.5)))
                                .rounding(Rounding::same(6.0))
                                .min_size(Vec2::new(88.0, 30.0)),
                        )
                        .clicked()
                    {
                        actions.push(FocusAction::Close);
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Capturar Foto")
                                    .size(12.0)
                                    .color(TEXT_PRIMARY),
                            )
                            .fill(BG_ELEVATED)
                            .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
                            .rounding(Rounding::same(6.0))
                            .min_size(Vec2::new(112.0, 30.0)),
                        )
                        .clicked()
                    {
                        actions.push(FocusAction::SaveSnapshot);
                    }
                    let (ctrl_lbl, ctrl_fill, ctrl_stroke, ctrl_fg) = if view_only {
                        (
                            "Somente Visualização",
                            BG_ELEVATED,
                            BORDER_STRONG,
                            TEXT_PRIMARY,
                        )
                    } else {
                        (
                            "● Controle Ativo",
                            Color32::from_rgb(0xB9, 0x1C, 0x1C),
                            STATUS_OFFLINE,
                            Color32::WHITE,
                        )
                    };
                    if ui
                        .add(
                            egui::Button::new(semibold_text(ctrl_lbl, 12.0, ctrl_fg))
                                .fill(ctrl_fill)
                                .stroke(Stroke::new(1.0_f32, ctrl_stroke))
                                .rounding(Rounding::same(6.0))
                                .min_size(Vec2::new(152.0, 30.0)),
                        )
                        .on_hover_text(if view_only {
                            "Clique para habilitar controle remoto de mouse e teclado"
                        } else {
                            "Clique para voltar ao modo somente visualização"
                        })
                        .clicked()
                    {
                        actions.push(FocusAction::ToggleControl);
                    }
                });
            });
        });

    egui::CentralPanel::default()
        .frame(Frame::none().fill(BG_CANVAS).inner_margin(Margin::same(8.0)))
        .show(ctx, |ui| {
            let avail = ui.available_rect_before_wrap();
            let gap = 8.0f32;
            let half_w = ((avail.width() - gap) * 0.5).max(80.0);
            let vnc_rect = Rect::from_min_size(avail.min, Vec2::new(half_w, avail.height()));
            let cam_rect = Rect::from_min_max(
                Pos2::new(avail.min.x + half_w + gap, avail.min.y),
                avail.max,
            );

            let vnc_fit = if vnc_fill {
                CameraFit::Fill
            } else {
                CameraFit::Contain
            };
            draw_video_pane(ui, vnc_rect, "TELA PDV (VNC)", vnc, vnc_fit);
            draw_video_pane(ui, cam_rect, "CÂMERA ALTA RES.", cam, cam_fit);

            // Crisp frame borders around both panes
            let cam_border = Stroke::new(1.0_f32, BORDER_SUBTLE);
            ui.painter()
                .rect_stroke(cam_rect, Rounding::same(8.0), cam_border);

            if !view_only {
                ui.painter().rect_stroke(
                    vnc_rect,
                    Rounding::same(8.0),
                    Stroke::new(2.0_f32, STATUS_OFFLINE),
                );
                let warn_text = "CONTROLE ATIVO — CUIDADO";
                let font = FontId::new(10.0, font_semibold());
                let galley = ui
                    .painter()
                    .layout_no_wrap(warn_text.to_string(), font, Color32::WHITE);
                let badge = Rect::from_min_size(
                    Pos2::new(vnc_rect.max.x - galley.size().x - 22.0, vnc_rect.min.y + 8.0),
                    Vec2::new(galley.size().x + 14.0, 20.0),
                );
                ui.painter()
                    .rect_filled(badge, Rounding::same(6.0), Color32::from_rgb(0xB9, 0x1C, 0x1C));
                ui.painter().rect_stroke(
                    badge,
                    Rounding::same(6.0),
                    Stroke::new(1.0_f32, STATUS_OFFLINE),
                );
                ui.painter().galley(
                    Pos2::new(badge.min.x + 7.0, badge.center().y - galley.size().y * 0.5),
                    galley,
                    Color32::WHITE,
                );
            } else {
                ui.painter()
                    .rect_stroke(vnc_rect, Rounding::same(8.0), Stroke::new(1.0_f32, BORDER_SUBTLE));
            }

            // Forward mouse pointer to VNC when interactive control is unlocked
            if !view_only {
                let resp = ui.interact(
                    vnc_rect,
                    egui::Id::new(("focus_vnc_interact", &pdv.id)),
                    Sense::click_and_drag(),
                );
                if let (Some(pos), Some((fw, fh))) = (
                    resp.hover_pos().or(resp.interact_pointer_pos()),
                    vnc_frame_size,
                ) {
                    if vnc_rect.contains(pos) && fw > 0 && fh > 0 {
                        let rx = ((pos.x - vnc_rect.min.x) / vnc_rect.width()).clamp(0.0, 1.0);
                        let ry = ((pos.y - vnc_rect.min.y) / vnc_rect.height()).clamp(0.0, 1.0);
                        let vx = (rx * (fw.saturating_sub(1) as f32)).round() as u16;
                        let vy = (ry * (fh.saturating_sub(1) as f32)).round() as u16;
                        let input = ui.input(|i| i.pointer.clone());
                        let mut mask = 0u8;
                        if input.primary_down() {
                            mask |= 1;
                        }
                        if input.middle_down() {
                            mask |= 2;
                        }
                        if input.secondary_down() {
                            mask |= 4;
                        }
                        if resp.changed() || resp.clicked() || resp.hovered() {
                            actions.push(FocusAction::Pointer {
                                button_mask: mask,
                                x: vx,
                                y: vy,
                            });
                        }
                    }
                }
            }
        });

    actions
}

fn header_status_pill(ui: &mut egui::Ui, label: &str, state: &str, tooltip: &str) {
    let dot_col = status_color(state);
    let (bg, bd) = match state {
        "online" => (SUCCESS_SOFT, STATUS_ONLINE.gamma_multiply(0.4)),
        "connecting" => (WARN_SOFT, STATUS_CONNECTING.gamma_multiply(0.4)),
        _ => (DANGER_BG, DANGER_BORDER),
    };
    let resp = Frame::none()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, bd))
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::symmetric(8.0, 2.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (dr, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                ui.painter().circle_filled(dr.center(), 3.0, dot_col);
                ui.label(semibold_text(label, 10.5, TEXT_PRIMARY));
            });
        })
        .response;
    resp.on_hover_text(format!("{label}: {tooltip}"));
}
