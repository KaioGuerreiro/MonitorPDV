use std::collections::HashMap;

use serde::Serialize;
use sha1::{Digest, Sha1};

use crate::config::{
    AppConfig, CameraFit, CameraMode, CardSplit, DvrConfig, GridLayout, PdvConfig, RotationMode,
    TvAssignment,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConnectionKeyDvr<'a> {
    ip: &'a str,
    port: u16,
    user: &'a str,
    pass: &'a str,
    preset: &'a str,
    custom_sub_template: &'a str,
    custom_main_template: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConnectionKeyPayload<'a> {
    vnc_host: &'a str,
    vnc_port: u16,
    vnc_password: &'a str,
    camera_mode: CameraMode,
    dvr_id: &'a str,
    dvr_channel: u32,
    rtsp_sub_url: &'a str,
    rtsp_main_url: &'a str,
    dvr: Option<ConnectionKeyDvr<'a>>,
}

pub fn compute_pdv_connection_key(
    pdv: &PdvConfig,
    dvr_by_id: &HashMap<&str, &DvrConfig>,
) -> String {
    let dvr = if pdv.camera_mode == CameraMode::Dvr {
        dvr_by_id.get(pdv.dvr_id.as_str()).map(|d| ConnectionKeyDvr {
            ip: d.ip.as_str(),
            port: d.port,
            user: d.user.as_str(),
            pass: d.pass.as_str(),
            preset: d.preset.as_str(),
            custom_sub_template: d.custom_sub_template.as_str(),
            custom_main_template: d.custom_main_template.as_str(),
        })
    } else {
        None
    };

    let payload = ConnectionKeyPayload {
        vnc_host: pdv.vnc_host.as_str(),
        vnc_port: pdv.vnc_port,
        vnc_password: pdv.vnc_password.as_str(),
        camera_mode: pdv.camera_mode,
        dvr_id: pdv.dvr_id.as_str(),
        dvr_channel: pdv.dvr_channel,
        rtsp_sub_url: pdv.rtsp_sub_url.as_str(),
        rtsp_main_url: pdv.rtsp_main_url.as_str(),
        dvr,
    };

    let json = serde_json::to_vec(&payload).unwrap_or_default();
    let digest = Sha1::digest(&json);
    let full = hex::encode(digest);
    full[..16].to_string()
}

#[derive(Debug, Clone)]
pub struct TvPublicState {
    pub tv_index: usize,
    pub tv_label: String,
    pub mode: RotationMode,
    pub pdvs_per_tv: usize,
    pub grid_layout: GridLayout,
    pub card_split: CardSplit,
    pub vnc_ratio: u32,
    pub hide_cursor_seconds: u32,
    pub camera_fit: CameraFit,
    pub vnc_fill: bool,
    pub auto_hide_bar: bool,
    pub keep_streams_alive: bool,
    pub config_revision: u64,
    pub page_index: usize,
    pub total_pages: usize,
    pub total_pdvs_on_tv: usize,
    pub pdvs: Vec<PdvConfig>,
    pub next_page_pdvs: Vec<PdvConfig>,
    pub active_pdv_ids: Vec<String>,
    pub connection_keys: HashMap<String, String>,
    pub remaining_sec: u32,
    pub total_sec: u32,
    pub paused: bool,
    pub self_paused: bool,
    pub page_changed: bool,
}

#[derive(Debug, Clone)]
struct InternalTvState {
    tv_index: usize,
    tv_label: String,
    mode: RotationMode,
    pdvs_per_tv: usize,
    grid_layout: GridLayout,
    card_split: CardSplit,
    vnc_ratio: u32,
    hide_cursor_seconds: u32,
    camera_fit: CameraFit,
    vnc_fill: bool,
    auto_hide_bar: bool,
    keep_streams_alive: bool,
    page_index: usize,
    total_pages: usize,
    total_sec: u32,
    remaining_sec: u32,
    paused: bool,
    effective_paused: bool,
    all_pdvs: Vec<PdvConfig>,
    pdvs: Vec<PdvConfig>,
    next_page_pdvs: Vec<PdvConfig>,
}

#[derive(Debug, Clone)]
pub struct RotationEngine {
    tv_states: Vec<InternalTvState>,
    last_emitted_keys: HashMap<usize, String>,
    global_page_index: usize,
    global_remaining_sec: u32,
    global_total_sec: u32,
    config_revision: u64,
    connection_keys: HashMap<String, String>,
}

impl Default for RotationEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl RotationEngine {
    pub fn new() -> Self {
        Self {
            tv_states: Vec::new(),
            last_emitted_keys: HashMap::new(),
            global_page_index: 0,
            global_remaining_sec: 30,
            global_total_sec: 30,
            config_revision: 0,
            connection_keys: HashMap::new(),
        }
    }

    pub fn configure(&mut self, config: &AppConfig) -> Vec<TvPublicState> {
        self.config_revision += 1;
        let g = &config.general;
        let tv_count = g.tv_count.max(1);
        let pdvs_per_tv = g.pdvs_per_tv.max(1);
        let default_rot_sec = g.rotation_seconds.max(5);
        let mode = g.rotation_mode;

        let prev_by_tv: HashMap<usize, (usize, bool)> = self
            .tv_states
            .iter()
            .map(|s| (s.tv_index, (s.page_index, s.paused)))
            .collect();

        let enabled_pdvs: Vec<PdvConfig> = config
            .pdvs
            .iter()
            .filter(|p| p.enabled)
            .cloned()
            .collect();

        let dvr_by_id: HashMap<&str, &DvrConfig> =
            config.dvrs.iter().map(|d| (d.id.as_str(), d)).collect();

        self.connection_keys.clear();
        for pdv in &enabled_pdvs {
            self.connection_keys
                .insert(pdv.id.clone(), compute_pdv_connection_key(pdv, &dvr_by_id));
        }

        self.tv_states.clear();
        self.global_total_sec = default_rot_sec;

        if mode == RotationMode::Global {
            let batch_size = tv_count * pdvs_per_tv;
            let total_pages = (enabled_pdvs.len().div_ceil(batch_size)).max(1);
            if self.global_page_index >= total_pages {
                self.global_page_index = 0;
            }
            self.global_remaining_sec = default_rot_sec;

            for tv_index in 0..tv_count {
                let tv_cfg = config.tvs.get(tv_index);
                let prev_paused = prev_by_tv.get(&tv_index).map(|v| v.1).unwrap_or(false);
                self.tv_states.push(InternalTvState {
                    tv_index,
                    tv_label: tv_cfg
                        .map(|t| t.label.clone())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| format!("TV {}", tv_index + 1)),
                    mode,
                    pdvs_per_tv,
                    grid_layout: tv_cfg.and_then(|t| t.grid_layout).unwrap_or(g.grid_layout),
                    card_split: g.card_split,
                    vnc_ratio: g.vnc_ratio,
                    hide_cursor_seconds: g.hide_cursor_seconds,
                    camera_fit: g.camera_fit,
                    vnc_fill: g.vnc_fill,
                    auto_hide_bar: g.auto_hide_bar,
                    keep_streams_alive: g.keep_streams_alive,
                    page_index: self.global_page_index,
                    total_pages,
                    total_sec: default_rot_sec,
                    remaining_sec: default_rot_sec,
                    paused: prev_paused,
                    effective_paused: prev_paused,
                    all_pdvs: enabled_pdvs.clone(),
                    pdvs: Vec::new(),
                    next_page_pdvs: Vec::new(),
                });
            }
            self.recompute_global_slices();
        } else {
            let mut buckets: Vec<Vec<PdvConfig>> = (0..tv_count).map(|_| Vec::new()).collect();
            let mut auto_counter = 0usize;
            for pdv in enabled_pdvs {
                match pdv.tv_index {
                    TvAssignment::Auto => {
                        buckets[auto_counter % tv_count].push(pdv);
                        auto_counter += 1;
                    }
                    TvAssignment::Index(idx) if idx < tv_count => {
                        buckets[idx].push(pdv);
                    }
                    _ => {
                        buckets[auto_counter % tv_count].push(pdv);
                        auto_counter += 1;
                    }
                }
            }

            for tv_index in 0..tv_count {
                let tv_cfg = config.tvs.get(tv_index);
                let (prev_page, prev_paused) =
                    prev_by_tv.get(&tv_index).copied().unwrap_or((0, false));
                let list = std::mem::take(&mut buckets[tv_index]);
                let total_pages = (list.len().div_ceil(pdvs_per_tv)).max(1);
                let total_sec = tv_cfg
                    .and_then(|t| t.rotation_seconds)
                    .unwrap_or(default_rot_sec)
                    .max(5);
                let page_index = if prev_page < total_pages { prev_page } else { 0 };

                let mut state = InternalTvState {
                    tv_index,
                    tv_label: tv_cfg
                        .map(|t| t.label.clone())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| format!("TV {}", tv_index + 1)),
                    mode,
                    pdvs_per_tv,
                    grid_layout: tv_cfg.and_then(|t| t.grid_layout).unwrap_or(g.grid_layout),
                    card_split: g.card_split,
                    vnc_ratio: g.vnc_ratio,
                    hide_cursor_seconds: g.hide_cursor_seconds,
                    camera_fit: g.camera_fit,
                    vnc_fill: g.vnc_fill,
                    auto_hide_bar: g.auto_hide_bar,
                    keep_streams_alive: g.keep_streams_alive,
                    page_index,
                    total_pages,
                    total_sec,
                    remaining_sec: total_sec,
                    paused: prev_paused,
                    effective_paused: prev_paused,
                    all_pdvs: list,
                    pdvs: Vec::new(),
                    next_page_pdvs: Vec::new(),
                };
                Self::recompute_per_tv_slice(&mut state);
                self.tv_states.push(state);
            }
        }

        self.emit_all()
    }

    fn recompute_per_tv_slice(state: &mut InternalTvState) {
        let start = state.page_index * state.pdvs_per_tv;
        let end = (start + state.pdvs_per_tv).min(state.all_pdvs.len());
        state.pdvs = if start < state.all_pdvs.len() {
            state.all_pdvs[start..end].to_vec()
        } else {
            Vec::new()
        };
        if state.total_pages > 1 {
            let next_idx = (state.page_index + 1) % state.total_pages;
            let next_start = next_idx * state.pdvs_per_tv;
            let next_end = (next_start + state.pdvs_per_tv).min(state.all_pdvs.len());
            state.next_page_pdvs = if next_start < state.all_pdvs.len() {
                state.all_pdvs[next_start..next_end].to_vec()
            } else {
                Vec::new()
            };
        } else {
            state.next_page_pdvs.clear();
        }
    }

    fn recompute_global_slices(&mut self) {
        if self.tv_states.is_empty() {
            return;
        }
        let tv_count = self.tv_states.len();
        let pdvs_per_tv = self.tv_states[0].pdvs_per_tv;
        let batch_size = tv_count * pdvs_per_tv;
        let total_pdvs = self.tv_states[0].all_pdvs.len();
        let total_pages = (total_pdvs.div_ceil(batch_size)).max(1);
        if self.global_page_index >= total_pages {
            self.global_page_index = 0;
        }

        let base_offset = self.global_page_index * batch_size;
        let next_page_idx = if total_pages > 1 {
            Some((self.global_page_index + 1) % total_pages)
        } else {
            None
        };
        let any_paused = self.tv_states.iter().any(|s| s.paused);

        for state in &mut self.tv_states {
            let start = base_offset + state.tv_index * pdvs_per_tv;
            let end = (start + pdvs_per_tv).min(state.all_pdvs.len());
            state.page_index = self.global_page_index;
            state.total_pages = total_pages;
            state.remaining_sec = self.global_remaining_sec;
            state.total_sec = self.global_total_sec;
            state.effective_paused = any_paused;
            state.pdvs = if start < state.all_pdvs.len() {
                state.all_pdvs[start..end].to_vec()
            } else {
                Vec::new()
            };
            if let Some(npi) = next_page_idx {
                let next_start = npi * batch_size + state.tv_index * pdvs_per_tv;
                let next_end = (next_start + pdvs_per_tv).min(state.all_pdvs.len());
                state.next_page_pdvs = if next_start < state.all_pdvs.len() {
                    state.all_pdvs[next_start..next_end].to_vec()
                } else {
                    Vec::new()
                };
            } else {
                state.next_page_pdvs.clear();
            }
        }
    }

    fn build_public_state(&self, state: &InternalTvState, page_changed: bool) -> TvPublicState {
        let mut connection_keys = HashMap::with_capacity(state.all_pdvs.len());
        let mut active_pdv_ids = Vec::with_capacity(state.all_pdvs.len());
        for pdv in &state.all_pdvs {
            active_pdv_ids.push(pdv.id.clone());
            connection_keys.insert(
                pdv.id.clone(),
                self.connection_keys
                    .get(&pdv.id)
                    .cloned()
                    .unwrap_or_default(),
            );
        }
        TvPublicState {
            tv_index: state.tv_index,
            tv_label: state.tv_label.clone(),
            mode: state.mode,
            pdvs_per_tv: state.pdvs_per_tv,
            grid_layout: state.grid_layout,
            card_split: state.card_split,
            vnc_ratio: state.vnc_ratio,
            hide_cursor_seconds: state.hide_cursor_seconds,
            camera_fit: state.camera_fit,
            vnc_fill: state.vnc_fill,
            auto_hide_bar: state.auto_hide_bar,
            keep_streams_alive: state.keep_streams_alive,
            config_revision: self.config_revision,
            page_index: state.page_index,
            total_pages: state.total_pages,
            total_pdvs_on_tv: state.all_pdvs.len(),
            pdvs: state.pdvs.clone(),
            next_page_pdvs: state.next_page_pdvs.clone(),
            active_pdv_ids,
            connection_keys,
            remaining_sec: state.remaining_sec,
            total_sec: state.total_sec,
            paused: if state.mode == RotationMode::Global {
                state.effective_paused
            } else {
                state.paused
            },
            self_paused: state.paused,
            page_changed,
        }
    }

    fn emit_single(&mut self, idx: usize) -> TvPublicState {
        let state = &self.tv_states[idx];
        let ids: Vec<&str> = state.pdvs.iter().map(|p| p.id.as_str()).collect();
        let key = format!("{}:{}", state.page_index, ids.join(","));
        let page_changed = self
            .last_emitted_keys
            .get(&state.tv_index)
            .map(|prev| prev != &key)
            .unwrap_or(true);
        self.last_emitted_keys.insert(state.tv_index, key);
        self.build_public_state(state, page_changed)
    }

    fn emit_all(&mut self) -> Vec<TvPublicState> {
        let mut out = Vec::with_capacity(self.tv_states.len());
        for i in 0..self.tv_states.len() {
            out.push(self.emit_single(i));
        }
        out
    }

    pub fn tick(&mut self) -> Vec<TvPublicState> {
        if self.tv_states.is_empty() {
            return Vec::new();
        }
        if self.tv_states[0].mode == RotationMode::Global {
            let total_pages = self.tv_states[0].total_pages;
            let any_paused = self.tv_states.iter().any(|s| s.paused);
            if total_pages <= 1 || any_paused {
                return Vec::new();
            }
            if self.global_remaining_sec > 0 {
                self.global_remaining_sec -= 1;
            }
            if self.global_remaining_sec == 0 {
                self.global_page_index = (self.global_page_index + 1) % total_pages;
                self.global_remaining_sec = self.global_total_sec;
            }
            self.recompute_global_slices();
            return self.emit_all();
        }

        let mut emitted = Vec::new();
        for i in 0..self.tv_states.len() {
            let should_tick = {
                let s = &mut self.tv_states[i];
                if s.total_pages <= 1 || s.paused {
                    false
                } else {
                    if s.remaining_sec > 0 {
                        s.remaining_sec -= 1;
                    }
                    if s.remaining_sec == 0 {
                        s.page_index = (s.page_index + 1) % s.total_pages;
                        s.remaining_sec = s.total_sec;
                        Self::recompute_per_tv_slice(s);
                    }
                    true
                }
            };
            if should_tick {
                emitted.push(self.emit_single(i));
            }
        }
        emitted
    }

    pub fn next_page(&mut self, tv_index: usize) -> Vec<TvPublicState> {
        if self.tv_states.is_empty() {
            return Vec::new();
        }
        if self.tv_states[0].mode == RotationMode::Global {
            let total_pages = self.tv_states[0].total_pages;
            if total_pages > 1 {
                self.global_page_index = (self.global_page_index + 1) % total_pages;
            }
            self.global_remaining_sec = self.global_total_sec;
            self.recompute_global_slices();
            return self.emit_all();
        }

        let Some(pos) = self.tv_states.iter().position(|s| s.tv_index == tv_index) else {
            return Vec::new();
        };
        {
            let s = &mut self.tv_states[pos];
            if s.total_pages > 1 {
                s.page_index = (s.page_index + 1) % s.total_pages;
            }
            s.remaining_sec = s.total_sec;
            Self::recompute_per_tv_slice(s);
        }
        vec![self.emit_single(pos)]
    }

    pub fn prev_page(&mut self, tv_index: usize) -> Vec<TvPublicState> {
        if self.tv_states.is_empty() {
            return Vec::new();
        }
        if self.tv_states[0].mode == RotationMode::Global {
            let total_pages = self.tv_states[0].total_pages;
            if total_pages > 1 {
                self.global_page_index = (self.global_page_index + total_pages - 1) % total_pages;
            }
            self.global_remaining_sec = self.global_total_sec;
            self.recompute_global_slices();
            return self.emit_all();
        }

        let Some(pos) = self.tv_states.iter().position(|s| s.tv_index == tv_index) else {
            return Vec::new();
        };
        {
            let s = &mut self.tv_states[pos];
            if s.total_pages > 1 {
                s.page_index = (s.page_index + s.total_pages - 1) % s.total_pages;
            }
            s.remaining_sec = s.total_sec;
            Self::recompute_per_tv_slice(s);
        }
        vec![self.emit_single(pos)]
    }

    pub fn set_paused(&mut self, tv_index: usize, paused: bool) -> Vec<TvPublicState> {
        let Some(pos) = self.tv_states.iter().position(|s| s.tv_index == tv_index) else {
            return Vec::new();
        };
        self.tv_states[pos].paused = paused;
        if self.tv_states[0].mode == RotationMode::Global {
            self.recompute_global_slices();
            self.emit_all()
        } else {
            vec![self.emit_single(pos)]
        }
    }

    pub fn toggle_paused(&mut self, tv_index: usize) -> (bool, Vec<TvPublicState>) {
        let Some(pos) = self.tv_states.iter().position(|s| s.tv_index == tv_index) else {
            return (false, Vec::new());
        };
        let next = !self.tv_states[pos].paused;
        let events = self.set_paused(tv_index, next);
        (next, events)
    }

    pub fn toggle_global_pause(&mut self) -> (bool, Vec<TvPublicState>) {
        if self.tv_states.is_empty() {
            return (false, Vec::new());
        }
        let next = !self.is_any_paused();
        for s in &mut self.tv_states {
            s.paused = next;
        }
        if self.tv_states[0].mode == RotationMode::Global {
            self.recompute_global_slices();
        }
        (next, self.emit_all())
    }

    pub fn is_any_paused(&self) -> bool {
        self.tv_states.iter().any(|s| s.paused)
    }

    pub fn get_tv_state(&self, tv_index: usize) -> Option<TvPublicState> {
        self.tv_states
            .iter()
            .find(|s| s.tv_index == tv_index)
            .map(|s| self.build_public_state(s, false))
    }

    pub fn tv_count(&self) -> usize {
        self.tv_states.len()
    }
}
