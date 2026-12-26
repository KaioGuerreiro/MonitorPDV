use egui::{Align, Color32, Layout, Rect, Rounding, Sense, Stroke, Vec2};
use monitor_core::{CameraFit, PdvConfig, VideoFrame};

use crate::theme::{
    ACCENT_STRONG, BG_CANVAS, BG_ELEVATED, BG_SURFACE, BORDER_SUBTLE, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::tv_view::{draw_video_pane, PaneRenderData};

pub enum FocusAction {
    Close,
    ToggleControl,
    SaveSnapshot,
    Pointer {
        button_mask: u8,
        x: u16,
        y: u16,
    },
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
        .exact_height(42.0)
        .frame(
            egui::Frame::none()
                .fill(BG_SURFACE)
                .inner_margin(egui::Margin::symmetric(12.0, 6.0))
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
        )
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(
                    egui::RichText::new(format!("{} — Visão Ampliada", pdv.name))
                        .size(15.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(status_text)
                        .size(12.0)
                        .color(TEXT_SECONDARY),
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Fechar (Esc)")
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(ACCENT_STRONG),
                        )
                        .clicked()
                    {
                        actions.push(FocusAction::Close);
                    }
                    if ui
                        .add(egui::Button::new("Capturar Foto").fill(BG_ELEVATED))
                        .clicked()
                    {
                        actions.push(FocusAction::SaveSnapshot);
                    }
                    let ctrl_lbl = if view_only {
                        "Somente Visualizacao"
                    } else {
                        "Controle Ativo (Cuidado!)"
                    };
                    let ctrl_fill = if view_only {
                        BG_ELEVATED
                    } else {
                        Color32::from_rgb(0x99, 0x1B, 0x1B)
                    };
                    if ui
                        .add(egui::Button::new(ctrl_lbl).fill(ctrl_fill))
                        .clicked()
                    {
                        actions.push(FocusAction::ToggleControl);
                    }
                });
            });
        });

    egui::CentralPanel::default()
        .frame(
            egui::Frame::none()
                .fill(BG_CANVAS)
                .inner_margin(egui::Margin::same(6.0)),
        )
        .show(ctx, |ui| {
            let avail = ui.available_rect_before_wrap();
            let gap = 6.0f32;
            let half_w = ((avail.width() - gap) * 0.5).max(80.0);
            let vnc_rect = Rect::from_min_size(avail.min, Vec2::new(half_w, avail.height()));
            let cam_rect = Rect::from_min_max(
                egui::pos2(avail.min.x + half_w + gap, avail.min.y),
                avail.max,
            );

            let vnc_fit = if vnc_fill {
                CameraFit::Fill
            } else {
                CameraFit::Contain
            };
            draw_video_pane(ui, vnc_rect, "TELA PDV (VNC)", vnc, vnc_fit);
            draw_video_pane(ui, cam_rect, "CÂMERA ALTA RES.", cam, cam_fit);

            // Forward mouse pointer to VNC when interactive control is unlocked
            if !view_only {
                let resp = ui.interact(
                    vnc_rect,
                    egui::Id::new(("focus_vnc_interact", &pdv.id)),
                    Sense::click_and_drag(),
                );
                if let (Some(pos), Some((fw, fh))) = (resp.hover_pos().or(resp.interact_pointer_pos()), vnc_frame_size) {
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

    let _ = Rounding::default();
    let _ = Option::<VideoFrame>::None;
    actions
}
