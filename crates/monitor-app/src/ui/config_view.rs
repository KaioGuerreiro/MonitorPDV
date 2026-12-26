use std::collections::{BTreeSet, HashMap};

use egui::{Align, Color32, Layout, RichText, Rounding, ScrollArea, Stroke, Vec2};
use monitor_core::{
    get_pdv_store_info, make_id, normalize_dvr, normalize_pdv, AppConfig, CameraFit, CameraMode,
    CardSplit, DvrConfig, DvrPreset, GridLayout, HikChannelInfo, PdvConfig, RotationMode,
    TvAssignment, TvConfig,
};

use crate::platform::MonitorInfo;
use crate::theme::{
    ACCENT, ACCENT_STRONG, BG_CANVAS, BG_ELEVATED, BG_SURFACE, BORDER_SUBTLE,
    STATUS_CONNECTING, STATUS_OFFLINE, STATUS_ONLINE, TEXT_PRIMARY, TEXT_SECONDARY,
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
    TestPdv { pdv: PdvConfig },
    TestPdvModalVnc { host: String, port: u16 },
    TestPdvModalCam { pdv: PdvConfig },
    TestDvr { dvr: DvrConfig },
    LoadDvrChannels { dvr: DvrConfig, #[allow(dead_code)] force: bool },
}

#[derive(Debug, Clone)]
pub struct PdvModalState {
    pub editing_id: Option<String>,
    pub draft: PdvConfig,
    pub test_output: Option<(bool, String)>,
    pub last_loaded_dvr_id: String,
    pub channel_status: String,
}

#[derive(Debug, Clone)]
pub struct DvrModalState {
    pub editing_id: Option<String>,
    pub draft: DvrConfig,
}

#[derive(Debug, Clone)]
pub struct BatchModalState {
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
    pub pdv_modal: Option<PdvModalState>,
    pub dvr_modal: Option<DvrModalState>,
    pub batch_modal: Option<BatchModalState>,
    pub confirm_clear_pdvs: bool,
    pub confirm_delete_pdv: Option<(String, String)>,
    pub confirm_delete_dvr: Option<(usize, String)>,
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
            pdv_modal: None,
            dvr_modal: None,
            batch_modal: None,
            confirm_clear_pdvs: false,
            confirm_delete_pdv: None,
            confirm_delete_dvr: None,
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

    // Header
    egui::TopBottomPanel::top("cfg_header")
        .exact_height(60.0)
        .frame(
            egui::Frame::none()
                .fill(BG_SURFACE)
                .inner_margin(egui::Margin::symmetric(16.0, 10.0))
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
        )
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("MonitorPDV — Central de Configuração")
                            .size(18.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.label(
                        RichText::new(
                            "Gerencie PDVs (VNC + Câmeras Hikvision/Intelbras), TVs e tempo de alternância",
                        )
                        .size(12.0)
                        .color(TEXT_SECONDARY),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let badge = format!(
                        "{} PDVs • {} DVRs • {} TVs",
                        ui_state.draft.pdvs.len(),
                        ui_state.draft.dvrs.len(),
                        ui_state.draft.general.tv_count
                    );
                    ui.label(RichText::new(badge).size(12.5).color(ACCENT).strong());
                });
            });
        });

    // Tabs
    egui::TopBottomPanel::top("cfg_tabs")
        .exact_height(38.0)
        .frame(
            egui::Frame::none()
                .fill(BG_CANVAS)
                .inner_margin(egui::Margin::symmetric(16.0, 4.0))
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let tabs = [
                    (
                        ConfigTab::Pdvs,
                        format!("1. PDVs ({})", ui_state.draft.pdvs.len()),
                    ),
                    (
                        ConfigTab::Dvrs,
                        format!("2. DVRs / NVRs ({})", ui_state.draft.dvrs.len()),
                    ),
                    (ConfigTab::Tvs, "3. TVs e Rotação".to_string()),
                    (ConfigTab::Backup, "4. Importar / Backup".to_string()),
                ];
                for (tab, label) in tabs {
                    let selected = ui_state.active_tab == tab;
                    let btn = egui::Button::new(
                        RichText::new(label)
                            .strong()
                            .color(if selected { Color32::WHITE } else { TEXT_SECONDARY }),
                    )
                    .fill(if selected { ACCENT_STRONG } else { BG_ELEVATED })
                    .min_size(Vec2::new(130.0, 28.0));
                    if ui.add(btn).clicked() {
                        ui_state.active_tab = tab;
                    }
                }
            });
        });

    // Footer
    egui::TopBottomPanel::bottom("cfg_footer")
        .exact_height(50.0)
        .frame(
            egui::Frame::none()
                .fill(BG_SURFACE)
                .inner_margin(egui::Margin::symmetric(16.0, 8.0))
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
        )
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                if let Some((msg, is_err)) = &ui_state.toast {
                    let col = if *is_err {
                        STATUS_OFFLINE
                    } else {
                        STATUS_ONLINE
                    };
                    egui::Frame::none()
                        .fill(col.gamma_multiply(0.18))
                        .stroke(Stroke::new(1.0_f32, col))
                        .rounding(Rounding::same(6.0))
                        .inner_margin(egui::Margin::symmetric(10.0, 4.0))
                        .show(ui, |ui| {
                            ui.label(RichText::new(msg).size(12.0).color(TEXT_PRIMARY));
                        });
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Salvar e Aplicar nas TVs")
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(ACCENT_STRONG)
                            .min_size(Vec2::new(190.0, 32.0)),
                        )
                        .clicked()
                    {
                        actions.push(ConfigAction::SaveAndApply);
                    }
                    if ui
                        .add(
                            egui::Button::new("Reabrir Telas das TVs")
                                .fill(BG_ELEVATED)
                                .min_size(Vec2::new(170.0, 32.0)),
                        )
                        .clicked()
                    {
                        actions.push(ConfigAction::RelaunchTvs);
                    }
                });
            });
        });

    // Main content
    egui::CentralPanel::default()
        .frame(
            egui::Frame::none()
                .fill(BG_CANVAS)
                .inner_margin(egui::Margin::same(16.0)),
        )
        .show(ctx, |ui| {
            ScrollArea::vertical().show(ui, |ui| match ui_state.active_tab {
                ConfigTab::Pdvs => render_pdvs_tab(ui, ui_state, &mut actions),
                ConfigTab::Dvrs => render_dvrs_tab(ui, ui_state, &mut actions),
                ConfigTab::Tvs => render_tvs_tab(ui, ui_state, &mut actions),
                ConfigTab::Backup => render_backup_tab(ui, update_state, &mut actions),
            });
        });

    // Modals
    render_pdv_modal(ctx, ui_state, &mut actions);
    render_dvr_modal(ctx, ui_state);
    render_batch_modal(ctx, ui_state);
    render_confirm_modals(ctx, ui_state);

    actions
}

fn render_pdvs_tab(
    ui: &mut egui::Ui,
    ui_state: &mut ConfigUiState,
    actions: &mut Vec<ConfigAction>,
) {
    // Collect groups before rendering
    struct StoreGroup {
        key: String,
        label: String,
        dvr_id: String,
        pdv_indices: Vec<usize>,
    }
    let mut groups: Vec<StoreGroup> = Vec::new();
    let mut by_key: HashMap<String, usize> = HashMap::new();
    for (idx, pdv) in ui_state.draft.pdvs.iter().enumerate() {
        let (key, label, dvr_id) = get_pdv_store_info(pdv, &ui_state.draft.dvrs);
        if let Some(&g_idx) = by_key.get(&key) {
            groups[g_idx].pdv_indices.push(idx);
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

    ui.horizontal(|ui| {
        if ui
            .add(
                egui::Button::new(RichText::new("+ Novo PDV").strong().color(Color32::WHITE))
                    .fill(ACCENT_STRONG),
            )
            .clicked()
        {
            open_pdv_modal(ui_state, None, None, actions);
        }
        if ui.button("Gerar PDVs em Lote").clicked() {
            let mut bm = BatchModalState::default();
            bm.dvr_id = ui_state
                .draft
                .dvrs
                .first()
                .map(|d| d.id.clone())
                .unwrap_or_default();
            ui_state.batch_modal = Some(bm);
        }
        if !groups.is_empty() {
            let all_open = groups
                .iter()
                .all(|g| ui_state.expanded_stores.contains(&g.key));
            let lbl = if all_open {
                "Recolher todas"
            } else {
                "Expandir todas"
            };
            if ui.button(lbl).clicked() {
                if all_open {
                    ui_state.expanded_stores.clear();
                } else {
                    for g in &groups {
                        ui_state.expanded_stores.insert(g.key.clone());
                    }
                }
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add(
                    egui::Button::new("Limpar Todos")
                        .fill(Color32::from_rgb(0x45, 0x1A, 0x1A)),
                )
                .clicked()
                && !ui_state.draft.pdvs.is_empty()
            {
                ui_state.confirm_clear_pdvs = true;
            }
        });
    });
    ui.add_space(10.0);

    if groups.is_empty() {
        egui::Frame::none()
            .fill(BG_SURFACE)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(24.0))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(
                            "Nenhum PDV cadastrado. Clique em + Novo PDV ou Gerar PDVs em Lote.",
                        )
                        .color(TEXT_SECONDARY),
                    );
                });
            });
        return;
    }

    let mut swap_pdvs: Option<(usize, usize)> = None;
    let mut move_store: Option<(usize, isize)> = None;
    let group_count = groups.len();

    for (g_idx, group) in groups.iter().enumerate() {
        let is_open = ui_state.expanded_stores.contains(&group.key);
        let active_count = group
            .pdv_indices
            .iter()
            .filter(|&&i| ui_state.draft.pdvs[i].enabled)
            .count();

        egui::Frame::none()
            .fill(BG_SURFACE)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(8.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let arrow = if is_open { "v" } else { ">" };
                    if ui
                        .button(
                            RichText::new(format!("{arrow}  {}", group.label))
                                .strong()
                                .size(13.5)
                                .color(TEXT_PRIMARY),
                        )
                        .clicked()
                    {
                        if is_open {
                            ui_state.expanded_stores.remove(&group.key);
                        } else {
                            ui_state.expanded_stores.insert(group.key.clone());
                        }
                    }
                    ui.label(
                        RichText::new(format!(
                            "{} PDV(s) • {} ativo(s)",
                            group.pdv_indices.len(),
                            active_count
                        ))
                        .size(12.0)
                        .color(TEXT_SECONDARY),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if ui
                            .add_enabled(g_idx + 1 < group_count, egui::Button::new("v"))
                            .on_hover_text("Mover loja para baixo")
                            .clicked()
                        {
                            move_store = Some((g_idx, 1));
                        }
                        if ui
                            .add_enabled(g_idx > 0, egui::Button::new("^"))
                            .on_hover_text("Mover loja para cima")
                            .clicked()
                        {
                            move_store = Some((g_idx, -1));
                        }
                        if ui.button("+ PDV").clicked() {
                            ui_state.expanded_stores.insert(group.key.clone());
                            let tv_preset = ui_state.draft.pdvs[group.pdv_indices[0]]
                                .tv_index
                                .clone();
                            open_pdv_modal(
                                ui_state,
                                None,
                                Some((group.dvr_id.clone(), group.label.clone(), tv_preset)),
                                actions,
                            );
                        }
                    });
                });

                if is_open {
                    ui.separator();
                    let g_len = group.pdv_indices.len();
                    for (pos, &pdv_idx) in group.pdv_indices.iter().enumerate() {
                        let pdv_clone = ui_state.draft.pdvs[pdv_idx].clone();
                        let tv_lbl = format_tv_label(&ui_state.draft, &pdv_clone.tv_index);
                        let cam_sum = format_cam_summary(&ui_state.draft, &pdv_clone);
                        let vnc_str = if pdv_clone.vnc_host.is_empty() {
                            "—".to_string()
                        } else {
                            format!("{}:{}", pdv_clone.vnc_host, pdv_clone.vnc_port)
                        };

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if ui
                                .add_enabled(pos > 0, egui::Button::new("^"))
                                .on_hover_text("Mover PDV para cima")
                                .clicked()
                            {
                                swap_pdvs = Some((pdv_idx, group.pdv_indices[pos - 1]));
                            }
                            if ui
                                .add_enabled(pos + 1 < g_len, egui::Button::new("v"))
                                .on_hover_text("Mover PDV para baixo")
                                .clicked()
                            {
                                swap_pdvs = Some((pdv_idx, group.pdv_indices[pos + 1]));
                            }
                            ui.add_sized(
                                [180.0, 20.0],
                                egui::Label::new(
                                    RichText::new(&pdv_clone.name).strong().color(TEXT_PRIMARY),
                                )
                                .truncate(),
                            );
                            ui.add_sized(
                                [70.0, 20.0],
                                egui::Label::new(RichText::new(tv_lbl).color(TEXT_SECONDARY)),
                            );
                            ui.add_sized(
                                [140.0, 20.0],
                                egui::Label::new(RichText::new(vnc_str).color(TEXT_SECONDARY)),
                            );
                            ui.add_sized(
                                [200.0, 20.0],
                                egui::Label::new(RichText::new(cam_sum).color(TEXT_SECONDARY))
                                    .truncate(),
                            );
                            ui.checkbox(&mut ui_state.draft.pdvs[pdv_idx].enabled, "Ativo");

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                if ui
                                    .add(
                                        egui::Button::new("Excluir")
                                            .fill(Color32::from_rgb(0x45, 0x1A, 0x1A)),
                                    )
                                    .clicked()
                                {
                                    ui_state.confirm_delete_pdv =
                                        Some((pdv_clone.id.clone(), pdv_clone.name.clone()));
                                }
                                if ui.button("Editar").clicked() {
                                    open_pdv_modal(ui_state, Some(pdv_clone.clone()), None, actions);
                                }
                                if ui.button("Testar").clicked() {
                                    ui_state.set_toast(
                                        format!("Testando {}...", pdv_clone.name),
                                        false,
                                    );
                                    actions.push(ConfigAction::TestPdv { pdv: pdv_clone });
                                }
                            });
                        });
                    }
                }
            });
        ui.add_space(6.0);
    }

    if let Some((a, b)) = swap_pdvs {
        ui_state.draft.pdvs.swap(a, b);
        ui_state.reindex_pdvs();
    }

    if let Some((g_idx, delta)) = move_store {
        let target = (g_idx as isize + delta) as usize;
        let mut order: Vec<usize> = (0..groups.len()).collect();
        order.swap(g_idx, target);
        let mut rebuilt = Vec::with_capacity(ui_state.draft.pdvs.len());
        for oi in order {
            for &pi in &groups[oi].pdv_indices {
                rebuilt.push(ui_state.draft.pdvs[pi].clone());
            }
        }
        ui_state.draft.pdvs = rebuilt;
        ui_state.reindex_pdvs();
        ui_state.set_toast(
            "Ordem das lojas atualizada. Clique em \"Salvar e Aplicar nas TVs\" para confirmar.",
            false,
        );
    }
}

fn render_dvrs_tab(
    ui: &mut egui::Ui,
    ui_state: &mut ConfigUiState,
    actions: &mut Vec<ConfigAction>,
) {
    ui.horizontal(|ui| {
        if ui
            .add(
                egui::Button::new(
                    RichText::new("+ Novo DVR / NVR")
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(ACCENT_STRONG),
            )
            .clicked()
        {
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
        if ui.button("Importar do iVMS-4200 (.CSV)").clicked() {
            actions.push(ConfigAction::ImportIvmsCsv);
        }
    });
    ui.add_space(10.0);

    if ui_state.draft.dvrs.is_empty() {
        ui.label(
            RichText::new("Nenhum DVR/NVR cadastrado. Clique em + Novo DVR / NVR para cadastrar.")
                .color(TEXT_SECONDARY),
        );
        return;
    }

    let dvrs_snapshot = ui_state.draft.dvrs.clone();
    for (idx, dvr) in dvrs_snapshot.iter().enumerate() {
        egui::Frame::none()
            .fill(BG_SURFACE)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .rounding(Rounding::same(6.0))
            .inner_margin(egui::Margin::symmetric(12.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let preset_lbl = match dvr.preset {
                        DvrPreset::HikvisionSdk => "Hikvision SDK (iVMS)",
                        DvrPreset::Hikvision => "Hikvision RTSP",
                        DvrPreset::Intelbras => "Intelbras / Dahua",
                        DvrPreset::Custom => "Personalizado",
                    };
                    ui.add_sized(
                        [200.0, 20.0],
                        egui::Label::new(RichText::new(&dvr.name).strong().color(TEXT_PRIMARY)),
                    );
                    ui.add_sized(
                        [160.0, 20.0],
                        egui::Label::new(RichText::new(preset_lbl).color(TEXT_SECONDARY)),
                    );
                    ui.add_sized(
                        [170.0, 20.0],
                        egui::Label::new(
                            RichText::new(format!("{}:{}", dvr.ip, dvr.port)).color(TEXT_SECONDARY),
                        ),
                    );
                    ui.add_sized(
                        [100.0, 20.0],
                        egui::Label::new(RichText::new(&dvr.user).color(TEXT_SECONDARY)),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if ui
                            .add(
                                egui::Button::new("Excluir")
                                    .fill(Color32::from_rgb(0x45, 0x1A, 0x1A)),
                            )
                            .clicked()
                        {
                            ui_state.confirm_delete_dvr = Some((idx, dvr.name.clone()));
                        }
                        if ui.button("Editar").clicked() {
                            ui_state.dvr_modal = Some(DvrModalState {
                                editing_id: Some(dvr.id.clone()),
                                draft: dvr.clone(),
                            });
                        }
                        if ui.button("Testar DVR").clicked() {
                            ui_state.set_toast(
                                format!("Testando conexão com {} ({}:{})...", dvr.name, dvr.ip, dvr.port),
                                false,
                            );
                            actions.push(ConfigAction::TestDvr { dvr: dvr.clone() });
                        }
                    });
                });
            });
        ui.add_space(4.0);
    }
}

fn render_tvs_tab(
    ui: &mut egui::Ui,
    ui_state: &mut ConfigUiState,
    actions: &mut Vec<ConfigAction>,
) {
    let mut tv_count_changed = false;
    egui::Frame::none()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(14.0))
        .show(ui, |ui| {
            ui.heading(RichText::new("Parâmetros de Grade e Alternância Automática").size(15.0));
            ui.add_space(8.0);
            let g = &mut ui_state.draft.general;

            egui::Grid::new("general_grid")
                .num_columns(4)
                .spacing([14.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Quantidade de TVs:");
                    if ui
                        .add(egui::DragValue::new(&mut g.tv_count).range(1..=6))
                        .changed()
                    {
                        tv_count_changed = true;
                    }
                    ui.label("PDVs por TV (por página):");
                    ui.add(egui::DragValue::new(&mut g.pdvs_per_tv).range(1..=12));
                    ui.end_row();

                    ui.label("Tempo para alternar (seg):");
                    ui.add(egui::DragValue::new(&mut g.rotation_seconds).range(5..=3600));
                    ui.label("Ocultar mouse após (seg):");
                    ui.add(egui::DragValue::new(&mut g.hide_cursor_seconds).range(0..=300));
                    ui.end_row();

                    ui.label("Modo de rotação:");
                    egui::ComboBox::from_id_salt("rot_mode")
                        .selected_text(match g.rotation_mode {
                            RotationMode::PerTv => "Por TV",
                            RotationMode::Global => "Pool Global",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut g.rotation_mode, RotationMode::PerTv, "Por TV");
                            ui.selectable_value(
                                &mut g.rotation_mode,
                                RotationMode::Global,
                                "Pool Global",
                            );
                        });
                    ui.label("Grade por TV:");
                    egui::ComboBox::from_id_salt("grid_layout")
                        .selected_text(g.grid_layout.as_str())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut g.grid_layout, GridLayout::Grid2x3, "2×3");
                            ui.selectable_value(&mut g.grid_layout, GridLayout::Grid3x2, "3×2");
                        });
                    ui.end_row();

                    ui.label("Divisão do card:");
                    egui::ComboBox::from_id_salt("card_split")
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
                    ui.label("Proporção VNC (%):");
                    egui::ComboBox::from_id_salt("vnc_ratio")
                        .selected_text(format!("{}% VNC / {}% Câmera", g.vnc_ratio, 100 - g.vnc_ratio))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut g.vnc_ratio, 35, "35% VNC / 65% Câmera");
                            ui.selectable_value(&mut g.vnc_ratio, 50, "50% VNC / 50% Câmera");
                            ui.selectable_value(&mut g.vnc_ratio, 65, "65% VNC / 35% Câmera");
                        });
                    ui.end_row();

                    ui.label("Preenchimento da câmera:");
                    egui::ComboBox::from_id_salt("cam_fit")
                        .selected_text(match g.camera_fit {
                            CameraFit::Fill => "Preencher painel",
                            CameraFit::Cover => "Recortar (sem distorcer)",
                            CameraFit::Contain => "Manter proporção",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut g.camera_fit, CameraFit::Fill, "Preencher painel");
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

            ui.add_space(10.0);
            ui.checkbox(
                &mut g.keep_streams_alive,
                "Manter câmeras e VNC conectados entre trocas de página (troca instantânea)",
            );
            ui.checkbox(&mut g.vnc_fill, "Esticar tela VNC para preencher 100% do painel");
            ui.checkbox(&mut g.auto_hide_bar, "Ocultar barra inferior automaticamente na TV");
            ui.checkbox(&mut g.fullscreen, "Abrir em Tela Cheia nas TVs");
            ui.checkbox(
                &mut g.simulate_missing_tvs,
                "Simular TVs faltantes em janelas (modo teste)",
            );
            ui.checkbox(&mut g.force_rtsp_tcp, "Forçar transporte RTSP sobre TCP");
            ui.checkbox(&mut g.auto_start_windows, "Iniciar automaticamente com o Windows");
        });

    if tv_count_changed {
        ui_state.sync_tvs();
    }

    ui.add_space(12.0);
    egui::Frame::none()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(14.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading(RichText::new("Mapeamento de Monitores / TVs Conectados").size(15.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(egui::Button::new("Identificar Telas").fill(ACCENT_STRONG))
                        .clicked()
                    {
                        actions.push(ConfigAction::IdentifyDisplays);
                    }
                    if ui.button("Atualizar Monitores").clicked() {
                        actions.push(ConfigAction::RefreshDisplays);
                    }
                });
            });
            ui.add_space(6.0);
            let summary = if ui_state.displays.is_empty() {
                "Nenhum monitor detectado.".to_string()
            } else {
                let items: Vec<&str> = ui_state.displays.iter().map(|d| d.summary.as_str()).collect();
                format!("Detectados {} monitor(es): {}", items.len(), items.join(" | "))
            };
            ui.label(RichText::new(summary).size(12.0).color(TEXT_SECONDARY));
            ui.add_space(8.0);

            let displays = ui_state.displays.clone();
            let default_rot = ui_state.draft.general.rotation_seconds;
            for tv in &mut ui_state.draft.tvs {
                ui.horizontal(|ui| {
                    ui.add_sized([50.0, 22.0], egui::Label::new(RichText::new(format!("TV {}", tv.tv_index + 1)).strong()));
                    ui.add_sized([120.0, 22.0], egui::TextEdit::singleline(&mut tv.label));

                    let current_disp_lbl = tv
                        .display_id
                        .and_then(|id| displays.iter().find(|d| d.id == id))
                        .map(|d| d.summary.as_str())
                        .unwrap_or("Automático (esq -> dir)");
                    egui::ComboBox::from_id_salt(("tv_disp", tv.tv_index))
                        .selected_text(current_disp_lbl)
                        .width(240.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut tv.display_id, None, "Automático (esq -> dir)");
                            for d in &displays {
                                ui.selectable_value(&mut tv.display_id, Some(d.id), &d.summary);
                            }
                        });

                    let mut rot_str = tv.rotation_seconds.map(|v| v.to_string()).unwrap_or_default();
                    if ui
                        .add_sized(
                            [90.0, 22.0],
                            egui::TextEdit::singleline(&mut rot_str)
                                .hint_text(format!("Padrão ({default_rot}s)")),
                        )
                        .changed()
                    {
                        tv.rotation_seconds = rot_str.trim().parse::<u32>().ok().map(|v| v.clamp(5, 3600));
                    }

                    egui::ComboBox::from_id_salt(("tv_grid", tv.tv_index))
                        .selected_text(match tv.grid_layout {
                            None => "Padrão geral",
                            Some(GridLayout::Grid2x3) => "2×3",
                            Some(GridLayout::Grid3x2) => "3×2",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut tv.grid_layout, None, "Padrão geral");
                            ui.selectable_value(&mut tv.grid_layout, Some(GridLayout::Grid2x3), "2×3");
                            ui.selectable_value(&mut tv.grid_layout, Some(GridLayout::Grid3x2), "3×2");
                        });
                });
            }
        });
}

fn render_backup_tab(
    ui: &mut egui::Ui,
    update_state: &UpdateUiState,
    actions: &mut Vec<ConfigAction>,
) {
    egui::Frame::none()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(14.0))
        .show(ui, |ui| {
            ui.heading(RichText::new("Atualizações (GitHub Releases)").size(15.0));
            ui.label(
                RichText::new(format!("Versão instalada: v{CURRENT_VERSION}"))
                    .size(12.5)
                    .color(TEXT_SECONDARY),
            );
            ui.add_space(4.0);
            let (status_msg, status_col, busy) = match update_state {
                UpdateUiState::Idle => (
                    "Verificação automática ativa (a cada 6 horas).".to_string(),
                    TEXT_SECONDARY,
                    false,
                ),
                UpdateUiState::Checking => (
                    "Verificando novas versões no GitHub...".to_string(),
                    ACCENT,
                    true,
                ),
                UpdateUiState::UpToDate => (
                    "[OK] Você já está na versão mais recente.".to_string(),
                    STATUS_ONLINE,
                    false,
                ),
                UpdateUiState::Available(info) => (
                    format!("[!] Nova versão disponível: {}", info.tag_name),
                    ACCENT,
                    false,
                ),
                UpdateUiState::Downloading { info, progress } => {
                    let pct = (progress.fraction() * 100.0).round();
                    (
                        format!("Baixando {} ({pct:.0}%)...", info.tag_name),
                        STATUS_CONNECTING,
                        true,
                    )
                }
                UpdateUiState::Applying => (
                    "Aplicando atualização e reiniciando...".to_string(),
                    STATUS_CONNECTING,
                    true,
                ),
                UpdateUiState::Error(err) => (
                    format!("Erro ao verificar: {err}"),
                    STATUS_OFFLINE,
                    false,
                ),
            };
            ui.label(RichText::new(status_msg).size(12.0).color(status_col));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new("Verificar Atualizações").fill(BG_ELEVATED),
                    )
                    .clicked()
                {
                    actions.push(ConfigAction::CheckUpdates);
                }
                if let UpdateUiState::Available(info) = update_state {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("Baixar e Instalar ({})", info.tag_name))
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(ACCENT_STRONG),
                        )
                        .clicked()
                    {
                        actions.push(ConfigAction::OpenUpdateModal);
                    }
                }
            });
        });

    ui.add_space(10.0);
    egui::Frame::none()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(14.0))
        .show(ui, |ui| {
            ui.heading(RichText::new("Backup Completo da Configuração (.JSON)").size(15.0));
            ui.label(
                RichText::new(
                    "Salve ou restaure toda a configuração de DVRs, PDVs e TVs (mesmo formato da versão Electron).",
                )
                .color(TEXT_SECONDARY),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .add(egui::Button::new("Exportar JSON").fill(ACCENT_STRONG))
                    .clicked()
                {
                    actions.push(ConfigAction::ExportJson);
                }
                if ui.button("Importar JSON").clicked() {
                    actions.push(ConfigAction::ImportJson);
                }
            });
        });

    ui.add_space(10.0);
    egui::Frame::none()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(14.0))
        .show(ui, |ui| {
            ui.heading(RichText::new("Importar DVRs do iVMS-4200 (.CSV)").size(15.0));
            ui.label(
                RichText::new(
                    "Importa dispositivos CSV do iVMS-4200 diretamente no modo Hikvision SDK (porta 8000 / NAT).",
                )
                .color(TEXT_SECONDARY),
            );
            ui.add_space(8.0);
            if ui.button("Importar CSV do iVMS-4200").clicked() {
                actions.push(ConfigAction::ImportIvmsCsv);
            }
        });

    ui.add_space(10.0);
    egui::Frame::none()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(14.0))
        .show(ui, |ui| {
            ui.heading(RichText::new("Planilha de PDVs em Massa (.CSV)").size(15.0));
            ui.label(
                RichText::new(
                    "Formato CSV separado por ponto-e-vírgula (;): nome;tv;vnc_host;vnc_port;vnc_password;camera_modo;dvr_nome;canal;rtsp_sub;rtsp_main;ativo",
                )
                .color(TEXT_SECONDARY),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Exportar CSV").clicked() {
                    actions.push(ConfigAction::ExportCsv);
                }
                if ui.button("Importar CSV (substitui lista)").clicked() {
                    actions.push(ConfigAction::ImportCsv);
                }
            });
        });
}

fn open_pdv_modal(
    ui_state: &mut ConfigUiState,
    pdv: Option<PdvConfig>,
    preset: Option<(String, String, TvAssignment)>,
    actions: &mut Vec<ConfigAction>,
) {
    let editing_id = pdv.as_ref().map(|p| p.id.clone());
    let draft = if let Some(p) = pdv {
        p
    } else {
        let next_num = ui_state.draft.pdvs.len() + 1;
        let (dvr_id, name, tv_index) = if let Some((did, store, tv)) = preset {
            (did, format!("{store} PDV {next_num:02}"), tv)
        } else {
            (
                ui_state
                    .draft
                    .dvrs
                    .first()
                    .map(|d| d.id.clone())
                    .unwrap_or_default(),
                format!("PDV {next_num:02}"),
                TvAssignment::Index(0),
            )
        };
        PdvConfig {
            id: make_id("pdv"),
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
    if draft.camera_mode == CameraMode::Dvr && !dvr_id.is_empty() && !ui_state.dvr_channels_cache.contains_key(&dvr_id) {
        if let Some(dvr) = ui_state.draft.dvrs.iter().find(|d| d.id == dvr_id).cloned() {
            actions.push(ConfigAction::LoadDvrChannels { dvr, force: false });
        }
    }

    ui_state.pdv_modal = Some(PdvModalState {
        editing_id,
        draft,
        test_output: None,
        last_loaded_dvr_id: dvr_id,
        channel_status: String::new(),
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
    let mut keep_open = true;
    let mut save = false;
    let title = if modal.editing_id.is_some() {
        format!("Editar {}", modal.draft.name)
    } else {
        "Novo PDV".to_string()
    };

    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .default_width(540.0)
        .show(ctx, |ui| {
            egui::Grid::new("pdv_modal_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Nome do PDV:");
                    ui.text_edit_singleline(&mut modal.draft.name);
                    ui.end_row();

                    ui.label("TV de Exibição:");
                    let tv_lbl = format_tv_label(&ui_state.draft, &modal.draft.tv_index);
                    egui::ComboBox::from_id_salt("modal_pdv_tv")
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
                    ui.end_row();

                    ui.label("IP / Host do VNC:");
                    ui.text_edit_singleline(&mut modal.draft.vnc_host);
                    ui.end_row();

                    ui.label("Porta VNC:");
                    ui.add(egui::DragValue::new(&mut modal.draft.vnc_port).range(1..=65535));
                    ui.end_row();

                    ui.label("Senha VNC:");
                    ui.add(egui::TextEdit::singleline(&mut modal.draft.vnc_password).password(true));
                    ui.end_row();

                    ui.label("Ativo na rotação:");
                    ui.checkbox(&mut modal.draft.enabled, "PDV ativo");
                    ui.end_row();

                    ui.label("Origem da Câmera:");
                    egui::ComboBox::from_id_salt("modal_pdv_cam_mode")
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
                        ui.label("DVR / NVR:");
                        let dvr_lbl = ui_state
                            .draft
                            .dvrs
                            .iter()
                            .find(|d| d.id == modal.draft.dvr_id)
                            .map(|d| format!("{} ({})", d.name, d.ip))
                            .unwrap_or_else(|| "Selecione o DVR...".to_string());
                        egui::ComboBox::from_id_salt("modal_pdv_dvr")
                            .selected_text(dvr_lbl)
                            .width(280.0)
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
                                actions.push(ConfigAction::LoadDvrChannels { dvr, force: false });
                            }
                        }

                        ui.label("Canal / Câmera:");
                        ui.horizontal(|ui| {
                            let cached = ui_state.dvr_channels_cache.get(&modal.draft.dvr_id);
                            let ch_lbl = cached
                                .and_then(|(list, _)| list.iter().find(|c| c.id == modal.draft.dvr_channel))
                                .map(|c| format!("Canal {:02} — {}", c.id, c.name))
                                .unwrap_or_else(|| format!("Canal {:02}", modal.draft.dvr_channel));
                            egui::ComboBox::from_id_salt("modal_pdv_ch")
                                .selected_text(ch_lbl)
                                .width(230.0)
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
                            if ui.button("Atualizar").clicked() {
                                if let Some(dvr) = ui_state
                                    .draft
                                    .dvrs
                                    .iter()
                                    .find(|d| d.id == modal.draft.dvr_id)
                                    .cloned()
                                {
                                    ui_state.dvr_channels_cache.remove(&dvr.id);
                                    actions.push(ConfigAction::LoadDvrChannels { dvr, force: true });
                                }
                            }
                        });
                        ui.end_row();
                        if !modal.channel_status.is_empty() {
                            ui.label("");
                            ui.label(RichText::new(&modal.channel_status).size(11.0).color(TEXT_SECONDARY));
                            ui.end_row();
                        }
                    } else if modal.draft.camera_mode == CameraMode::Url {
                        ui.label("RTSP Sub-stream:");
                        ui.text_edit_singleline(&mut modal.draft.rtsp_sub_url);
                        ui.end_row();

                        ui.label("RTSP Main-stream:");
                        ui.text_edit_singleline(&mut modal.draft.rtsp_main_url);
                        ui.end_row();
                    }
                });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Testar Conexão VNC").clicked() {
                    modal.test_output = Some((true, "Testando VNC...".to_string()));
                    actions.push(ConfigAction::TestPdvModalVnc {
                        host: modal.draft.vnc_host.clone(),
                        port: modal.draft.vnc_port,
                    });
                }
                if ui.button("Testar Câmera").clicked() {
                    modal.test_output = Some((true, "Testando câmera...".to_string()));
                    actions.push(ConfigAction::TestPdvModalCam {
                        pdv: modal.draft.clone(),
                    });
                }
            });

            if let Some((ok, msg)) = &modal.test_output {
                let col = if *ok { STATUS_ONLINE } else { STATUS_OFFLINE };
                ui.add_space(6.0);
                ui.label(RichText::new(msg).color(col).size(12.0));
            }

            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Salvar PDV").strong().color(Color32::WHITE),
                        )
                        .fill(ACCENT_STRONG),
                    )
                    .clicked()
                {
                    save = true;
                    keep_open = false;
                }
                if ui.button("Cancelar").clicked() {
                    keep_open = false;
                }
            });
        });

    if save {
        let next_idx = ui_state.draft.pdvs.len();
        let saved_pdv = normalize_pdv(modal.draft, next_idx);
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
    let mut keep_open = true;
    let mut save = false;
    let title = if modal.editing_id.is_some() {
        format!("Editar {}", modal.draft.name)
    } else {
        "Novo DVR / NVR".to_string()
    };

    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .default_width(480.0)
        .show(ctx, |ui| {
            egui::Grid::new("dvr_modal_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Nome do DVR:");
                    ui.text_edit_singleline(&mut modal.draft.name);
                    ui.end_row();

                    ui.label("Padrão / Fabricante:");
                    let prev_preset = modal.draft.preset;
                    egui::ComboBox::from_id_salt("modal_dvr_preset")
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
                        if modal.draft.preset == DvrPreset::HikvisionSdk && modal.draft.port == 554 {
                            modal.draft.port = 8000;
                        } else if modal.draft.preset != DvrPreset::HikvisionSdk && modal.draft.port == 8000 {
                            modal.draft.port = 554;
                        }
                    }
                    ui.end_row();

                    ui.label("IP do DVR:");
                    ui.text_edit_singleline(&mut modal.draft.ip);
                    ui.end_row();

                    ui.label(if modal.draft.preset == DvrPreset::HikvisionSdk {
                        "Porta SDK (8000):"
                    } else {
                        "Porta RTSP (554):"
                    });
                    ui.add(egui::DragValue::new(&mut modal.draft.port).range(1..=65535));
                    ui.end_row();

                    ui.label("Usuário:");
                    ui.text_edit_singleline(&mut modal.draft.user);
                    ui.end_row();

                    ui.label("Senha:");
                    ui.add(egui::TextEdit::singleline(&mut modal.draft.pass).password(true));
                    ui.end_row();

                    if modal.draft.preset == DvrPreset::Custom {
                        ui.label("Template Sub:");
                        ui.text_edit_singleline(&mut modal.draft.custom_sub_template);
                        ui.end_row();
                        ui.label("Template Main:");
                        ui.text_edit_singleline(&mut modal.draft.custom_main_template);
                        ui.end_row();
                    }
                });

            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Salvar DVR").strong().color(Color32::WHITE),
                        )
                        .fill(ACCENT_STRONG),
                    )
                    .clicked()
                {
                    save = true;
                    keep_open = false;
                }
                if ui.button("Cancelar").clicked() {
                    keep_open = false;
                }
            });
        });

    if save {
        let idx = ui_state.draft.dvrs.len();
        let saved = normalize_dvr(modal.draft, idx);
        ui_state.dvr_channels_cache.remove(&saved.id);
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
    let mut keep_open = true;
    let mut generate = false;

    egui::Window::new("Gerar PDVs em Lote")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .default_width(480.0)
        .show(ctx, |ui| {
            egui::Grid::new("batch_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Prefixo do nome:");
                    ui.text_edit_singleline(&mut bm.prefix);
                    ui.end_row();
                    ui.label("Número inicial:");
                    ui.add(egui::DragValue::new(&mut bm.start_num).range(1..=999));
                    ui.end_row();
                    ui.label("Quantidade:");
                    ui.add(egui::DragValue::new(&mut bm.count).range(1..=100));
                    ui.end_row();
                    ui.label("Distribuição:");
                    egui::ComboBox::from_id_salt("batch_dist")
                        .selected_text(match bm.dist.as_str() {
                            "round-robin" => "Alternado (TV1, TV2, TV3...)",
                            "auto" => "Automático (Pool Global)",
                            _ => "Sequencial (6 por TV)",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut bm.dist, "block-6".to_string(), "Sequencial (6 por TV)");
                            ui.selectable_value(&mut bm.dist, "round-robin".to_string(), "Alternado (TV1, TV2, TV3...)");
                            ui.selectable_value(&mut bm.dist, "auto".to_string(), "Automático (Pool Global)");
                        });
                    ui.end_row();
                    ui.label("IP inicial VNC:");
                    ui.text_edit_singleline(&mut bm.vnc_ip);
                    ui.end_row();
                    ui.label("Porta VNC:");
                    ui.add(egui::DragValue::new(&mut bm.vnc_port).range(1..=65535));
                    ui.end_row();
                    ui.label("Senha VNC:");
                    ui.add(egui::TextEdit::singleline(&mut bm.vnc_pass).password(true));
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut bm.inc_ip, "Incrementar último octeto (+1 por PDV)");
                    ui.end_row();
                    ui.label("DVR das Câmeras:");
                    let dvr_lbl = ui_state
                        .draft
                        .dvrs
                        .iter()
                        .find(|d| d.id == bm.dvr_id)
                        .map(|d| d.name.as_str())
                        .unwrap_or("Nenhum");
                    egui::ComboBox::from_id_salt("batch_dvr")
                        .selected_text(dvr_lbl)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut bm.dvr_id, String::new(), "Nenhum");
                            for d in &ui_state.draft.dvrs {
                                ui.selectable_value(&mut bm.dvr_id, d.id.clone(), &d.name);
                            }
                        });
                    ui.end_row();
                    ui.label("Canal inicial:");
                    ui.add(egui::DragValue::new(&mut bm.start_ch).range(1..=256));
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut bm.replace, "Substituir lista atual de PDVs");
                    ui.end_row();
                });

            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Gerar PDVs")
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(ACCENT_STRONG),
                    )
                    .clicked()
                {
                    generate = true;
                    keep_open = false;
                }
                if ui.button("Cancelar").clicked() {
                    keep_open = false;
                }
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
        egui::Window::new("Limpar todos os PDVs")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label("Deseja remover todos os PDVs da lista?");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Confirmar").clicked() {
                        ui_state.draft.pdvs.clear();
                        ui_state.confirm_clear_pdvs = false;
                    }
                    if ui.button("Cancelar").clicked() {
                        ui_state.confirm_clear_pdvs = false;
                    }
                });
            });
    }

    if let Some((id, name)) = ui_state.confirm_delete_pdv.clone() {
        egui::Window::new("Excluir PDV")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(format!("Deseja remover \"{name}\"?"));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Confirmar").clicked() {
                        ui_state.draft.pdvs.retain(|p| p.id != id);
                        ui_state.reindex_pdvs();
                        ui_state.confirm_delete_pdv = None;
                    }
                    if ui.button("Cancelar").clicked() {
                        ui_state.confirm_delete_pdv = None;
                    }
                });
            });
    }

    if let Some((idx, name)) = ui_state.confirm_delete_dvr.clone() {
        egui::Window::new("Excluir DVR")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(format!("Deseja remover \"{name}\"?"));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Confirmar").clicked() {
                        if idx < ui_state.draft.dvrs.len() {
                            ui_state.draft.dvrs.remove(idx);
                        }
                        ui_state.confirm_delete_dvr = None;
                    }
                    if ui.button("Cancelar").clicked() {
                        ui_state.confirm_delete_dvr = None;
                    }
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
