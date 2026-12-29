use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui_wgpu::wgpu;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use monitor_core::{
    build_rtsp_urls, default_config_dir, export_pdvs_to_csv, import_dvrs_from_ivms_csv,
    import_pdvs_from_csv, merge_imported_dvrs, AppConfig, CameraMode, ConfigStore, DvrConfig,
    DvrPreset, GridLayout, HikChannelInfo, PdvConfig, RotationEngine, StreamStatus, TvPublicState,
};
use monitor_gpu::{SharedVideoRegistry, VideoGpuRegistry};
use monitor_media::{test_rtsp_connection, StreamPoolManager, StreamSource};
use monitor_vnc::{test_vnc_connection, VncQuality, VncSession};
use parking_lot::Mutex;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Fullscreen, Window, WindowId};

use crate::platform::{
    apply_autostart, assign_displays, keysym_from_winit, list_displays, load_app_icon_rgba,
    prevent_display_sleep, save_snapshot_png, save_snapshot_png_to_dir,
};
use crate::theme::{apply_config_theme, apply_monitor_theme, ACCENT, BG_CANVAS, TEXT_PRIMARY, TEXT_SECONDARY};
use crate::ui::config_view::{render_config_screen, ConfigAction, ConfigUiState, ProbeStatus};
use crate::ui::focus_view::{render_focus_modal, FocusAction};
use crate::ui::tv_view::{render_tv_screen, PaneRenderData, TvAction, TvCardRenderData};
use crate::ui::update_view::{
    render_update_banner, render_update_modal, UpdateAction, UpdateUiState,
};
use crate::updater::{
    self, DownloadProgress, ReleaseInfo,
};

const UPDATE_INITIAL_DELAY: Duration = Duration::from_secs(5);
const UPDATE_CHECK_INTERVAL: Duration = Duration::from_secs(6 * 3600);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UpdateModalTarget {
    None,
    Tv(WindowId),
    Config,
}

enum AsyncEvent {
    PdvModalTest { ok: bool, msg: String },
    PdvProbeResult {
        pdv_id: String,
        status: ProbeStatus,
        toast: Option<(String, bool)>,
    },
    DvrProbeResult {
        dvr_id: String,
        status: ProbeStatus,
        toast: Option<(String, bool)>,
    },
    DvrChannelsLoaded {
        dvr_id: String,
        channels: Vec<HikChannelInfo>,
        message: String,
        cache: bool,
    },
    UpdateCheckResult(Result<Option<ReleaseInfo>, String>),
    UpdateDownloadReady {
        work_dir: PathBuf,
        extract_dir: PathBuf,
    },
    UpdateInstallFailed(String),
}

struct GpuWindowState {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,
    egui_ctx: egui::Context,
    egui_winit: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    last_pointer_move: Instant,
    cursor_hidden: bool,
}

impl GpuWindowState {
    fn new(
        window: Arc<Window>,
        instance: &wgpu::Instance,
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        shared_registry: SharedVideoRegistry,
    ) -> Result<Self, String> {
        let size = window.inner_size();
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| format!("create_surface falhou: {e}"))?;
        let caps = surface.get_capabilities(adapter);
        let format = if caps.formats.contains(&surface_format) {
            surface_format
        } else {
            caps.formats[0]
        };
        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else if caps.present_modes.contains(&wgpu::PresentMode::Immediate) {
            wgpu::PresentMode::Immediate
        } else if caps.present_modes.contains(&wgpu::PresentMode::AutoNoVsync) {
            wgpu::PresentMode::AutoNoVsync
        } else {
            wgpu::PresentMode::Fifo
        };
        let surface_config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(device, &surface_config);

        let egui_ctx = egui::Context::default();
        apply_monitor_theme(&egui_ctx);
        let egui_winit = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &*window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        let mut egui_renderer = egui_wgpu::Renderer::new(device, format, None, 1, false);
        egui_renderer
            .callback_resources
            .insert(shared_registry);

        Ok(Self {
            window,
            surface,
            surface_config,
            egui_ctx,
            egui_winit,
            egui_renderer,
            last_pointer_move: Instant::now(),
            cursor_hidden: false,
        })
    }

    fn resize(&mut self, device: &wgpu::Device, new_size: PhysicalSize<u32>) {
        if new_size.width == 0 || new_size.height == 0 {
            return;
        }
        self.surface_config.width = new_size.width;
        self.surface_config.height = new_size.height;
        self.surface.configure(device, &self.surface_config);
    }

    fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        run_ui: impl FnMut(&egui::Context),
    ) {
        let raw_input = self.egui_winit.take_egui_input(&self.window);
        let full_output = self.egui_ctx.run(raw_input, run_ui);
        self.egui_winit
            .handle_platform_output(&self.window, full_output.platform_output);

        let clipped_primitives = self
            .egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);

        let screen_desc = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.surface_config.width, self.surface_config.height],
            pixels_per_point: full_output.pixels_per_point,
        };

        let output_frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(device, &self.surface_config);
                return;
            }
            Err(_) => return,
        };

        let view = output_frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("monitor-frame-encoder"),
        });

        for (id, delta) in &full_output.textures_delta.set {
            self.egui_renderer
                .update_texture(device, queue, *id, delta);
        }

        let cmd_bufs = self.egui_renderer.update_buffers(
            device,
            queue,
            &mut encoder,
            &clipped_primitives,
            &screen_desc,
        );

        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("monitor-main-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: BG_CANVAS.r() as f64 / 255.0,
                            g: BG_CANVAS.g() as f64 / 255.0,
                            b: BG_CANVAS.b() as f64 / 255.0,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            let mut pass_static = pass.forget_lifetime();
            self.egui_renderer
                .render(&mut pass_static, &clipped_primitives, &screen_desc);
        }

        for id in &full_output.textures_delta.free {
            self.egui_renderer.free_texture(id);
        }

        let mut submits = cmd_bufs;
        submits.push(encoder.finish());
        queue.submit(submits);
        output_frame.present();
    }
}

struct TvWindowEntry {
    tv_index: usize,
    gpu: GpuWindowState,
    state: TvPublicState,
    focus: Option<FocusSession>,
}

struct FocusSession {
    pdv: PdvConfig,
    view_only: bool,
    paused_before: bool,
    status_text: String,
    vnc: Option<VncSession>,
    vnc_last_gen: u64,
    cam_key: String,
}

struct IdentifyWindowEntry {
    monitor_idx: usize,
    resolution: String,
    gpu: GpuWindowState,
    expires_at: Instant,
}

struct TrayBundle {
    _tray: TrayIcon,
    id_config: tray_icon::menu::MenuId,
    id_relaunch: tray_icon::menu::MenuId,
    id_identify: tray_icon::menu::MenuId,
    id_pause: tray_icon::menu::MenuId,
    id_check_update: tray_icon::menu::MenuId,
    id_quit: tray_icon::menu::MenuId,
}

pub struct MonitorPdvApp {
    test_startup: bool,
    test_frames_left: u32,
    rt: tokio::runtime::Runtime,
    config_store: ConfigStore,
    config: AppConfig,
    rotation: RotationEngine,
    stream_pool: StreamPoolManager,
    vnc_pool: HashMap<String, (String, VncSession)>, // pdv_id -> (conn_key, session)
    vnc_last_gen: HashMap<String, u64>,
    cam_keys_by_pdv: HashMap<String, (String, String)>, // pdv_id -> (conn_key, stream_key)

    gpu_instance: Option<wgpu::Instance>,
    gpu_adapter: Option<wgpu::Adapter>,
    gpu_device: Option<wgpu::Device>,
    gpu_queue: Option<wgpu::Queue>,
    surface_format: wgpu::TextureFormat,
    shared_registry: Option<SharedVideoRegistry>,

    tv_windows: HashMap<WindowId, TvWindowEntry>,
    config_window: Option<(WindowId, GpuWindowState)>,
    config_ui: Option<ConfigUiState>,
    identify_windows: HashMap<WindowId, IdentifyWindowEntry>,

    tray: Option<TrayBundle>,
    _hotkey_mgr: Option<GlobalHotKeyManager>,
    config_hotkey_id: Option<u32>,

    async_tx: mpsc::Sender<AsyncEvent>,
    async_rx: mpsc::Receiver<AsyncEvent>,
    last_tick: Instant,
    last_render_tick: Instant,
    startup_done: bool,
    pending_relaunch_tvs: bool,
    pending_open_config: bool,
    pending_identify: bool,
    update_state: UpdateUiState,
    update_banner_dismissed: bool,
    update_modal_target: UpdateModalTarget,
    update_check_manual: bool,
    next_update_check: Option<Instant>,
    pending_update_exit: bool,
    exit_code: i32,
}

impl MonitorPdvApp {
    pub fn new(test_startup: bool) -> Result<Self, String> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .map_err(|e| format!("Falha ao criar runtime tokio: {e}"))?;

        let cfg_dir = default_config_dir();
        let mut config_store = ConfigStore::new(&cfg_dir);
        let config = if test_startup {
            // Never modify the user's real config during startup smoke tests.
            let real_path = cfg_dir.join("config.json");
            if real_path.exists() {
                ConfigStore::load_readonly(&real_path).unwrap_or_default()
            } else {
                AppConfig::default()
            }
        } else {
            config_store.load().unwrap_or_default()
        };

        let mut rotation = RotationEngine::new();
        rotation.configure(&config);

        let (async_tx, async_rx) = mpsc::channel();

        Ok(Self {
            test_startup,
            test_frames_left: 6,
            rt,
            config_store,
            config,
            rotation,
            stream_pool: StreamPoolManager::new(),
            vnc_pool: HashMap::new(),
            vnc_last_gen: HashMap::new(),
            cam_keys_by_pdv: HashMap::new(),
            gpu_instance: None,
            gpu_adapter: None,
            gpu_device: None,
            gpu_queue: None,
            surface_format: wgpu::TextureFormat::Bgra8Unorm,
            shared_registry: None,
            tv_windows: HashMap::new(),
            config_window: None,
            config_ui: None,
            identify_windows: HashMap::new(),
            tray: None,
            _hotkey_mgr: None,
            config_hotkey_id: None,
            async_tx,
            async_rx,
            last_tick: Instant::now(),
            last_render_tick: Instant::now(),
            startup_done: false,
            pending_relaunch_tvs: false,
            pending_open_config: false,
            pending_identify: false,
            update_state: UpdateUiState::Idle,
            update_banner_dismissed: false,
            update_modal_target: UpdateModalTarget::None,
            update_check_manual: false,
            next_update_check: if test_startup {
                None
            } else {
                Some(Instant::now() + UPDATE_INITIAL_DELAY)
            },
            pending_update_exit: false,
            exit_code: 0,
        })
    }

    pub fn exit_code(&self) -> i32 {
        self.exit_code
    }

    fn ensure_gpu(&mut self) -> Result<(), String> {
        if self.gpu_device.is_some() {
            return Ok(());
        }
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .or_else(|| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: true,
            }))
        })
        .ok_or_else(|| "Nenhum adaptador GPU compatível encontrado".to_string())?;

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("monitor-pdv-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::MemoryUsage,
            },
            None,
        ))
        .map_err(|e| format!("Falha ao inicializar GPU: {e}"))?;

        let format = wgpu::TextureFormat::Bgra8Unorm;
        let registry = Arc::new(Mutex::new(VideoGpuRegistry::new(&device, format)));

        self.gpu_instance = Some(instance);
        self.gpu_adapter = Some(adapter);
        self.gpu_device = Some(device);
        self.gpu_queue = Some(queue);
        self.surface_format = format;
        self.shared_registry = Some(registry);
        Ok(())
    }

    fn make_window_icon() -> Option<winit::window::Icon> {
        let (rgba, w, h) = load_app_icon_rgba()?;
        winit::window::Icon::from_rgba(rgba, w, h).ok()
    }

    fn init_tray_and_hotkey(&mut self) {
        if self.test_startup {
            return;
        }
        let menu = Menu::new();
        let i_cfg = MenuItem::new("Abrir Configurações (F2)", true, None);
        let i_rel = MenuItem::new("Reabrir Telas das TVs", true, None);
        let i_id = MenuItem::new("Identificar Monitores", true, None);
        let i_pause = MenuItem::new("Pausar / Retomar Rotação", true, None);
        let i_update = MenuItem::new("Verificar Atualizações", true, None);
        let i_quit = MenuItem::new("Sair", true, None);
        let _ = menu.append(&i_cfg);
        let _ = menu.append(&i_rel);
        let _ = menu.append(&i_id);
        let _ = menu.append(&i_pause);
        let _ = menu.append(&i_update);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&i_quit);

        let icon = load_app_icon_rgba()
            .and_then(|(rgba, w, h)| Icon::from_rgba(rgba, w, h).ok());
        if let Some(icon) = icon {
            if let Ok(tray) = TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_tooltip("MonitorPDV — Monitoramento de Caixas")
                .with_icon(icon)
                .build()
            {
                self.tray = Some(TrayBundle {
                    _tray: tray,
                    id_config: i_cfg.id().clone(),
                    id_relaunch: i_rel.id().clone(),
                    id_identify: i_id.id().clone(),
                    id_pause: i_pause.id().clone(),
                    id_check_update: i_update.id().clone(),
                    id_quit: i_quit.id().clone(),
                });
            }
        }

        if let Ok(hk_mgr) = GlobalHotKeyManager::new() {
            let hk = HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::F2);
            let hk_id = hk.id();
            if hk_mgr.register(hk).is_ok() {
                self._hotkey_mgr = Some(hk_mgr);
                self.config_hotkey_id = Some(hk_id);
            }
        }
    }

    fn open_tv_windows(&mut self, event_loop: &ActiveEventLoop) {
        self.tv_windows.clear();
        let displays = list_displays();
        let assignments = assign_displays(&self.config, &displays);
        let tv_count = self.config.general.tv_count.max(1);
        let single_tile =
            displays.len() == 1 && tv_count > 1 && self.config.general.simulate_missing_tvs;

        let instance = self.gpu_instance.as_ref().unwrap();
        let adapter = self.gpu_adapter.as_ref().unwrap();
        let device = self.gpu_device.as_ref().unwrap();
        let registry = self.shared_registry.as_ref().unwrap().clone();
        let icon = Self::make_window_icon();
        let winit_monitors: Vec<_> = event_loop.available_monitors().collect();

        for (tv_index, assign_opt) in assignments.into_iter().enumerate() {
            let Some(assign) = assign_opt else {
                continue;
            };
            let tv_cfg = self.config.tvs.get(tv_index);
            let label = tv_cfg
                .map(|t| t.label.as_str())
                .unwrap_or("TV");
            let disp = assign.display;
            let should_fs = self.config.general.fullscreen && assign.dedicated && !single_tile && !self.test_startup;

            let (x, y, w, h) = if self.test_startup {
                (disp.work_x + 40, disp.work_y + 40, 960, 540)
            } else if should_fs {
                (disp.x, disp.y, disp.width, disp.height)
            } else if !assign.dedicated && displays.len() > 1 {
                let ww = (disp.work_w as f32 * 0.72).min(960.0) as u32;
                let hh = (disp.work_h as f32 * 0.72).min(600.0) as u32;
                (
                    disp.work_x + ((disp.work_w.saturating_sub(ww)) / 2) as i32,
                    disp.work_y + ((disp.work_h.saturating_sub(hh)) / 2) as i32,
                    ww,
                    hh,
                )
            } else {
                let cols = if tv_count <= 2 {
                    tv_count
                } else {
                    tv_count.div_ceil(2)
                };
                let rows = tv_count.div_ceil(cols);
                let col = tv_index % cols;
                let row = tv_index / cols;
                let cell_w = disp.work_w / cols as u32;
                let cell_h = disp.work_h / rows as u32;
                (
                    disp.work_x + (col as u32 * cell_w) as i32 + 4,
                    disp.work_y + (row as u32 * cell_h) as i32 + 4,
                    cell_w.saturating_sub(8).max(480),
                    cell_h.saturating_sub(8).max(320),
                )
            };

            let mut attrs = Window::default_attributes()
                .with_title(format!("MonitorPDV — {label}"))
                .with_position(PhysicalPosition::new(x, y))
                .with_inner_size(PhysicalSize::new(w, h))
                .with_decorations(!should_fs)
                .with_visible(!self.test_startup);
            if let Some(ic) = icon.clone() {
                attrs = attrs.with_window_icon(Some(ic));
            }
            if should_fs {
                let target_mon = winit_monitors
                    .iter()
                    .find(|m| {
                        let p = m.position();
                        p.x == disp.x && p.y == disp.y
                    })
                    .cloned();
                attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(target_mon)));
            }

            let Ok(win) = event_loop.create_window(attrs) else {
                continue;
            };
            let win_arc = Arc::new(win);
            let wid = win_arc.id();
            let Ok(gpu) = GpuWindowState::new(
                win_arc,
                instance,
                adapter,
                device,
                self.surface_format,
                registry.clone(),
            ) else {
                continue;
            };
            let Some(state) = self.rotation.get_tv_state(tv_index) else {
                continue;
            };
            self.tv_windows.insert(
                wid,
                TvWindowEntry {
                    tv_index,
                    gpu,
                    state,
                    focus: None,
                },
            );
            if self.test_startup && self.tv_windows.len() >= 2 {
                break;
            }
        }

        self.sync_active_media_pool();
    }

    fn open_config_window(&mut self, event_loop: &ActiveEventLoop) {
        if let Some((_, ref cfg_gpu)) = self.config_window {
            cfg_gpu.window.focus_window();
            return;
        }
        let instance = self.gpu_instance.as_ref().unwrap();
        let adapter = self.gpu_adapter.as_ref().unwrap();
        let device = self.gpu_device.as_ref().unwrap();
        let registry = self.shared_registry.as_ref().unwrap().clone();

        let displays = list_displays();
        let (win_w, win_h, min_w, min_h, win_pos) = if let Some(d) = displays
            .iter()
            .find(|d| d.primary)
            .or_else(|| displays.first())
        {
            let max_w = d.work_w.saturating_sub(48).max(800);
            let max_h = d.work_h.saturating_sub(72).max(520);
            let w = 1240u32.min(max_w);
            let h = 760u32.min(max_h);
            let min_w = 900u32.min(w);
            let min_h = 540u32.min(h);
            let pos_x = d.work_x + (d.work_w.saturating_sub(w + 16) / 2) as i32;
            let pos_y = d.work_y + (d.work_h.saturating_sub(h + 42) / 2) as i32;
            (w, h, min_w, min_h, Some(PhysicalPosition::new(pos_x, pos_y)))
        } else {
            (1180, 700, 900, 540, None)
        };

        let mut attrs = Window::default_attributes()
            .with_title("MonitorPDV — Configurações")
            .with_inner_size(PhysicalSize::new(win_w, win_h))
            .with_min_inner_size(PhysicalSize::new(min_w, min_h))
            .with_visible(!self.test_startup);
        if let Some(pos) = win_pos {
            attrs = attrs.with_position(pos);
        }
        if let Some(ic) = Self::make_window_icon() {
            attrs = attrs.with_window_icon(Some(ic));
        }

        let Ok(win) = event_loop.create_window(attrs) else {
            return;
        };
        let win_arc = Arc::new(win);
        let wid = win_arc.id();
        let Ok(gpu) = GpuWindowState::new(
            win_arc,
            instance,
            adapter,
            device,
            self.surface_format,
            registry,
        ) else {
            return;
        };
        apply_config_theme(&gpu.egui_ctx);

        self.config_ui = Some(ConfigUiState::new(self.config.clone(), displays));
        self.config_window = Some((wid, gpu));
    }

    fn open_identify_windows(&mut self, event_loop: &ActiveEventLoop) {
        self.identify_windows.clear();
        let displays = list_displays();
        let instance = self.gpu_instance.as_ref().unwrap();
        let adapter = self.gpu_adapter.as_ref().unwrap();
        let device = self.gpu_device.as_ref().unwrap();
        let registry = self.shared_registry.as_ref().unwrap().clone();
        let expires_at = Instant::now() + Duration::from_secs(4);

        for d in displays {
            let bw = 340u32;
            let bh = 210u32;
            let x = d.x + ((d.width.saturating_sub(bw)) / 2) as i32;
            let y = d.y + ((d.height.saturating_sub(bh)) / 2) as i32;
            let attrs = Window::default_attributes()
                .with_title(format!("Monitor {}", d.index))
                .with_position(PhysicalPosition::new(x, y))
                .with_inner_size(PhysicalSize::new(bw, bh))
                .with_decorations(false)
                .with_window_level(winit::window::WindowLevel::AlwaysOnTop)
                .with_resizable(false);
            if let Ok(win) = event_loop.create_window(attrs) {
                let win_arc = Arc::new(win);
                let wid = win_arc.id();
                if let Ok(gpu) = GpuWindowState::new(
                    win_arc,
                    instance,
                    adapter,
                    device,
                    self.surface_format,
                    registry.clone(),
                ) {
                    self.identify_windows.insert(
                        wid,
                        IdentifyWindowEntry {
                            monitor_idx: d.index,
                            resolution: format!("{}×{}", d.width, d.height),
                            gpu,
                            expires_at,
                        },
                    );
                }
            }
        }
    }

    fn sync_active_media_pool(&mut self) {
        if self.test_startup {
            return;
        }
        let mut visible_ids: HashSet<String> = HashSet::new();
        let mut keep_ids: HashSet<String> = HashSet::new();
        let mut pdv_map: HashMap<String, (PdvConfig, String)> = HashMap::new();
        let keep_alive = self.config.general.keep_streams_alive;

        for entry in self.tv_windows.values() {
            let focus_open = entry.focus.is_some();
            for p in &entry.state.pdvs {
                let ck = entry
                    .state
                    .connection_keys
                    .get(&p.id)
                    .cloned()
                    .unwrap_or_default();
                if !focus_open {
                    visible_ids.insert(p.id.clone());
                }
                keep_ids.insert(p.id.clone());
                pdv_map.insert(p.id.clone(), (p.clone(), ck));
            }
            if keep_alive {
                for p in &entry.state.next_page_pdvs {
                    let ck = entry
                        .state
                        .connection_keys
                        .get(&p.id)
                        .cloned()
                        .unwrap_or_default();
                    keep_ids.insert(p.id.clone());
                    pdv_map.entry(p.id.clone()).or_insert((p.clone(), ck));
                }
            }
        }

        let cam_res = self.config.general.camera_resolution;
        let cam_fps = self.config.general.camera_fps.clamp(1, 30);
        let vnc_res = self.config.general.vnc_resolution;
        let vnc_fps = self.config.general.vnc_fps.clamp(1, 30);
        let vnc_quality = VncQuality {
            jpeg_quality: vnc_res.jpeg_quality(),
            compression: vnc_res.compression_level(),
        };
        let vnc_ck_for = |ck: &str| format!("{ck}|{}", vnc_res.as_key());

        // Remove stale VNC sessions
        let stale_vnc: Vec<String> = self
            .vnc_pool
            .iter()
            .filter(|(id, (ck, _))| match pdv_map.get(*id) {
                Some((_, new_ck)) => vnc_ck_for(new_ck) != *ck || !keep_ids.contains(*id),
                None => true,
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in stale_vnc {
            self.vnc_pool.remove(&id);
            self.vnc_last_gen.remove(&id);
        }
        // Remove stale camera streams
        let mut active_cam_keys: HashSet<String> = HashSet::new();
        for entry in self.tv_windows.values() {
            if let Some(f) = &entry.focus {
                if !f.cam_key.is_empty() {
                    active_cam_keys.insert(f.cam_key.clone());
                }
            }
        }

        self.cam_keys_by_pdv.retain(|id, (ck, _)| match pdv_map.get(id) {
            Some((_, new_ck)) => new_ck == ck && keep_ids.contains(id),
            None => false,
        });

        let _guard = self.rt.enter();
        for (id, (pdv, ck)) in pdv_map {
            let is_hidden = !visible_ids.contains(&id);

            // VNC session
            if !pdv.vnc_host.trim().is_empty() {
                if let Some((_, sess)) = self.vnc_pool.get(&id) {
                    sess.set_hidden(is_hidden);
                    sess.set_max_fps(vnc_fps);
                } else {
                    let vnc_ck = vnc_ck_for(&ck);
                    let sess = VncSession::spawn_with_options(
                        pdv.vnc_host.clone(),
                        pdv.vnc_port,
                        pdv.vnc_password.clone(),
                        true,
                        is_hidden,
                        vnc_quality,
                        vnc_fps,
                    );
                    self.vnc_pool.insert(id.clone(), (vnc_ck, sess));
                }
            }

            // Camera stream (uses global resolution & FPS)
            let cam_key = format!("cam:{id}:{}", cam_res.as_key());
            active_cam_keys.insert(cam_key.clone());
            let source = StreamSource::from_pdv(&pdv, &self.config.dvrs, cam_res.uses_main_stream());
            self.stream_pool.ensure_stream(
                cam_key.clone(),
                source,
                is_hidden,
                cam_fps,
                cam_res.max_width(),
            );
            self.cam_keys_by_pdv.insert(id, (ck, cam_key));
        }

        let existing_keys = self.stream_pool.keys();
        for k in existing_keys {
            if !active_cam_keys.contains(&k) {
                self.stream_pool.remove_stream(&k);
            }
        }

        if let Some(shared) = &self.shared_registry {
            let mut gpu_keep = active_cam_keys;
            for id in self.vnc_pool.keys() {
                gpu_keep.insert(format!("vnc:{id}"));
            }
            for entry in self.tv_windows.values() {
                if let Some(f) = &entry.focus {
                    gpu_keep.insert(format!("focus:vnc:{}", f.pdv.id));
                }
            }
            shared.lock().retain_slots(&gpu_keep);
        }
    }

    fn apply_rotation_updates(&mut self, updates: Vec<TvPublicState>) {
        if updates.is_empty() {
            return;
        }
        let mut need_media_sync = false;
        for u in updates {
            for entry in self.tv_windows.values_mut() {
                if entry.tv_index == u.tv_index {
                    if u.page_changed || entry.state.config_revision != u.config_revision {
                        need_media_sync = true;
                    }
                    entry.state = u.clone();
                }
            }
        }
        if need_media_sync {
            self.sync_active_media_pool();
        }
    }

    fn save_and_apply_config(&mut self, next: AppConfig) -> Result<(), String> {
        let layout_changed = next.general.tv_count != self.config.general.tv_count
            || next.general.fullscreen != self.config.general.fullscreen
            || next.general.simulate_missing_tvs != self.config.general.simulate_missing_tvs
            || next.tvs.iter().map(|t| t.display_id).collect::<Vec<_>>()
                != self.config.tvs.iter().map(|t| t.display_id).collect::<Vec<_>>();
        let saved = self
            .config_store
            .save(next)
            .map_err(|e| format!("Falha ao salvar config: {e}"))?;
        self.config = saved.clone();
        apply_autostart(self.config.general.auto_start_windows);
        let updates = self.rotation.configure(&self.config);
        self.apply_rotation_updates(updates);
        if layout_changed {
            self.pending_relaunch_tvs = true;
        }
        if let Some(ui) = &mut self.config_ui {
            ui.draft = saved;
            ui.set_toast("Configurações salvas e aplicadas nas TVs!", false);
        }
        self.sync_active_media_pool();
        Ok(())
    }

    fn handle_config_actions(&mut self, actions: Vec<ConfigAction>) {
        for action in actions {
            match action {
                ConfigAction::SaveAndApply => {
                    if let Some(ui) = &self.config_ui {
                        let draft = ui.draft.clone();
                        if let Err(e) = self.save_and_apply_config(draft) {
                            if let Some(ui) = &mut self.config_ui {
                                ui.set_toast(e, true);
                            }
                        }
                    }
                }
                ConfigAction::RelaunchTvs => {
                    self.pending_relaunch_tvs = true;
                }
                ConfigAction::RefreshDisplays => {
                    let displays = list_displays();
                    let count = displays.len();
                    if let Some(ui) = &mut self.config_ui {
                        ui.displays = displays;
                        ui.set_toast(format!("{count} monitor(es) detectado(s)."), false);
                    }
                }
                ConfigAction::IdentifyDisplays => {
                    self.pending_identify = true;
                }
                ConfigAction::ExportJson => {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("monitorpdv-config.json")
                        .add_filter("JSON", &["json"])
                        .save_file()
                    {
                        match serde_json::to_string_pretty(&self.config) {
                            Ok(json) => match std::fs::write(&path, json) {
                                Ok(()) => {
                                    if let Some(ui) = &mut self.config_ui {
                                        ui.set_toast(
                                            format!("Configuração exportada: {}", path.display()),
                                            false,
                                        );
                                    }
                                }
                                Err(e) => {
                                    if let Some(ui) = &mut self.config_ui {
                                        ui.set_toast(format!("Erro salvando JSON: {e}"), true);
                                    }
                                }
                            },
                            Err(e) => {
                                if let Some(ui) = &mut self.config_ui {
                                    ui.set_toast(format!("Erro serializando JSON: {e}"), true);
                                }
                            }
                        }
                    }
                }
                ConfigAction::ImportJson => {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("JSON", &["json"])
                        .pick_file()
                    {
                        match ConfigStore::load_readonly(&path) {
                            Ok(parsed) => {
                                if let Err(e) = self.save_and_apply_config(parsed) {
                                    if let Some(ui) = &mut self.config_ui {
                                        ui.set_toast(e, true);
                                    }
                                }
                            }
                            Err(e) => {
                                if let Some(ui) = &mut self.config_ui {
                                    ui.set_toast(format!("Erro ao importar JSON: {e}"), true);
                                }
                            }
                        }
                    }
                }
                ConfigAction::ExportCsv => {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("pdvs-monitorpdv.csv")
                        .add_filter("CSV", &["csv"])
                        .save_file()
                    {
                        let csv = format!(
                            "\u{FEFF}{}",
                            export_pdvs_to_csv(&self.config.pdvs, &self.config.dvrs)
                        );
                        match std::fs::write(&path, csv) {
                            Ok(()) => {
                                if let Some(ui) = &mut self.config_ui {
                                    ui.set_toast(format!("CSV exportado: {}", path.display()), false);
                                }
                            }
                            Err(e) => {
                                if let Some(ui) = &mut self.config_ui {
                                    ui.set_toast(format!("Erro ao salvar CSV: {e}"), true);
                                }
                            }
                        }
                    }
                }
                ConfigAction::ImportCsv => {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("CSV", &["csv"])
                        .pick_file()
                    {
                        match std::fs::read_to_string(&path) {
                            Ok(raw) => {
                                let imported = import_pdvs_from_csv(&raw, &self.config.dvrs);
                                if imported.is_empty() {
                                    if let Some(ui) = &mut self.config_ui {
                                        ui.set_toast("Nenhum PDV válido no CSV.", true);
                                    }
                                } else {
                                    let mut next = self.config.clone();
                                    let n = imported.len();
                                    next.pdvs = imported;
                                    match self.save_and_apply_config(next) {
                                        Ok(()) => {
                                            if let Some(ui) = &mut self.config_ui {
                                                ui.set_toast(format!("{n} PDV(s) importados!"), false);
                                            }
                                        }
                                        Err(e) => {
                                            if let Some(ui) = &mut self.config_ui {
                                                ui.set_toast(e, true);
                                            }
                                        }
                                    }
                                }
                            }
                            Err(e) => {
                                if let Some(ui) = &mut self.config_ui {
                                    ui.set_toast(format!("Erro lendo CSV: {e}"), true);
                                }
                            }
                        }
                    }
                }
                ConfigAction::ImportIvmsCsv => {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("CSV", &["csv"])
                        .pick_file()
                    {
                        match std::fs::read_to_string(&path) {
                            Ok(raw) => match import_dvrs_from_ivms_csv(&raw) {
                                Ok(imported) if !imported.is_empty() => {
                                    let mut next = self.config.clone();
                                    let merged = merge_imported_dvrs(&next.dvrs, &imported);
                                    next.dvrs = merged.dvrs;
                                    match self.save_and_apply_config(next) {
                                        Ok(()) => {
                                            if let Some(ui) = &mut self.config_ui {
                                                ui.set_toast(
                                                    format!(
                                                        "iVMS-4200 importado: {} novo(s), {} atualizado(s) no modo Hikvision SDK.",
                                                        merged.added, merged.updated
                                                    ),
                                                    false,
                                                );
                                            }
                                        }
                                        Err(e) => {
                                            if let Some(ui) = &mut self.config_ui {
                                                ui.set_toast(e, true);
                                            }
                                        }
                                    }
                                }
                                Ok(_) => {
                                    if let Some(ui) = &mut self.config_ui {
                                        ui.set_toast("Nenhum DVR válido encontrado no CSV do iVMS-4200.", true);
                                    }
                                }
                                Err(e) => {
                                    if let Some(ui) = &mut self.config_ui {
                                        ui.set_toast(e.to_string(), true);
                                    }
                                }
                            },
                            Err(e) => {
                                if let Some(ui) = &mut self.config_ui {
                                    ui.set_toast(format!("Erro lendo CSV: {e}"), true);
                                }
                            }
                        }
                    }
                }
                ConfigAction::CheckUpdates => {
                    self.update_modal_target = UpdateModalTarget::Config;
                    self.start_update_check(true);
                }
                ConfigAction::OpenUpdateModal => {
                    self.update_modal_target = UpdateModalTarget::Config;
                }
                ConfigAction::TestPdv { pdv, silent } => {
                    if self.test_startup && silent {
                        continue;
                    }
                    let dvrs = self
                        .config_ui
                        .as_ref()
                        .map(|u| u.draft.dvrs.clone())
                        .unwrap_or_else(|| self.config.dvrs.clone());
                    let hik = self.stream_pool.hik.clone();
                    let tx = self.async_tx.clone();
                    self.rt.spawn(async move {
                        let vnc_res = test_vnc_connection(&pdv.vnc_host, pdv.vnc_port).await;
                        let (cam_ok, cam_msg) = probe_camera(&pdv, &dvrs, hik).await;
                        let detail = if pdv.camera_mode == CameraMode::None {
                            format!("VNC: {}", vnc_res.message)
                        } else {
                            format!("VNC: {} | CAM: {cam_msg}", vnc_res.message)
                        };
                        let (status, all_ok) = if pdv.camera_mode == CameraMode::None {
                            if vnc_res.ok {
                                (ProbeStatus::Online(detail.clone()), true)
                            } else {
                                (ProbeStatus::Offline(detail.clone()), false)
                            }
                        } else if vnc_res.ok && cam_ok {
                            (ProbeStatus::Online(detail.clone()), true)
                        } else if vnc_res.ok || cam_ok {
                            (ProbeStatus::Partial(detail.clone()), false)
                        } else {
                            (ProbeStatus::Offline(detail.clone()), false)
                        };
                        let toast = if silent {
                            None
                        } else {
                            let vnc_short = if vnc_res.ok {
                                "VNC OK".to_string()
                            } else {
                                format!("VNC erro ({})", vnc_res.message)
                            };
                            let summary = if pdv.camera_mode == CameraMode::None {
                                format!("{} — {vnc_short}", pdv.name)
                            } else {
                                let cam_short = if cam_ok {
                                    "CAM OK".to_string()
                                } else {
                                    format!("CAM erro ({cam_msg})")
                                };
                                format!("{} — {vnc_short} | {cam_short}", pdv.name)
                            };
                            Some((summary, !all_ok))
                        };
                        let _ = tx.send(AsyncEvent::PdvProbeResult {
                            pdv_id: pdv.id,
                            status,
                            toast,
                        });
                    });
                }
                ConfigAction::TestPdvModalVnc { host, port } => {
                    let tx = self.async_tx.clone();
                    self.rt.spawn(async move {
                        let res = test_vnc_connection(&host, port).await;
                        let _ = tx.send(AsyncEvent::PdvModalTest {
                            ok: res.ok,
                            msg: res.message,
                        });
                    });
                }
                ConfigAction::TestPdvModalCam { pdv } => {
                    let dvrs = self
                        .config_ui
                        .as_ref()
                        .map(|u| u.draft.dvrs.clone())
                        .unwrap_or_else(|| self.config.dvrs.clone());
                    let hik = self.stream_pool.hik.clone();
                    let tx = self.async_tx.clone();
                    self.rt.spawn(async move {
                        let (ok, msg) = probe_camera(&pdv, &dvrs, hik).await;
                        let _ = tx.send(AsyncEvent::PdvModalTest { ok, msg });
                    });
                }
                ConfigAction::TestDvr { dvr, silent } => {
                    if self.test_startup && silent {
                        continue;
                    }
                    let hik = self.stream_pool.hik.clone();
                    let tx = self.async_tx.clone();
                    self.rt.spawn(async move {
                        let (ok, msg) = if dvr.preset == DvrPreset::HikvisionSdk {
                            let res = hik.test_dvr(&dvr, 6000).await;
                            (res.ok, res.message)
                        } else {
                            let dummy = PdvConfig {
                                camera_mode: CameraMode::Dvr,
                                dvr_id: dvr.id.clone(),
                                dvr_channel: 1,
                                ..Default::default()
                            };
                            let urls = build_rtsp_urls(&dummy, std::slice::from_ref(&dvr));
                            let res = test_rtsp_connection(&urls.sub_url).await;
                            (res.ok, res.message)
                        };
                        let status = if ok {
                            ProbeStatus::Online(msg.clone())
                        } else {
                            ProbeStatus::Offline(msg.clone())
                        };
                        let toast = if silent {
                            None
                        } else if ok {
                            Some((format!("{} — DVR online", dvr.name), false))
                        } else {
                            Some((format!("{} — {msg}", dvr.name), true))
                        };
                        let _ = tx.send(AsyncEvent::DvrProbeResult {
                            dvr_id: dvr.id,
                            status,
                            toast,
                        });
                    });
                }
                ConfigAction::LoadDvrChannels { dvr, force: _ } => {
                    let hik = self.stream_pool.hik.clone();
                    let tx = self.async_tx.clone();
                    self.rt.spawn(async move {
                        let (channels, message, cache) = if dvr.preset == DvrPreset::HikvisionSdk {
                            let res = hik.test_dvr(&dvr, 6000).await;
                            if res.ok && !res.channels.is_empty() {
                                let n = res.channels.len();
                                (res.channels, format!("{n} câmera(s) encontrada(s) no DVR"), true)
                            } else if res.ok {
                                let total = (res.analog_channels + res.ip_channels).clamp(1, 256);
                                (default_channels(total), format!("{total} canal(is) detectado(s)"), true)
                            } else {
                                (default_channels(32), format!("DVR indisponível ({})", res.message), false)
                            }
                        } else {
                            (default_channels(32), "Lista padrão (canais 1–32)".to_string(), false)
                        };
                        let _ = tx.send(AsyncEvent::DvrChannelsLoaded {
                            dvr_id: dvr.id,
                            channels,
                            message,
                            cache,
                        });
                    });
                }
            }
        }
    }

    fn drain_async_events(&mut self) {
        while let Ok(ev) = self.async_rx.try_recv() {
            match ev {
                AsyncEvent::PdvModalTest { ok, msg } => {
                    if let Some(ui) = &mut self.config_ui {
                        if let Some(m) = &mut ui.pdv_modal {
                            m.test_output = Some((ok, msg));
                        }
                    }
                }
                AsyncEvent::PdvProbeResult {
                    pdv_id,
                    status,
                    toast,
                } => {
                    if let Some(ui) = &mut self.config_ui {
                        ui.pdv_status.insert(pdv_id, status);
                        if let Some((msg, is_error)) = toast {
                            ui.set_toast(msg, is_error);
                        }
                    }
                }
                AsyncEvent::DvrProbeResult {
                    dvr_id,
                    status,
                    toast,
                } => {
                    if let Some(ui) = &mut self.config_ui {
                        ui.dvr_status.insert(dvr_id, status);
                        if let Some((msg, is_error)) = toast {
                            ui.set_toast(msg, is_error);
                        }
                    }
                }
                AsyncEvent::DvrChannelsLoaded {
                    dvr_id,
                    channels,
                    message,
                    cache,
                } => {
                    if let Some(ui) = &mut self.config_ui {
                        if cache {
                            ui.dvr_channels_cache
                                .insert(dvr_id.clone(), (channels, message.clone()));
                        }
                        if let Some(m) = &mut ui.pdv_modal {
                            if m.draft.dvr_id == dvr_id {
                                m.channel_status = message;
                            }
                        }
                    }
                }
                AsyncEvent::UpdateCheckResult(res) => {
                    let manual = self.update_check_manual;
                    self.update_check_manual = false;
                    match res {
                        Ok(Some(info)) => {
                            let new_tag = info.tag_name.clone();
                            let prev_tag = match &self.update_state {
                                UpdateUiState::Available(old) => Some(old.tag_name.clone()),
                                _ => None,
                            };
                            if prev_tag.as_deref() != Some(new_tag.as_str()) || manual {
                                self.update_banner_dismissed = false;
                            }
                            log::info!("Atualização disponível: {new_tag}");
                            self.update_state = UpdateUiState::Available(info);
                        }
                        Ok(None) => {
                            if manual {
                                self.update_state = UpdateUiState::UpToDate;
                                if let Some(ui) = &mut self.config_ui {
                                    ui.set_toast(
                                        format!(
                                            "Você já está na versão mais recente (v{}).",
                                            updater::CURRENT_VERSION
                                        ),
                                        false,
                                    );
                                }
                            } else {
                                self.update_state = UpdateUiState::Idle;
                            }
                        }
                        Err(err) => {
                            if manual {
                                self.update_state = UpdateUiState::Error(err.clone());
                                if let Some(ui) = &mut self.config_ui {
                                    ui.set_toast(format!("Erro ao verificar atualização: {err}"), true);
                                }
                            } else {
                                log::warn!("Falha ao verificar atualizações no GitHub: {err}");
                                self.update_state = UpdateUiState::Idle;
                            }
                        }
                    }
                }
                AsyncEvent::UpdateDownloadReady {
                    work_dir,
                    extract_dir,
                } => {
                    self.update_state = UpdateUiState::Applying;
                    let install_dir = std::env::current_exe()
                        .ok()
                        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
                    let Some(install_dir) = install_dir else {
                        self.update_state = UpdateUiState::Error(
                            "Não foi possível determinar a pasta de instalação.".to_string(),
                        );
                        continue;
                    };
                    let current_pid = std::process::id();
                    let hik_pid = self.stream_pool.hik.child_pid();
                    match updater::prepare_and_launch_self_update(
                        &work_dir,
                        &extract_dir,
                        &install_dir,
                        current_pid,
                        hik_pid,
                    ) {
                        Ok(()) => {
                            log::info!("Script de atualização iniciado. Encerrando para aplicar...");
                            self.pending_update_exit = true;
                        }
                        Err(err) => {
                            log::error!("Falha iniciando auto-atualização: {err}");
                            self.update_state = UpdateUiState::Error(err);
                        }
                    }
                }
                AsyncEvent::UpdateInstallFailed(err) => {
                    log::error!("Falha baixando/verificando atualização: {err}");
                    self.update_state = UpdateUiState::Error(err);
                }
            }
        }
    }

    fn start_update_check(&mut self, manual: bool) {
        if matches!(
            self.update_state,
            UpdateUiState::Checking | UpdateUiState::Downloading { .. } | UpdateUiState::Applying
        ) {
            return;
        }
        self.update_check_manual = manual;
        self.update_state = UpdateUiState::Checking;
        self.next_update_check = Some(Instant::now() + UPDATE_CHECK_INTERVAL);
        let tx = self.async_tx.clone();
        std::thread::Builder::new()
            .name("monitorpdv-update-check".to_string())
            .spawn(move || {
                let res = updater::check_for_updates();
                let _ = tx.send(AsyncEvent::UpdateCheckResult(res));
            })
            .ok();
    }

    fn start_update_download(&mut self, info: ReleaseInfo) {
        if matches!(
            self.update_state,
            UpdateUiState::Downloading { .. } | UpdateUiState::Applying
        ) {
            return;
        }
        let progress = Arc::new(DownloadProgress::new(info.asset_size));
        self.update_state = UpdateUiState::Downloading {
            info: info.clone(),
            progress: progress.clone(),
        };
        let tx = self.async_tx.clone();
        std::thread::Builder::new()
            .name("monitorpdv-update-dl".to_string())
            .spawn(move || match updater::download_verify_and_extract(&info, &progress) {
                Ok((work_dir, extract_dir)) => {
                    let _ = tx.send(AsyncEvent::UpdateDownloadReady {
                        work_dir,
                        extract_dir,
                    });
                }
                Err(err) => {
                    let _ = tx.send(AsyncEvent::UpdateInstallFailed(err));
                }
            })
            .ok();
    }

    fn handle_update_actions(&mut self, source: UpdateModalTarget, actions: Vec<UpdateAction>) {
        for action in actions {
            match action {
                UpdateAction::OpenModal => {
                    self.update_modal_target = source;
                }
                UpdateAction::DismissBanner => {
                    self.update_banner_dismissed = true;
                }
                UpdateAction::CloseModal => {
                    if !matches!(
                        self.update_state,
                        UpdateUiState::Downloading { .. } | UpdateUiState::Applying
                    ) {
                        self.update_modal_target = UpdateModalTarget::None;
                    }
                }
                UpdateAction::StartDownload(info) => {
                    self.update_modal_target = source;
                    self.start_update_download(info);
                }
                UpdateAction::OpenReleasePage(url) => {
                    updater::open_url_in_browser(&url);
                }
                UpdateAction::CheckNow => {
                    self.update_modal_target = source;
                    self.start_update_check(true);
                }
            }
        }
    }

    fn open_focus_on_tv(&mut self, wid: WindowId, pdv: PdvConfig) {
        let Some(entry) = self.tv_windows.get_mut(&wid) else {
            return;
        };
        let paused_before = entry.state.self_paused;
        let tv_index = entry.tv_index;

        let _guard = self.rt.enter();
        let vnc = if !pdv.vnc_host.trim().is_empty() {
            Some(VncSession::spawn_with_options(
                pdv.vnc_host.clone(),
                pdv.vnc_port,
                pdv.vnc_password.clone(),
                true,
                false,
                VncQuality {
                    jpeg_quality: 9,
                    compression: 2,
                },
                self.config.general.vnc_fps.max(20),
            ))
        } else {
            None
        };

        let cam_key = format!("focus:cam:{}:main", pdv.id);
        let source = StreamSource::from_pdv(&pdv, &self.config.dvrs, true);
        self.stream_pool.ensure_stream(
            cam_key.clone(),
            source,
            false,
            self.config.general.camera_fps.max(15),
            0,
        );

        let status_text = format!(
            "{}:{}",
            if pdv.vnc_host.is_empty() {
                "Sem VNC"
            } else {
                &pdv.vnc_host
            },
            pdv.vnc_port
        );
        entry.focus = Some(FocusSession {
            pdv,
            view_only: true,
            paused_before,
            status_text,
            vnc,
            vnc_last_gen: 0,
            cam_key,
        });
        entry.gpu.window.set_cursor_visible(true);
        entry.gpu.cursor_hidden = false;

        if !paused_before {
            let updates = self.rotation.set_paused(tv_index, true);
            self.apply_rotation_updates(updates);
        }
        self.sync_active_media_pool();
    }

    fn close_focus_on_tv(&mut self, wid: WindowId) {
        let (tv_index, paused_before, cam_key) = {
            let Some(entry) = self.tv_windows.get_mut(&wid) else {
                return;
            };
            let Some(focus) = entry.focus.take() else {
                return;
            };
            (entry.tv_index, focus.paused_before, focus.cam_key)
        };
        if !cam_key.is_empty() {
            self.stream_pool.remove_stream(&cam_key);
        }
        if !paused_before {
            let updates = self.rotation.set_paused(tv_index, false);
            self.apply_rotation_updates(updates);
        }
        self.sync_active_media_pool();
    }
}

async fn probe_camera(
    pdv: &PdvConfig,
    dvrs: &[DvrConfig],
    hik: Arc<monitor_media::HikSupervisor>,
) -> (bool, String) {
    if pdv.camera_mode == CameraMode::None {
        return (true, "Sem câmera".to_string());
    }
    if pdv.camera_mode == CameraMode::Dvr {
        if let Some(dvr) = dvrs.iter().find(|d| d.id == pdv.dvr_id) {
            if dvr.preset == DvrPreset::HikvisionSdk {
                let res = hik.test_dvr(dvr, 6000).await;
                return (res.ok, res.message);
            }
        }
    }
    let urls = build_rtsp_urls(pdv, dvrs);
    let url = if !urls.sub_url.is_empty() {
        &urls.sub_url
    } else {
        &urls.main_url
    };
    let res = test_rtsp_connection(url).await;
    (res.ok, res.message)
}

fn default_channels(count: u32) -> Vec<HikChannelInfo> {
    (1..=count)
        .map(|i| HikChannelInfo {
            id: i,
            name: format!("Canal {i:02}"),
            kind: "default".to_string(),
        })
        .collect()
}

impl MonitorPdvApp {
    fn render_identify_window(&mut self, window_id: WindowId) {
        let Some(id_entry) = self.identify_windows.get_mut(&window_id) else {
            return;
        };
        let device = self.gpu_device.as_ref().unwrap();
        let queue = self.gpu_queue.as_ref().unwrap();
        let idx = id_entry.monitor_idx;
        let res = id_entry.resolution.clone();
        id_entry.gpu.render(device, queue, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::none().fill(BG_CANVAS))
                .show(ctx, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(36.0);
                        ui.label(
                            egui::RichText::new(idx.to_string())
                                .size(84.0)
                                .strong()
                                .color(ACCENT),
                        );
                        ui.label(
                            egui::RichText::new(format!("Monitor {idx} • {res}"))
                                .size(16.0)
                                .color(TEXT_SECONDARY),
                        );
                    });
                });
        });
    }

    fn sync_config_live_statuses(&mut self) {
        let Some(ui) = &mut self.config_ui else {
            return;
        };
        ui.live_pdv_status.clear();
        ui.live_dvr_status.clear();

        for pdv in &self.config.pdvs {
            let vnc_status = self.vnc_pool.get(&pdv.id).map(|(_, s)| s.status());
            let cam_status = self
                .cam_keys_by_pdv
                .get(&pdv.id)
                .and_then(|(_, cam_key)| self.stream_pool.get(cam_key))
                .map(|s| s.status());

            if vnc_status.is_none() && cam_status.is_none() {
                continue;
            }

            if pdv.camera_mode == CameraMode::Dvr && !pdv.dvr_id.is_empty() {
                if let Some(StreamStatus::Online(_)) = &cam_status {
                    ui.live_dvr_status.insert(
                        pdv.dvr_id.clone(),
                        ProbeStatus::Online("Câmera ativa nas TVs".to_string()),
                    );
                }
            }

            let combined = match pdv.camera_mode {
                CameraMode::None => match vnc_status {
                    Some(StreamStatus::Online(m)) => ProbeStatus::Online(format!("VNC: {m}")),
                    Some(StreamStatus::Connecting(_)) => ProbeStatus::Checking,
                    Some(StreamStatus::Offline(m)) => ProbeStatus::Offline(format!("VNC: {m}")),
                    None => continue,
                },
                _ => match (vnc_status, cam_status) {
                    (Some(StreamStatus::Online(vm)), Some(StreamStatus::Online(cm))) => {
                        ProbeStatus::Online(format!("VNC: {vm} | CAM: {cm}"))
                    }
                    (Some(StreamStatus::Connecting(_)), _)
                    | (_, Some(StreamStatus::Connecting(_))) => ProbeStatus::Checking,
                    (Some(StreamStatus::Online(vm)), Some(StreamStatus::Offline(cm)))
                    | (Some(StreamStatus::Offline(vm)), Some(StreamStatus::Online(cm))) => {
                        ProbeStatus::Partial(format!("VNC: {vm} | CAM: {cm}"))
                    }
                    (Some(StreamStatus::Offline(vm)), Some(StreamStatus::Offline(cm))) => {
                        ProbeStatus::Offline(format!("VNC: {vm} | CAM: {cm}"))
                    }
                    (Some(StreamStatus::Online(vm)), None) => {
                        ProbeStatus::Online(format!("VNC: {vm}"))
                    }
                    (None, Some(StreamStatus::Online(cm))) => {
                        ProbeStatus::Online(format!("CAM: {cm}"))
                    }
                    (Some(StreamStatus::Offline(vm)), None) => {
                        ProbeStatus::Offline(format!("VNC: {vm}"))
                    }
                    (None, Some(StreamStatus::Offline(cm))) => {
                        ProbeStatus::Offline(format!("CAM: {cm}"))
                    }
                    (None, None) => continue,
                },
            };
            ui.live_pdv_status.insert(pdv.id.clone(), combined);
        }
    }

    fn render_config_window(&mut self) {
        self.sync_config_live_statuses();
        let mut actions = Vec::new();
        let mut update_actions = Vec::new();
        let show_modal = self.update_modal_target == UpdateModalTarget::Config;
        let update_state_ref = &self.update_state;
        if let Some((_, ref mut cfg_gpu)) = self.config_window {
            let device = self.gpu_device.as_ref().unwrap();
            let queue = self.gpu_queue.as_ref().unwrap();
            if let Some(ui_state) = self.config_ui.as_mut() {
                cfg_gpu.render(device, queue, |ctx| {
                    actions = render_config_screen(ctx, ui_state, update_state_ref);
                    if show_modal {
                        update_actions = render_update_modal(ctx, update_state_ref);
                    }
                });
            }
        }
        if !actions.is_empty() {
            self.handle_config_actions(actions);
        }
        if !update_actions.is_empty() {
            self.handle_update_actions(UpdateModalTarget::Config, update_actions);
        }
    }

    fn render_tv_window(&mut self, window_id: WindowId) {
        let mut tv_actions = Vec::new();
        let mut focus_actions = Vec::new();
        let mut update_actions = Vec::new();
        let banner_info = if !self.update_banner_dismissed {
            match &self.update_state {
                UpdateUiState::Available(info) => Some(info),
                _ => None,
            }
        } else {
            None
        };
        let show_modal = self.update_modal_target == UpdateModalTarget::Tv(window_id);
        let update_state_ref = &self.update_state;

        if let Some(entry) = self.tv_windows.get_mut(&window_id) {
            let device = self.gpu_device.as_ref().unwrap();
            let queue = self.gpu_queue.as_ref().unwrap();
            let clock_text = chrono::Local::now().format("%H:%M:%S").to_string();

            if let Some(focus) = &mut entry.focus {
                let vnc_frame = if let Some(vnc) = &focus.vnc {
                    let f = vnc.fb.snapshot_if_newer(focus.vnc_last_gen);
                    if let Some(ref nf) = f {
                        focus.vnc_last_gen = nf.seq;
                    }
                    f
                } else {
                    None
                };
                let vnc_has_content = focus.vnc_last_gen > 0 || vnc_frame.is_some();
                let vnc_size = focus.vnc.as_ref().map(|v| v.fb.size());
                let vnc_status = focus
                    .vnc
                    .as_ref()
                    .map(|v| v.status())
                    .unwrap_or_else(|| StreamStatus::Offline("VNC não configurado".to_string()));
                let cam_slot = self.stream_pool.get(&focus.cam_key);
                let cam_frame = cam_slot.and_then(|s| s.latest_frame());
                let cam_has_content = cam_frame.is_some();
                let cam_status = cam_slot
                    .map(|s| s.status())
                    .unwrap_or_else(|| StreamStatus::Offline("Câmera não configurada".to_string()));

                let vnc_data = PaneRenderData {
                    slot_id: format!("focus:vnc:{}", focus.pdv.id),
                    frame: vnc_frame,
                    has_content: vnc_has_content,
                    status: vnc_status,
                };
                let cam_data = PaneRenderData {
                    slot_id: focus.cam_key.clone(),
                    frame: cam_frame,
                    has_content: cam_has_content,
                    status: cam_status,
                };
                let cam_fit = entry.state.camera_fit;
                let vnc_fill = entry.state.vnc_fill;

                entry.gpu.render(device, queue, |ctx| {
                    if let Some(info) = banner_info {
                        if let Some(ua) = render_update_banner(ctx, info) {
                            update_actions.push(ua);
                        }
                    }
                    focus_actions = render_focus_modal(
                        ctx,
                        &focus.pdv,
                        &focus.status_text,
                        focus.view_only,
                        &vnc_data,
                        &cam_data,
                        vnc_size,
                        cam_fit,
                        vnc_fill,
                    );
                    if show_modal {
                        update_actions.extend(render_update_modal(ctx, update_state_ref));
                    }
                });
            } else {
                let mut cards = Vec::with_capacity(entry.state.pdvs.len());
                let vnc_max_w = self.config.general.vnc_resolution.max_width();
                let cam_res_key = self.config.general.camera_resolution.as_key();
                for pdv in &entry.state.pdvs {
                    let (vnc_frame, vnc_has_content, vnc_status) =
                        if let Some((_, sess)) = self.vnc_pool.get(&pdv.id) {
                            let last_g = self.vnc_last_gen.get(&pdv.id).copied().unwrap_or(0);
                            let f = sess.fb.snapshot_if_newer_scaled(last_g, vnc_max_w);
                            if let Some(ref nf) = f {
                                self.vnc_last_gen.insert(pdv.id.clone(), nf.seq);
                            }
                            (f, sess.fb.generation() > 0, sess.status())
                        } else {
                            (
                                None,
                                false,
                                StreamStatus::Offline("VNC não configurado".to_string()),
                            )
                        };

                    let cam_key = format!("cam:{}:{cam_res_key}", pdv.id);
                    let (cam_frame, cam_has_content, cam_status) =
                        if let Some(slot) = self.stream_pool.get(&cam_key) {
                            let f = slot.latest_frame();
                            let has = f.is_some();
                            (f, has, slot.status())
                        } else {
                            (
                                None,
                                false,
                                StreamStatus::Offline("Câmera não configurada".to_string()),
                            )
                        };

                    cards.push(TvCardRenderData {
                        pdv,
                        vnc: PaneRenderData {
                            slot_id: format!("vnc:{}", pdv.id),
                            frame: vnc_frame,
                            has_content: vnc_has_content,
                            status: vnc_status,
                        },
                        cam: PaneRenderData {
                            slot_id: cam_key,
                            frame: cam_frame,
                            has_content: cam_has_content,
                            status: cam_status,
                        },
                    });
                }
                let state_ref = &entry.state;
                let last_move = entry.gpu.last_pointer_move;
                entry.gpu.render(device, queue, |ctx| {
                    if let Some(info) = banner_info {
                        if let Some(ua) = render_update_banner(ctx, info) {
                            update_actions.push(ua);
                        }
                    }
                    tv_actions = render_tv_screen(ctx, state_ref, &cards, last_move, &clock_text);
                    if show_modal {
                        update_actions.extend(render_update_modal(ctx, update_state_ref));
                    }
                });
            }
        }

        self.process_tv_actions(window_id, focus_actions, tv_actions);
        if !update_actions.is_empty() {
            self.handle_update_actions(UpdateModalTarget::Tv(window_id), update_actions);
        }
    }

    fn process_tv_actions(
        &mut self,
        window_id: WindowId,
        focus_actions: Vec<FocusAction>,
        tv_actions: Vec<TvAction>,
    ) {
        for fa in focus_actions {
            match fa {
                FocusAction::Close => self.close_focus_on_tv(window_id),
                FocusAction::ToggleControl => {
                    if let Some(entry) = self.tv_windows.get_mut(&window_id) {
                        if let Some(focus) = &mut entry.focus {
                            focus.view_only = !focus.view_only;
                            if let Some(vnc) = &focus.vnc {
                                vnc.set_view_only(focus.view_only);
                            }
                        }
                    }
                }
                FocusAction::SaveSnapshot => {
                    if let Some(entry) = self.tv_windows.get_mut(&window_id) {
                        if let Some(focus) = &mut entry.focus {
                            let vf = focus.vnc.as_ref().and_then(|v| v.fb.snapshot_always());
                            let cf = self
                                .stream_pool
                                .get(&focus.cam_key)
                                .and_then(|s| s.latest_frame());
                            match save_snapshot_png(&focus.pdv.name, vf.as_ref(), cf.as_ref()) {
                                Ok(p) => focus.status_text = format!("Foto salva: {}", p.display()),
                                Err(e) => focus.status_text = format!("Erro ao salvar foto: {e}"),
                            }
                        }
                    }
                }
                FocusAction::Pointer { button_mask, x, y } => {
                    if let Some(entry) = self.tv_windows.get(&window_id) {
                        if let Some(focus) = &entry.focus {
                            if let Some(vnc) = &focus.vnc {
                                vnc.send_pointer(button_mask, x, y);
                            }
                        }
                    }
                }
            }
        }

        for act in tv_actions {
            match act {
                TvAction::PrevPage(tv) => {
                    let updates = self.rotation.prev_page(tv);
                    self.apply_rotation_updates(updates);
                }
                TvAction::NextPage(tv) => {
                    let updates = self.rotation.next_page(tv);
                    self.apply_rotation_updates(updates);
                }
                TvAction::TogglePause(tv) => {
                    let (_, updates) = self.rotation.toggle_paused(tv);
                    self.apply_rotation_updates(updates);
                }
                TvAction::ToggleLayout(tv) => {
                    let mut next = self.config.clone();
                    let cur = next
                        .tvs
                        .get(tv)
                        .and_then(|t| t.grid_layout)
                        .unwrap_or(next.general.grid_layout);
                    let toggled = if cur == GridLayout::Grid3x2 {
                        GridLayout::Grid2x3
                    } else {
                        GridLayout::Grid3x2
                    };
                    if let Some(t) = next.tvs.get_mut(tv) {
                        if t.grid_layout.is_some() {
                            t.grid_layout = Some(toggled);
                        } else {
                            next.general.grid_layout = toggled;
                        }
                    }
                    let _ = self.save_and_apply_config(next);
                }
                TvAction::ToggleFullscreen(tv) => {
                    for entry in self.tv_windows.values() {
                        if entry.tv_index == tv {
                            let is_fs = entry.gpu.window.fullscreen().is_some();
                            if is_fs {
                                entry.gpu.window.set_fullscreen(None);
                                entry.gpu.window.set_decorations(true);
                            } else {
                                entry.gpu.window.set_decorations(false);
                                entry
                                    .gpu
                                    .window
                                    .set_fullscreen(Some(Fullscreen::Borderless(None)));
                            }
                        }
                    }
                }
                TvAction::OpenConfig => self.pending_open_config = true,
                TvAction::OpenFocus(pdv) => self.open_focus_on_tv(window_id, pdv),
            }
        }
    }
}

impl ApplicationHandler for MonitorPdvApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.startup_done {
            return;
        }
        self.startup_done = true;

        if let Err(err) = self.ensure_gpu() {
            log::error!("Erro inicializando GPU: {err}");
            self.exit_code = 1;
            event_loop.exit();
            return;
        }

        if !self.test_startup {
            prevent_display_sleep(true);
            apply_autostart(self.config.general.auto_start_windows);
            self.init_tray_and_hotkey();
        }

        self.open_tv_windows(event_loop);
        if self.test_startup || self.config.pdvs.is_empty() {
            self.open_config_window(event_loop);
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        // Identify overlay windows
        if self.identify_windows.contains_key(&window_id) {
            if matches!(event, WindowEvent::CloseRequested) {
                self.identify_windows.remove(&window_id);
                return;
            }
            if matches!(event, WindowEvent::RedrawRequested) {
                self.render_identify_window(window_id);
            }
            return;
        }

        // Config window
        if let Some((cfg_wid, ref mut cfg_gpu)) = self.config_window {
            if window_id == cfg_wid {
                let _ = cfg_gpu.egui_winit.on_window_event(&cfg_gpu.window, &event);
                match event {
                    WindowEvent::CloseRequested => {
                        self.config_window = None;
                        self.config_ui = None;
                        if self.update_modal_target == UpdateModalTarget::Config {
                            self.update_modal_target = UpdateModalTarget::None;
                        }
                        if self.tv_windows.is_empty() {
                            event_loop.exit();
                        }
                        return;
                    }
                    WindowEvent::Resized(new_size) => {
                        let device = self.gpu_device.as_ref().unwrap();
                        cfg_gpu.resize(device, new_size);
                    }
                    WindowEvent::RedrawRequested => {
                        self.render_config_window();
                    }
                    _ => {}
                }
                return;
            }
        }

        // TV windows
        let mut tv_actions = Vec::new();
        let mut close_tv = false;
        let mut do_redraw = false;

        if let Some(entry) = self.tv_windows.get_mut(&window_id) {
            let _ = entry
                .gpu
                .egui_winit
                .on_window_event(&entry.gpu.window, &event);

            match &event {
                WindowEvent::CloseRequested => {
                    close_tv = true;
                }
                WindowEvent::CursorMoved { .. } | WindowEvent::MouseInput { .. } => {
                    entry.gpu.last_pointer_move = Instant::now();
                    if entry.gpu.cursor_hidden {
                        entry.gpu.window.set_cursor_visible(true);
                        entry.gpu.cursor_hidden = false;
                    }
                }
                WindowEvent::Resized(new_size) => {
                    let device = self.gpu_device.as_ref().unwrap();
                    entry.gpu.resize(device, *new_size);
                }
                WindowEvent::KeyboardInput { event: key_ev, .. } => {
                    if key_ev.state == ElementState::Pressed {
                        match key_ev.logical_key {
                            Key::Named(NamedKey::F2) => {
                                tv_actions.push(TvAction::OpenConfig);
                            }
                            Key::Named(NamedKey::F11) => {
                                tv_actions.push(TvAction::ToggleFullscreen(entry.tv_index));
                            }
                            Key::Named(NamedKey::Space) if entry.focus.is_none() => {
                                tv_actions.push(TvAction::TogglePause(entry.tv_index));
                            }
                            Key::Named(NamedKey::ArrowRight) if entry.focus.is_none() => {
                                tv_actions.push(TvAction::NextPage(entry.tv_index));
                            }
                            Key::Named(NamedKey::ArrowLeft) if entry.focus.is_none() => {
                                tv_actions.push(TvAction::PrevPage(entry.tv_index));
                            }
                            _ => {}
                        }
                    }
                    // Forward keyboard to VNC when Focus control is unlocked
                    if let Some(focus) = &entry.focus {
                        if !focus.view_only {
                            if let Some(vnc) = &focus.vnc {
                                if let Some(ks) = keysym_from_winit(&key_ev.logical_key) {
                                    vnc.send_key(key_ev.state == ElementState::Pressed, ks);
                                }
                            }
                        }
                    }
                }
                WindowEvent::RedrawRequested => {
                    do_redraw = true;
                }
                _ => {}
            }
        }

        if !tv_actions.is_empty() {
            self.process_tv_actions(window_id, Vec::new(), tv_actions);
        }
        if do_redraw {
            self.render_tv_window(window_id);
        }

        if close_tv {
            if self.update_modal_target == UpdateModalTarget::Tv(window_id) {
                self.update_modal_target = UpdateModalTarget::None;
            }
            self.tv_windows.remove(&window_id);
            if self.tv_windows.is_empty() && self.config_window.is_none() {
                event_loop.exit();
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.drain_async_events();

        if self.pending_update_exit {
            event_loop.exit();
            return;
        }

        if !self.test_startup {
            if let Some(next_check) = self.next_update_check {
                if Instant::now() >= next_check {
                    self.start_update_check(false);
                }
            }
        }

        // Tray menu events
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            if let Some(tray) = &self.tray {
                if ev.id == tray.id_config {
                    self.pending_open_config = true;
                } else if ev.id == tray.id_relaunch {
                    self.pending_relaunch_tvs = true;
                } else if ev.id == tray.id_identify {
                    self.pending_identify = true;
                } else if ev.id == tray.id_pause {
                    let (_, updates) = self.rotation.toggle_global_pause();
                    self.apply_rotation_updates(updates);
                } else if ev.id == tray.id_check_update {
                    if self.config_window.is_some() {
                        self.update_modal_target = UpdateModalTarget::Config;
                    } else if let Some(&wid) = self.tv_windows.keys().next() {
                        self.update_modal_target = UpdateModalTarget::Tv(wid);
                    }
                    self.start_update_check(true);
                } else if ev.id == tray.id_quit {
                    event_loop.exit();
                    return;
                }
            }
        }

        // Global hotkey (Ctrl+Shift+F2)
        while let Ok(ev) = GlobalHotKeyEvent::receiver().try_recv() {
            if ev.state == HotKeyState::Pressed && Some(ev.id) == self.config_hotkey_id {
                self.pending_open_config = true;
            }
        }

        if self.pending_open_config {
            self.pending_open_config = false;
            self.open_config_window(event_loop);
        }
        if self.pending_relaunch_tvs {
            self.pending_relaunch_tvs = false;
            self.open_tv_windows(event_loop);
        }
        if self.pending_identify {
            self.pending_identify = false;
            self.open_identify_windows(event_loop);
        }

        // Expire monitor identify overlays
        let now = Instant::now();
        self.identify_windows.retain(|_, e| now < e.expires_at);

        // Rotation 1-second tick
        if now.duration_since(self.last_tick) >= Duration::from_secs(1) {
            self.last_tick = now;
            let updates = self.rotation.tick();
            self.apply_rotation_updates(updates);
        }

        // Cursor auto-hide on TV windows
        let hide_sec = self.config.general.hide_cursor_seconds;
        if hide_sec > 0 && !self.test_startup {
            for entry in self.tv_windows.values_mut() {
                if entry.focus.is_none()
                    && !entry.gpu.cursor_hidden
                    && entry.gpu.last_pointer_move.elapsed() >= Duration::from_secs(hide_sec as u64)
                {
                    entry.gpu.window.set_cursor_visible(false);
                    entry.gpu.cursor_hidden = true;
                }
            }
        }

        // Render ALL open windows fairly on a 33ms tick (~30fps) instead of calling
        // request_redraw() in a tight loop (which causes Win32 WM_PAINT starvation on
        // unfocused TV windows because WM_PAINT prioritizes the focused window).
        let frame_interval = Duration::from_millis(33);
        if now.duration_since(self.last_render_tick) >= frame_interval {
            self.last_render_tick = now;

            let tv_ids: Vec<WindowId> = self.tv_windows.keys().copied().collect();
            for wid in tv_ids {
                self.render_tv_window(wid);
            }
            if self.config_window.is_some() {
                self.render_config_window();
            }
            let id_wids: Vec<WindowId> = self.identify_windows.keys().copied().collect();
            for wid in id_wids {
                self.render_identify_window(wid);
            }

            if self.test_startup {
                if self.test_frames_left == 0 {
                    let hik_ok = self
                        .rt
                        .block_on(self.stream_pool.hik.wait_ready(Duration::from_secs(8)));
                    if !hik_ok {
                        log::error!("monitor-pdv-hik.exe daemon não conectou no modo --test-startup");
                        self.exit_code = 1;
                    } else {
                        log::info!(
                            "Daemon monitor-pdv-hik.exe conectado (PID={})",
                            self.stream_pool.hik.child_pid()
                        );
                    }

                    match save_snapshot_png_to_dir(
                        &std::env::temp_dir(),
                        "monitorpdv-smoke-test",
                        None,
                        None,
                    ) {
                        Ok(tmp_png) => {
                            let _ = std::fs::remove_file(tmp_png);
                        }
                        Err(e) => {
                            log::error!("Snapshot test failed: {e}");
                            self.exit_code = 1;
                        }
                    }
                    event_loop.exit();
                    return;
                }
                self.test_frames_left -= 1;
            }
        }

        let _ = TEXT_PRIMARY;
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            self.last_render_tick + frame_interval,
        ));
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.tv_windows.clear();
        self.config_window = None;
        self.identify_windows.clear();
        self.vnc_pool.clear();
        self.stream_pool.shutdown();
        if !self.test_startup {
            prevent_display_sleep(false);
        }
    }
}
