use std::sync::Arc;

use egui::{Align, Color32, Layout, RichText, Rounding, ScrollArea, Stroke, Vec2};

use crate::theme::{
    semibold_text, ACCENT, ACCENT_SOFT, ACCENT_STRONG, BG_ELEVATED, BG_INPUT, BG_SURFACE,
    BORDER_STRONG, BORDER_SUBTLE, STATUS_CONNECTING, STATUS_OFFLINE, STATUS_ONLINE, SUCCESS_SOFT,
    TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::updater::{DownloadProgress, ReleaseInfo, CURRENT_VERSION};

#[derive(Debug, Clone)]
pub enum UpdateUiState {
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Downloading {
        info: ReleaseInfo,
        progress: Arc<DownloadProgress>,
    },
    Applying,
    Error(String),
}

#[derive(Debug, Clone)]
pub enum UpdateAction {
    OpenModal,
    DismissBanner,
    CloseModal,
    StartDownload(ReleaseInfo),
    OpenReleasePage(String),
    CheckNow,
}

pub fn render_update_banner(ctx: &egui::Context, info: &ReleaseInfo) -> Option<UpdateAction> {
    let mut action = None;
    egui::TopBottomPanel::top("update_banner_panel")
        .exact_height(32.0)
        .frame(
            egui::Frame::none()
                .fill(Color32::from_rgb(0x0B, 0x25, 0x3A))
                .inner_margin(egui::Margin::symmetric(12.0, 4.0))
                .stroke(Stroke::new(1.0_f32, ACCENT_STRONG)),
        )
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (dr, _) = ui.allocate_exact_size(Vec2::splat(9.0), egui::Sense::hover());
                ui.painter()
                    .circle_filled(dr.center(), 4.0, ACCENT);
                ui.label(
                    RichText::new(format!(
                        "Nova atualização disponível: {} (atual: v{})",
                        info.tag_name, CURRENT_VERSION
                    ))
                    .size(12.0)
                    .strong()
                    .color(TEXT_PRIMARY),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Depois").size(11.5))
                                .fill(BG_ELEVATED)
                                .min_size(Vec2::new(64.0, 22.0)),
                        )
                        .clicked()
                    {
                        action = Some(UpdateAction::DismissBanner);
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Atualizar...")
                                    .size(11.5)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(ACCENT_STRONG)
                            .min_size(Vec2::new(92.0, 22.0)),
                        )
                        .clicked()
                    {
                        action = Some(UpdateAction::OpenModal);
                    }
                });
            });
        });
    action
}

pub fn render_update_modal(ctx: &egui::Context, state: &UpdateUiState) -> Vec<UpdateAction> {
    let mut actions = Vec::new();
    let mut open = true;

    egui::Area::new(egui::Id::new("monitorpdv_update_backdrop"))
        .fixed_pos(egui::Pos2::ZERO)
        .order(egui::Order::Middle)
        .interactable(false)
        .show(ctx, |ui| {
            let rect = ctx.screen_rect();
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(4, 6, 12, 160));
        });

    egui::Window::new(semibold_text("Atualização do MonitorPDV", 15.0, TEXT_PRIMARY))
        .id(egui::Id::new("monitorpdv_update_modal"))
        .open(&mut open)
        .collapsible(false)
        .auto_sized()
        .min_width(500.0)
        .max_width(560.0)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(
            egui::Frame::none()
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
                .rounding(Rounding::same(10.0))
                .inner_margin(egui::Margin::same(18.0)),
        )
        .show(ctx, |ui| match state {
            UpdateUiState::Idle => {
                ui.label(
                    RichText::new(format!("Versão instalada: v{CURRENT_VERSION}"))
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Verificar Atualizações")
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(ACCENT_STRONG),
                        )
                        .clicked()
                    {
                        actions.push(UpdateAction::CheckNow);
                    }
                    if ui.button("Fechar").clicked() {
                        actions.push(UpdateAction::CloseModal);
                    }
                });
            }
            UpdateUiState::Checking => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new("Verificando novas versões no GitHub...")
                            .color(TEXT_PRIMARY),
                    );
                });
            }
            UpdateUiState::UpToDate => {
                egui::Frame::none()
                    .fill(SUCCESS_SOFT)
                    .stroke(Stroke::new(1.0_f32, STATUS_ONLINE.gamma_multiply(0.5)))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(egui::Margin::symmetric(12.0, 9.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (dot_rect, _) =
                                ui.allocate_exact_size(Vec2::new(10.0, 10.0), egui::Sense::hover());
                            ui.painter().circle_filled(dot_rect.center(), 4.0, STATUS_ONLINE);
                            ui.label(
                                semibold_text(
                                    format!(
                                        "Você já está usando a versão mais recente (v{CURRENT_VERSION})."
                                    ),
                                    13.0,
                                    STATUS_ONLINE,
                                ),
                            );
                        });
                    });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button("Verificar Novamente").clicked() {
                        actions.push(UpdateAction::CheckNow);
                    }
                    if ui.button("Fechar").clicked() {
                        actions.push(UpdateAction::CloseModal);
                    }
                });
            }
            UpdateUiState::Available(info) => {
                ui.horizontal(|ui| {
                    ui.label(
                        semibold_text(
                            format!("Nova versão disponível: v{CURRENT_VERSION} → v{}", info.version),
                            15.5,
                            TEXT_PRIMARY,
                        ),
                    );
                    egui::Frame::none()
                        .fill(ACCENT_SOFT)
                        .stroke(Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.45)))
                        .rounding(Rounding::same(10.0))
                        .inner_margin(egui::Margin::symmetric(8.0, 2.0))
                        .show(ui, |ui| {
                            ui.label(semibold_text(&info.tag_name, 11.0, ACCENT));
                        });
                });
                ui.add_space(2.0);
                ui.label(
                    RichText::new(&info.title)
                        .size(12.5)
                        .color(TEXT_SECONDARY),
                );
                if info.asset_size > 0 {
                    let mb = info.asset_size as f64 / (1024.0 * 1024.0);
                    let sha_status = if info.expected_sha256.is_some() {
                        "SHA-256 verificado"
                    } else {
                        "sem hash SHA-256 nas notas"
                    };
                    ui.label(
                        RichText::new(format!("Pacote: {} ({mb:.2} MB • {sha_status})", info.asset_name))
                            .size(11.5)
                            .color(TEXT_SECONDARY),
                    );
                }
                ui.add_space(10.0);
                ui.label(semibold_text("Novidades da versão", 12.0, TEXT_PRIMARY));
                ui.add_space(4.0);
                egui::Frame::none()
                    .fill(BG_INPUT)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(egui::Margin::same(12.0))
                    .show(ui, |ui| {
                        ScrollArea::vertical()
                            .max_height(200.0)
                            .show(ui, |ui| {
                                let text = if info.notes.trim().is_empty() {
                                    "Sem notas de lançamento."
                                } else {
                                    info.notes.trim()
                                };
                                ui.label(RichText::new(text).size(12.0).color(TEXT_SECONDARY));
                            });
                    });
                ui.add_space(8.0);
                ui.label(
                    RichText::new(
                        "Sua pasta hiksdk\\ e suas configurações (config.json) serão preservadas.",
                    )
                    .size(11.5)
                    .color(STATUS_ONLINE),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Baixar e Instalar Agora")
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(ACCENT_STRONG)
                            .min_size(Vec2::new(175.0, 30.0)),
                        )
                        .clicked()
                    {
                        actions.push(UpdateAction::StartDownload(info.clone()));
                    }
                    if ui.button("Abrir no GitHub").clicked() {
                        actions.push(UpdateAction::OpenReleasePage(info.html_url.clone()));
                    }
                    if ui.button("Agora não").clicked() {
                        actions.push(UpdateAction::CloseModal);
                    }
                });
            }
            UpdateUiState::Downloading { info, progress } => {
                let (done, total) = progress.snapshot();
                let frac = progress.fraction();
                let done_mb = done as f64 / (1024.0 * 1024.0);
                let total_mb = total as f64 / (1024.0 * 1024.0);

                ui.label(
                    RichText::new(format!("Baixando {}...", info.tag_name))
                        .size(14.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(6.0);
                let text = if total > 0 {
                    format!("{done_mb:.2} MB / {total_mb:.2} MB ({:.0}%)", frac * 100.0)
                } else {
                    format!("{done_mb:.2} MB baixados...")
                };
                ui.add(
                    egui::ProgressBar::new(frac)
                        .show_percentage()
                        .animate(true)
                        .text(text),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Após o download, o pacote será verificado (SHA-256) e instalado automaticamente.",
                    )
                    .size(11.5)
                    .color(TEXT_SECONDARY),
                );
            }
            UpdateUiState::Applying => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new(
                            "Instalando atualização e reiniciando o MonitorPDV...",
                        )
                        .size(13.5)
                        .strong()
                        .color(STATUS_CONNECTING),
                    );
                });
            }
            UpdateUiState::Error(err) => {
                ui.label(
                    RichText::new("Erro na atualização")
                        .size(14.0)
                        .strong()
                        .color(STATUS_OFFLINE),
                );
                ui.add_space(4.0);
                ui.label(RichText::new(err).size(12.0).color(TEXT_SECONDARY));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new("Tentar Novamente").fill(ACCENT_STRONG),
                        )
                        .clicked()
                    {
                        actions.push(UpdateAction::CheckNow);
                    }
                    if ui.button("Abrir Releases").clicked() {
                        actions.push(UpdateAction::OpenReleasePage(format!(
                            "https://github.com/{}/releases/latest",
                            crate::updater::GITHUB_REPO
                        )));
                    }
                    if ui.button("Fechar").clicked() {
                        actions.push(UpdateAction::CloseModal);
                    }
                });
            }
        });

    if !open {
        actions.push(UpdateAction::CloseModal);
    }

    actions
}
