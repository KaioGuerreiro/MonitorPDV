use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use rand::RngCore;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("Erro de I/O em {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("Erro ao processar JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Validation(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RotationMode {
    #[default]
    #[serde(rename = "per-tv")]
    PerTv,
    #[serde(rename = "global")]
    Global,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum GridLayout {
    #[default]
    #[serde(rename = "2x3")]
    Grid2x3,
    #[serde(rename = "3x2")]
    Grid3x2,
}

impl GridLayout {
    pub fn as_str(self) -> &'static str {
        match self {
            GridLayout::Grid2x3 => "2x3",
            GridLayout::Grid3x2 => "3x2",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CardSplit {
    #[default]
    #[serde(rename = "horizontal")]
    Horizontal,
    #[serde(rename = "vertical")]
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CameraFit {
    #[default]
    #[serde(rename = "fill")]
    Fill,
    #[serde(rename = "cover")]
    Cover,
    #[serde(rename = "contain")]
    Contain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CameraMode {
    #[default]
    #[serde(rename = "dvr")]
    Dvr,
    #[serde(rename = "url")]
    Url,
    #[serde(rename = "none")]
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DvrPreset {
    #[serde(rename = "hikvision-sdk")]
    HikvisionSdk,
    #[default]
    #[serde(rename = "hikvision")]
    Hikvision,
    #[serde(rename = "intelbras")]
    Intelbras,
    #[serde(rename = "custom")]
    Custom,
}

impl DvrPreset {
    pub fn as_str(self) -> &'static str {
        match self {
            DvrPreset::HikvisionSdk => "hikvision-sdk",
            DvrPreset::Hikvision => "hikvision",
            DvrPreset::Intelbras => "intelbras",
            DvrPreset::Custom => "custom",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TvAssignment {
    Index(usize),
    Auto,
}

impl Default for TvAssignment {
    fn default() -> Self {
        TvAssignment::Index(0)
    }
}

impl Serialize for TvAssignment {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            TvAssignment::Index(i) => serializer.serialize_u64(*i as u64),
            TvAssignment::Auto => serializer.serialize_str("auto"),
        }
    }
}

impl<'de> Deserialize<'de> for TvAssignment {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        match value {
            serde_json::Value::String(s) if s.eq_ignore_ascii_case("auto") => Ok(TvAssignment::Auto),
            serde_json::Value::String(s) => {
                if let Ok(n) = s.trim().parse::<i64>() {
                    if n >= 0 {
                        return Ok(TvAssignment::Index(n as usize));
                    }
                }
                Ok(TvAssignment::Index(0))
            }
            serde_json::Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    if i >= 0 {
                        return Ok(TvAssignment::Index(i as usize));
                    }
                }
                if let Some(f) = n.as_f64() {
                    if f.is_finite() && f >= 0.0 {
                        return Ok(TvAssignment::Index(f as usize));
                    }
                }
                Ok(TvAssignment::Index(0))
            }
            _ => Ok(TvAssignment::Index(0)),
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_version() -> u32 {
    1
}

fn default_tv_count() -> usize {
    3
}

fn default_pdvs_per_tv() -> usize {
    6
}

fn default_rotation_seconds() -> u32 {
    30
}

fn default_vnc_ratio() -> u32 {
    50
}

fn default_hide_cursor_seconds() -> u32 {
    5
}

fn default_vnc_port() -> u16 {
    5900
}

fn default_dvr_channel() -> u32 {
    1
}

fn default_dvr_port() -> u16 {
    554
}

fn default_admin_user() -> String {
    "admin".to_string()
}

fn default_stream_fps() -> u32 {
    10
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum CameraResolution {
    #[default]
    SubStream,
    Sd480p,
    Hd720p,
    FullHd,
}

impl CameraResolution {
    pub fn uses_main_stream(self) -> bool {
        matches!(self, CameraResolution::Hd720p | CameraResolution::FullHd)
    }

    pub fn max_width(self) -> u32 {
        match self {
            CameraResolution::SubStream | CameraResolution::FullHd => 0,
            CameraResolution::Sd480p => 854,
            CameraResolution::Hd720p => 1280,
        }
    }

    pub fn as_key(self) -> &'static str {
        match self {
            CameraResolution::SubStream => "sub",
            CameraResolution::Sd480p => "480p",
            CameraResolution::Hd720p => "720p",
            CameraResolution::FullHd => "fullhd",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CameraResolution::SubStream => "Sub-stream (Padrão / Leve)",
            CameraResolution::Sd480p => "480p (máx. 854×480)",
            CameraResolution::Hd720p => "HD 720p (Main-stream)",
            CameraResolution::FullHd => "Full HD / Original (Main-stream)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum VncResolution {
    Low,
    #[default]
    Medium,
    High,
    Native,
}

impl VncResolution {
    pub fn max_width(self) -> u32 {
        match self {
            VncResolution::Low => 640,
            VncResolution::Medium => 1024,
            VncResolution::High => 1280,
            VncResolution::Native => 0,
        }
    }

    pub fn jpeg_quality(self) -> u8 {
        match self {
            VncResolution::Low => 2,
            VncResolution::Medium => 5,
            VncResolution::High => 7,
            VncResolution::Native => 9,
        }
    }

    pub fn compression_level(self) -> u8 {
        match self {
            VncResolution::Low => 8,
            VncResolution::Medium => 6,
            VncResolution::High => 4,
            VncResolution::Native => 2,
        }
    }

    pub fn as_key(self) -> &'static str {
        match self {
            VncResolution::Low => "low",
            VncResolution::Medium => "medium",
            VncResolution::High => "high",
            VncResolution::Native => "native",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            VncResolution::Low => "Baixa (640px • Econômica)",
            VncResolution::Medium => "Média (1024px • Equilibrada)",
            VncResolution::High => "Alta (1280px • Nítida)",
            VncResolution::Native => "Original / Nativa (Máxima)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneralConfig {
    #[serde(default = "default_tv_count")]
    pub tv_count: usize,
    #[serde(default = "default_pdvs_per_tv")]
    pub pdvs_per_tv: usize,
    #[serde(default = "default_rotation_seconds")]
    pub rotation_seconds: u32,
    #[serde(default)]
    pub rotation_mode: RotationMode,
    #[serde(default)]
    pub grid_layout: GridLayout,
    #[serde(default)]
    pub card_split: CardSplit,
    #[serde(default = "default_vnc_ratio")]
    pub vnc_ratio: u32,
    #[serde(default = "default_true")]
    pub fullscreen: bool,
    #[serde(default = "default_true")]
    pub simulate_missing_tvs: bool,
    #[serde(default)]
    pub auto_start_windows: bool,
    #[serde(default = "default_true")]
    pub force_rtsp_tcp: bool,
    #[serde(default = "default_hide_cursor_seconds")]
    pub hide_cursor_seconds: u32,
    #[serde(default)]
    pub camera_fit: CameraFit,
    #[serde(default)]
    pub vnc_fill: bool,
    #[serde(default)]
    pub auto_hide_bar: bool,
    #[serde(default = "default_true")]
    pub keep_streams_alive: bool,
    #[serde(default)]
    pub camera_resolution: CameraResolution,
    #[serde(default = "default_stream_fps")]
    pub camera_fps: u32,
    #[serde(default)]
    pub vnc_resolution: VncResolution,
    #[serde(default = "default_stream_fps")]
    pub vnc_fps: u32,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            tv_count: 3,
            pdvs_per_tv: 6,
            rotation_seconds: 30,
            rotation_mode: RotationMode::PerTv,
            grid_layout: GridLayout::Grid2x3,
            card_split: CardSplit::Horizontal,
            vnc_ratio: 50,
            fullscreen: true,
            simulate_missing_tvs: true,
            auto_start_windows: false,
            force_rtsp_tcp: true,
            hide_cursor_seconds: 5,
            camera_fit: CameraFit::Fill,
            vnc_fill: false,
            auto_hide_bar: false,
            keep_streams_alive: true,
            camera_resolution: CameraResolution::SubStream,
            camera_fps: 10,
            vnc_resolution: VncResolution::Medium,
            vnc_fps: 10,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TvConfig {
    #[serde(default)]
    pub tv_index: usize,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub display_id: Option<i64>,
    #[serde(default)]
    pub rotation_seconds: Option<u32>,
    #[serde(default)]
    pub grid_layout: Option<GridLayout>,
}

impl TvConfig {
    pub fn new_default(tv_index: usize) -> Self {
        Self {
            tv_index,
            label: format!("TV {}", tv_index + 1),
            display_id: None,
            rotation_seconds: None,
            grid_layout: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DvrConfig {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub ip: String,
    #[serde(default = "default_dvr_port")]
    pub port: u16,
    #[serde(default)]
    pub sdk_port: Option<u16>,
    #[serde(default)]
    pub serial_no: String,
    #[serde(default = "default_admin_user")]
    pub user: String,
    #[serde(default)]
    pub pass: String,
    #[serde(default)]
    pub preset: DvrPreset,
    #[serde(default)]
    pub custom_sub_template: String,
    #[serde(default)]
    pub custom_main_template: String,
}

impl Default for DvrConfig {
    fn default() -> Self {
        Self {
            id: make_id("dvr"),
            name: "DVR 1".to_string(),
            ip: String::new(),
            port: 8000,
            sdk_port: Some(8000),
            serial_no: String::new(),
            user: "admin".to_string(),
            pass: String::new(),
            preset: DvrPreset::HikvisionSdk,
            custom_sub_template: String::new(),
            custom_main_template: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StoreConfig {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub default_dvr_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdvConfig {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub store: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub tv_index: TvAssignment,
    #[serde(default)]
    pub order: i64,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub vnc_host: String,
    #[serde(default = "default_vnc_port")]
    pub vnc_port: u16,
    #[serde(default)]
    pub vnc_password: String,
    #[serde(default)]
    pub camera_mode: CameraMode,
    #[serde(default)]
    pub dvr_id: String,
    #[serde(default = "default_dvr_channel")]
    pub dvr_channel: u32,
    #[serde(default)]
    pub rtsp_sub_url: String,
    #[serde(default)]
    pub rtsp_main_url: String,
}

impl Default for PdvConfig {
    fn default() -> Self {
        Self {
            id: make_id("pdv"),
            store: String::new(),
            name: "PDV 01".to_string(),
            tv_index: TvAssignment::Index(0),
            order: 0,
            enabled: true,
            vnc_host: String::new(),
            vnc_port: 5900,
            vnc_password: String::new(),
            camera_mode: CameraMode::Dvr,
            dvr_id: String::new(),
            dvr_channel: 1,
            rtsp_sub_url: String::new(),
            rtsp_main_url: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub general: GeneralConfig,
    #[serde(default)]
    pub tvs: Vec<TvConfig>,
    #[serde(default)]
    pub stores: Vec<StoreConfig>,
    #[serde(default)]
    pub dvrs: Vec<DvrConfig>,
    #[serde(default)]
    pub pdvs: Vec<PdvConfig>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: 1,
            general: GeneralConfig::default(),
            tvs: vec![
                TvConfig::new_default(0),
                TvConfig::new_default(1),
                TvConfig::new_default(2),
            ],
            stores: Vec::new(),
            dvrs: Vec::new(),
            pdvs: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RtspUrls {
    pub sub_url: String,
    pub main_url: String,
}

pub fn make_id(prefix: &str) -> String {
    let mut buf = [0u8; 6];
    rand::thread_rng().fill_bytes(&mut buf);
    format!("{prefix}-{}", hex::encode(buf))
}

pub fn to_base64_url(input: &str) -> String {
    URL_SAFE_NO_PAD.encode(input.as_bytes())
}

pub fn decode_base64_url(input: &str) -> Option<String> {
    if input.is_empty() {
        return Some(String::new());
    }
    let normalized = input.replace('-', "+").replace('_', "/");
    let trimmed = normalized.trim_end_matches('=');
    let bytes = base64::engine::general_purpose::STANDARD_NO_PAD
        .decode(trimmed)
        .ok()?;
    String::from_utf8(bytes).ok()
}

/// Percent-encoding matching JavaScript's `encodeURIComponent`.
pub fn encode_uri_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        let safe = b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if safe {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(hex_upper(b >> 4));
            out.push(hex_upper(b & 0x0F));
        }
    }
    out
}

fn hex_upper(n: u8) -> char {
    match n {
        0..=9 => (b'0' + n) as char,
        10..=15 => (b'A' + (n - 10)) as char,
        _ => '0',
    }
}

fn clamp_port(port: u16, fallback: u16) -> u16 {
    if port == 0 {
        fallback
    } else {
        port
    }
}

pub fn normalize_dvr(mut dvr: DvrConfig, index: usize) -> DvrConfig {
    let raw_sdk_port = dvr.sdk_port.filter(|&p| p >= 1);
    let default_port = if dvr.preset == DvrPreset::HikvisionSdk {
        raw_sdk_port.unwrap_or(8000)
    } else {
        554
    };
    let port = clamp_port(dvr.port, default_port);
    let sdk_port = if dvr.preset == DvrPreset::HikvisionSdk {
        Some(port)
    } else {
        raw_sdk_port
    };
    dvr.id = if dvr.id.trim().is_empty() {
        make_id("dvr")
    } else {
        dvr.id
    };
    dvr.name = {
        let trimmed = dvr.name.trim();
        if trimmed.is_empty() {
            format!("DVR {}", index + 1)
        } else {
            trimmed.to_string()
        }
    };
    dvr.ip = dvr.ip.trim().to_string();
    dvr.port = port;
    dvr.sdk_port = sdk_port;
    dvr.serial_no = dvr.serial_no.trim().to_string();
    dvr
}

pub fn normalize_store(mut store: StoreConfig, index: usize) -> StoreConfig {
    store.id = if store.id.trim().is_empty() {
        make_id("store")
    } else {
        store.id.trim().to_string()
    };
    store.name = {
        let trimmed = store.name.trim();
        if trimmed.is_empty() {
            format!("LOJA {}", index + 1)
        } else {
            trimmed.to_string()
        }
    };
    store.default_dvr_id = store.default_dvr_id.trim().to_string();
    store
}

pub fn normalize_pdv(mut pdv: PdvConfig, index: usize) -> PdvConfig {
    pdv.id = if pdv.id.trim().is_empty() {
        make_id("pdv")
    } else {
        pdv.id
    };
    pdv.store = pdv.store.trim().to_string();
    pdv.name = {
        let trimmed = pdv.name.trim();
        if trimmed.is_empty() {
            format!("PDV {:02}", index + 1)
        } else {
            trimmed.to_string()
        }
    };
    pdv.vnc_host = pdv.vnc_host.trim().to_string();
    pdv.vnc_port = clamp_port(pdv.vnc_port, 5900);
    pdv.dvr_channel = pdv.dvr_channel.clamp(1, 256);
    pdv.rtsp_sub_url = pdv.rtsp_sub_url.trim().to_string();
    pdv.rtsp_main_url = pdv.rtsp_main_url.trim().to_string();
    pdv
}

pub fn normalize_config(mut cfg: AppConfig) -> AppConfig {
    cfg.version = 1;
    cfg.general.tv_count = cfg.general.tv_count.clamp(1, 6);
    cfg.general.pdvs_per_tv = cfg.general.pdvs_per_tv.clamp(1, 12);
    cfg.general.rotation_seconds = cfg.general.rotation_seconds.clamp(5, 3600);
    cfg.general.vnc_ratio = cfg.general.vnc_ratio.clamp(20, 80);
    cfg.general.hide_cursor_seconds = cfg.general.hide_cursor_seconds.clamp(0, 300);
    cfg.general.camera_fps = cfg.general.camera_fps.clamp(1, 30);
    cfg.general.vnc_fps = cfg.general.vnc_fps.clamp(1, 30);

    let tv_count = cfg.general.tv_count;
    let raw_tvs = std::mem::take(&mut cfg.tvs);
    cfg.tvs = Vec::with_capacity(tv_count);
    for i in 0..tv_count {
        let existing = raw_tvs
            .iter()
            .find(|t| t.tv_index == i)
            .or_else(|| raw_tvs.get(i));
        let label = existing
            .map(|t| t.label.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("TV {}", i + 1));
        let rotation_seconds = existing
            .and_then(|t| t.rotation_seconds)
            .map(|s| s.clamp(5, 3600));
        cfg.tvs.push(TvConfig {
            tv_index: i,
            label,
            display_id: existing.and_then(|t| t.display_id),
            rotation_seconds,
            grid_layout: existing.and_then(|t| t.grid_layout),
        });
    }

    cfg.dvrs = cfg
        .dvrs
        .into_iter()
        .enumerate()
        .map(|(idx, d)| normalize_dvr(d, idx))
        .collect();

    let mut seen_stores = std::collections::HashSet::new();
    let mut normalized_stores = Vec::new();
    for (idx, s) in cfg.stores.into_iter().enumerate() {
        let ns = normalize_store(s, idx);
        let key = ns.name.trim().to_uppercase();
        if seen_stores.insert(key) {
            normalized_stores.push(ns);
        }
    }
    cfg.stores = normalized_stores;

    cfg.pdvs = cfg
        .pdvs
        .into_iter()
        .enumerate()
        .map(|(idx, p)| normalize_pdv(p, idx))
        .collect();
    cfg.pdvs.sort_by_key(|p| p.order);
    cfg
}

pub fn build_rtsp_urls(pdv: &PdvConfig, dvrs: &[DvrConfig]) -> RtspUrls {
    if pdv.camera_mode == CameraMode::None {
        return RtspUrls::default();
    }

    if pdv.camera_mode == CameraMode::Url {
        let sub = pdv.rtsp_sub_url.trim();
        let main = pdv.rtsp_main_url.trim();
        return RtspUrls {
            sub_url: if !sub.is_empty() { sub } else { main }.to_string(),
            main_url: if !main.is_empty() { main } else { sub }.to_string(),
        };
    }

    let Some(dvr) = dvrs.iter().find(|d| d.id == pdv.dvr_id) else {
        return RtspUrls::default();
    };
    if dvr.ip.trim().is_empty() {
        return RtspUrls::default();
    }

    let u = encode_uri_component(&dvr.user);
    let p = encode_uri_component(&dvr.pass);
    let auth = if !u.is_empty() {
        if !p.is_empty() {
            format!("{u}:{p}@")
        } else {
            format!("{u}@")
        }
    } else {
        String::new()
    };

    let ch = pdv.dvr_channel.clamp(1, 256);
    let default_port = if dvr.preset == DvrPreset::HikvisionSdk {
        dvr.sdk_port.unwrap_or(8000)
    } else {
        554
    };
    let port = clamp_port(dvr.port, default_port);

    match dvr.preset {
        DvrPreset::HikvisionSdk => {
            let user_raw = if dvr.user.is_empty() {
                "admin"
            } else {
                dvr.user.as_str()
            };
            let user_b64 = to_base64_url(user_raw);
            let pass_b64 = to_base64_url(&dvr.pass);
            let base = format!(
                "exec:./hikbridge.exe --stream --ip {} --port {} --user-b64 {} --pass-b64 {} --channel {}",
                dvr.ip.trim(),
                port,
                user_b64,
                pass_b64,
                ch
            );
            RtspUrls {
                sub_url: format!("{base} --subtype 1"),
                main_url: format!("{base} --subtype 0"),
            }
        }
        DvrPreset::Intelbras => RtspUrls {
            sub_url: format!(
                "rtsp://{auth}{}:{port}/cam/realmonitor?channel={ch}&subtype=1",
                dvr.ip.trim()
            ),
            main_url: format!(
                "rtsp://{auth}{}:{port}/cam/realmonitor?channel={ch}&subtype=0",
                dvr.ip.trim()
            ),
        },
        DvrPreset::Custom => {
            let apply = |tpl: &str| {
                tpl.replace("{channel}", &ch.to_string())
                    .replace("{user}", &u)
                    .replace("{pass}", &p)
                    .replace("{ip}", dvr.ip.trim())
                    .replace("{port}", &port.to_string())
                    .trim()
                    .to_string()
            };
            let sub = apply(&dvr.custom_sub_template);
            let main = apply(&dvr.custom_main_template);
            RtspUrls {
                sub_url: if !sub.is_empty() {
                    sub.clone()
                } else {
                    main.clone()
                },
                main_url: if !main.is_empty() { main } else { sub },
            }
        }
        DvrPreset::Hikvision => RtspUrls {
            sub_url: format!(
                "rtsp://{auth}{}:{port}/Streaming/Channels/{ch}02",
                dvr.ip.trim()
            ),
            main_url: format!(
                "rtsp://{auth}{}:{port}/Streaming/Channels/{ch}01",
                dvr.ip.trim()
            ),
        },
    }
}

fn csv_escape(val: &str) -> String {
    if val.contains([';', '"', '\r', '\n']) {
        format!("\"{}\"", val.replace('"', "\"\""))
    } else {
        val.to_string()
    }
}

pub fn parse_csv_lines(text: &str, delimiter: char) -> Vec<Vec<String>> {
    let clean = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut in_quotes = false;
    let mut chars = clean.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cell.push(ch);
            }
            continue;
        }

        if ch == '"' {
            in_quotes = true;
        } else if ch == delimiter {
            row.push(std::mem::take(&mut cell));
        } else if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut cell));
            rows.push(std::mem::take(&mut row));
        } else if ch == '\n' {
            row.push(std::mem::take(&mut cell));
            rows.push(std::mem::take(&mut row));
        } else {
            cell.push(ch);
        }
    }

    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }

    rows.into_iter()
        .filter(|r| r.iter().any(|c| !c.trim().is_empty()))
        .collect()
}

pub fn export_pdvs_to_csv(pdvs: &[PdvConfig], dvrs: &[DvrConfig]) -> String {
    let mut lines = Vec::with_capacity(pdvs.len() + 1);
    lines.push(
        "nome;tv;vnc_host;vnc_port;vnc_password;camera_modo;dvr_nome;canal;rtsp_sub;rtsp_main;ativo"
            .to_string(),
    );
    for pdv in pdvs {
        let dvr_name = dvrs
            .iter()
            .find(|d| d.id == pdv.dvr_id)
            .map(|d| d.name.as_str())
            .unwrap_or("");
        let tv_display = match pdv.tv_index {
            TvAssignment::Auto => "auto".to_string(),
            TvAssignment::Index(i) => (i + 1).to_string(),
        };
        let cam_mode = match pdv.camera_mode {
            CameraMode::Dvr => "dvr",
            CameraMode::Url => "url",
            CameraMode::None => "none",
        };
        let vnc_port = pdv.vnc_port.to_string();
        let ch = pdv.dvr_channel.to_string();
        let active = if pdv.enabled { "1" } else { "0" };
        let fields = [
            pdv.name.as_str(),
            tv_display.as_str(),
            pdv.vnc_host.as_str(),
            vnc_port.as_str(),
            pdv.vnc_password.as_str(),
            cam_mode,
            dvr_name,
            ch.as_str(),
            pdv.rtsp_sub_url.as_str(),
            pdv.rtsp_main_url.as_str(),
            active,
        ];
        lines.push(
            fields
                .iter()
                .map(|f| csv_escape(f))
                .collect::<Vec<_>>()
                .join(";"),
        );
    }
    lines.join("\r\n")
}

pub fn import_pdvs_from_csv(csv_text: &str, dvrs: &[DvrConfig]) -> Vec<PdvConfig> {
    let rows = parse_csv_lines(csv_text, ';');
    if rows.is_empty() {
        return Vec::new();
    }

    let first = rows[0]
        .first()
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let start_idx = if first == "nome" || first == "name" {
        1
    } else {
        0
    };

    fn get_col(cols: &[String], idx: usize) -> &str {
        cols.get(idx).map(|s| s.as_str()).unwrap_or("")
    }

    let mut imported = Vec::new();
    for cols in rows.iter().skip(start_idx) {
        let name = get_col(cols, 0).trim();
        if name.is_empty() {
            continue;
        }
        let raw_tv = get_col(cols, 1).trim().to_ascii_lowercase();
        let tv_index = if raw_tv == "auto" {
            TvAssignment::Auto
        } else if let Ok(tv_num) = raw_tv.parse::<usize>() {
            if tv_num >= 1 {
                TvAssignment::Index(tv_num - 1)
            } else {
                TvAssignment::Index(0)
            }
        } else {
            TvAssignment::Index(0)
        };

        let vnc_host = get_col(cols, 2).trim().to_string();
        let vnc_port = get_col(cols, 3)
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|&p| p >= 1)
            .unwrap_or(5900);
        let vnc_password = get_col(cols, 4).to_string();
        let camera_mode = match get_col(cols, 5).trim().to_ascii_lowercase().as_str() {
            "url" => CameraMode::Url,
            "none" => CameraMode::None,
            _ => CameraMode::Dvr,
        };
        let dvr_name = get_col(cols, 6).trim().to_lowercase();
        let matched_dvr_id = if !dvr_name.is_empty() {
            dvrs.iter()
                .find(|d| d.name.trim().to_lowercase() == dvr_name)
                .map(|d| d.id.clone())
                .unwrap_or_default()
        } else {
            String::new()
        };
        let dvr_channel = get_col(cols, 7)
            .trim()
            .parse::<u32>()
            .unwrap_or(1)
            .clamp(1, 256);
        let rtsp_sub_url = get_col(cols, 8).trim().to_string();
        let rtsp_main_url = get_col(cols, 9).trim().to_string();
        let raw_enabled = cols
            .get(10)
            .map(|s| s.trim().to_lowercase())
            .unwrap_or_else(|| "1".to_string());
        let enabled = !matches!(
            raw_enabled.as_str(),
            "0" | "false" | "nao" | "não" | "no"
        );

        let idx = imported.len();
        imported.push(normalize_pdv(
            PdvConfig {
                id: make_id("pdv"),
                store: String::new(),
                name: name.to_string(),
                tv_index,
                order: idx as i64,
                enabled,
                vnc_host,
                vnc_port,
                vnc_password,
                camera_mode,
                dvr_id: matched_dvr_id,
                dvr_channel,
                rtsp_sub_url,
                rtsp_main_url,
            },
            idx,
        ));
    }
    imported
}

pub fn import_dvrs_from_ivms_csv(csv_text: &str) -> Result<Vec<DvrConfig>, ConfigError> {
    let clean = csv_text.strip_prefix('\u{FEFF}').unwrap_or(csv_text);
    let first_line = clean
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("");
    let comma_count = first_line.matches(',').count();
    let semi_count = first_line.matches(';').count();
    let delimiter = if comma_count > semi_count { ',' } else { ';' };

    let rows = parse_csv_lines(clean, delimiter);
    if rows.len() < 2 {
        return Ok(Vec::new());
    }

    let header: Vec<String> = rows[0].iter().map(|h| h.trim().to_lowercase()).collect();
    let find_col = |aliases: &[&str]| -> Option<usize> {
        header.iter().position(|h| aliases.contains(&h.as_str()))
    };

    let name_idx = find_col(&["name", "nome"]);
    let ip_idx = find_col(&["ip address", "ip", "address", "domain"]);
    let port_idx = find_col(&["port no.", "port no", "port", "porta"]);
    let serial_idx = find_col(&["serial no.", "serial no", "serial"]);
    let user_idx = find_col(&["user name", "username", "user", "usuario", "usuário"]);
    let pass_idx = find_col(&["device password", "password", "senha"]);

    let (Some(name_idx), Some(ip_idx)) = (name_idx, ip_idx) else {
        return Err(ConfigError::Validation(
            "Formato de CSV do iVMS-4200 não reconhecido (colunas Name e IP Address obrigatórias)."
                .to_string(),
        ));
    };

    let mut imported = Vec::new();
    for cols in rows.iter().skip(1) {
        let ip = cols
            .get(ip_idx)
            .map(|s| s.trim())
            .unwrap_or("");
        if ip.is_empty() {
            continue;
        }
        let raw_name = cols
            .get(name_idx)
            .map(|s| s.trim())
            .unwrap_or("");
        let sdk_port = port_idx
            .and_then(|i| cols.get(i))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|&p| p >= 1);
        let serial_no = serial_idx
            .and_then(|i| cols.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let user = user_idx
            .and_then(|i| cols.get(i))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or("admin")
            .to_string();
        let pass = pass_idx
            .and_then(|i| cols.get(i))
            .map(|s| s.replace('\r', ""))
            .unwrap_or_default();

        let has_sdk = sdk_port.is_some();
        let idx = imported.len();
        imported.push(normalize_dvr(
            DvrConfig {
                id: make_id("dvr"),
                name: if raw_name.is_empty() {
                    format!("DVR {}", idx + 1)
                } else {
                    raw_name.to_string()
                },
                ip: ip.to_string(),
                port: sdk_port.unwrap_or(554),
                sdk_port,
                serial_no,
                user,
                pass,
                preset: if has_sdk {
                    DvrPreset::HikvisionSdk
                } else {
                    DvrPreset::Hikvision
                },
                custom_sub_template: String::new(),
                custom_main_template: String::new(),
            },
            idx,
        ));
    }
    Ok(imported)
}

#[derive(Debug, Clone)]
pub struct MergeResult {
    pub dvrs: Vec<DvrConfig>,
    pub added: usize,
    pub updated: usize,
}

pub fn merge_imported_dvrs(existing: &[DvrConfig], imported: &[DvrConfig]) -> MergeResult {
    let mut dvrs: Vec<DvrConfig> = existing
        .iter()
        .cloned()
        .enumerate()
        .map(|(i, d)| normalize_dvr(d, i))
        .collect();
    let mut added = 0;
    let mut updated = 0;

    for imp in imported {
        let imp_ip = imp.ip.trim();
        let imp_name = imp.name.trim().to_lowercase();
        let match_idx = dvrs.iter().position(|cur| {
            (!imp_ip.is_empty() && cur.ip.trim() == imp_ip)
                || (!imp_name.is_empty() && cur.name.trim().to_lowercase() == imp_name)
        });

        if let Some(idx) = match_idx {
            let current = &dvrs[idx];
            let should_migrate_to_sdk = imp.preset == DvrPreset::HikvisionSdk
                && current.preset == DvrPreset::Hikvision
                && current.port == 554;
            let merged = DvrConfig {
                id: current.id.clone(),
                name: imp.name.clone(),
                ip: imp.ip.clone(),
                port: if should_migrate_to_sdk {
                    imp.port
                } else {
                    current.port
                },
                sdk_port: imp.sdk_port.or(current.sdk_port),
                serial_no: if !imp.serial_no.is_empty() {
                    imp.serial_no.clone()
                } else {
                    current.serial_no.clone()
                },
                user: imp.user.clone(),
                pass: imp.pass.clone(),
                preset: if should_migrate_to_sdk {
                    DvrPreset::HikvisionSdk
                } else {
                    current.preset
                },
                custom_sub_template: current.custom_sub_template.clone(),
                custom_main_template: current.custom_main_template.clone(),
            };
            dvrs[idx] = normalize_dvr(merged, idx);
            updated += 1;
        } else {
            let idx = dvrs.len();
            dvrs.push(normalize_dvr(imp.clone(), idx));
            added += 1;
        }
    }

    MergeResult {
        dvrs,
        added,
        updated,
    }
}

pub fn default_config_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        if !appdata.is_empty() {
            return PathBuf::from(appdata).join("monitor-pdv");
        }
    }
    PathBuf::from(".").join("monitor-pdv-config")
}

#[derive(Debug, Clone)]
pub struct ConfigStore {
    config_dir: PathBuf,
    config_path: PathBuf,
    backup_path: PathBuf,
    tmp_path: PathBuf,
    config: AppConfig,
}

impl ConfigStore {
    pub fn new(config_dir: impl Into<PathBuf>) -> Self {
        let dir = config_dir.into();
        let config_path = dir.join("config.json");
        let backup_path = dir.join("config.backup.json");
        let tmp_path = dir.join("config.json.tmp");
        Self {
            config_dir: dir,
            config_path,
            backup_path,
            tmp_path,
            config: AppConfig::default(),
        }
    }

    pub fn config_path(&self) -> &Path {
        &self.config_path
    }

    pub fn backup_path(&self) -> &Path {
        &self.backup_path
    }

    pub fn load_readonly(path: &Path) -> Result<AppConfig, ConfigError> {
        let text = fs::read_to_string(path).map_err(|source| ConfigError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let parsed: AppConfig = serde_json::from_str(&text)?;
        Ok(normalize_config(parsed))
    }

    pub fn load(&mut self) -> Result<AppConfig, ConfigError> {
        fs::create_dir_all(&self.config_dir).map_err(|source| ConfigError::Io {
            path: self.config_dir.clone(),
            source,
        })?;

        if let Ok(parsed) = Self::load_readonly(&self.config_path) {
            self.config = parsed;
            return Ok(self.config.clone());
        }

        if let Ok(backup) = Self::load_readonly(&self.backup_path) {
            self.config = backup.clone();
            let _ = self.save(backup);
            return Ok(self.config.clone());
        }

        let default_cfg = AppConfig::default();
        self.save(default_cfg)?;
        Ok(self.config.clone())
    }

    pub fn get(&self) -> AppConfig {
        self.config.clone()
    }

    pub fn save(&mut self, next: AppConfig) -> Result<AppConfig, ConfigError> {
        fs::create_dir_all(&self.config_dir).map_err(|source| ConfigError::Io {
            path: self.config_dir.clone(),
            source,
        })?;
        let normalized = normalize_config(next);
        let json = serde_json::to_string_pretty(&normalized)?;

        fs::write(&self.tmp_path, json.as_bytes()).map_err(|source| ConfigError::Io {
            path: self.tmp_path.clone(),
            source,
        })?;
        if self.config_path.exists() {
            let _ = fs::copy(&self.config_path, &self.backup_path);
        }
        // On Windows, rename overwrites only when target doesn't exist in some cases; std::fs::rename uses MoveFileExW with REPLACE_EXISTING.
        fs::rename(&self.tmp_path, &self.config_path).map_err(|source| ConfigError::Io {
            path: self.config_path.clone(),
            source,
        })?;
        self.config = normalized;
        Ok(self.config.clone())
    }

    pub fn get_pdv_by_id(&self, pdv_id: &str) -> Option<&PdvConfig> {
        self.config.pdvs.iter().find(|p| p.id == pdv_id)
    }

    pub fn dvr_map(&self) -> HashMap<String, &DvrConfig> {
        self.config
            .dvrs
            .iter()
            .map(|d| (d.id.clone(), d))
            .collect()
    }
}

/// Groups a PDV into a store key/label matching config.js `getPdvStoreInfo`.
pub fn store_group_key(name: &str) -> String {
    format!("store:{}", name.trim().to_uppercase())
}

pub fn get_pdv_store_info(pdv: &PdvConfig, dvrs: &[DvrConfig]) -> (String, String, String) {
    if !pdv.store.trim().is_empty() {
        let label = pdv.store.trim().to_string();
        let dvr_id = if pdv.camera_mode == CameraMode::Dvr {
            pdv.dvr_id.clone()
        } else {
            String::new()
        };
        return (store_group_key(&label), label, dvr_id);
    }
    if pdv.camera_mode == CameraMode::Dvr && !pdv.dvr_id.is_empty() {
        if let Some(dvr) = dvrs.iter().find(|d| d.id == pdv.dvr_id) {
            return (store_group_key(&dvr.name), dvr.name.clone(), dvr.id.clone());
        }
    }
    let upper = pdv.name.to_uppercase();
    if let Some(rest) = upper.strip_prefix("LOJA ") {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() {
            let label = format!("LOJA {digits}");
            return (store_group_key(&label), label, String::new());
        }
    }
    (
        "other".to_string(),
        "Outros / Sem Loja".to_string(),
        String::new(),
    )
}
