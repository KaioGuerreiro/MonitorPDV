use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

use monitor_core::{build_rtsp_urls, CameraMode, DvrConfig, DvrPreset, PdvConfig, StreamStatus, VideoFrame};
use parking_lot::{Mutex, RwLock};
use tokio::sync::Semaphore;
use tokio::task::JoinHandle;

use crate::hik_supervisor::{HikStreamTargets, HikSupervisor};
use crate::rtsp_client::run_rtsp_loop;

#[derive(Debug, Clone)]
pub enum StreamSource {
    HikSdk {
        dvr: DvrConfig,
        channel: u32,
        subtype: u32,
    },
    Rtsp {
        url: String,
    },
    None,
}

impl StreamSource {
    pub fn from_pdv(pdv: &PdvConfig, dvrs: &[DvrConfig], main_stream: bool) -> Self {
        match pdv.camera_mode {
            CameraMode::None => StreamSource::None,
            CameraMode::Dvr => {
                let Some(dvr) = dvrs.iter().find(|d| d.id == pdv.dvr_id) else {
                    return StreamSource::None;
                };
                if dvr.ip.trim().is_empty() {
                    return StreamSource::None;
                }
                if dvr.preset == DvrPreset::HikvisionSdk {
                    StreamSource::HikSdk {
                        dvr: dvr.clone(),
                        channel: pdv.dvr_channel.max(1),
                        subtype: if main_stream { 0 } else { 1 },
                    }
                } else {
                    let urls = build_rtsp_urls(pdv, dvrs);
                    let url = if main_stream {
                        urls.main_url
                    } else {
                        urls.sub_url
                    };
                    if url.is_empty() {
                        StreamSource::None
                    } else {
                        StreamSource::Rtsp { url }
                    }
                }
            }
            CameraMode::Url => {
                let urls = build_rtsp_urls(pdv, dvrs);
                let url = if main_stream {
                    urls.main_url
                } else {
                    urls.sub_url
                };
                if url.is_empty() {
                    StreamSource::None
                } else {
                    StreamSource::Rtsp { url }
                }
            }
        }
    }
}

enum ActiveBackend {
    Hik { stream_id: u32, max_fps: u32 },
    Rtsp {
        stopped: Arc<AtomicBool>,
        max_fps: Arc<AtomicU32>,
        task: JoinHandle<()>,
    },
    None,
}

pub struct StreamSlot {
    pub frame: Arc<Mutex<Option<VideoFrame>>>,
    pub status: Arc<RwLock<StreamStatus>>,
    hidden: Arc<AtomicBool>,
    backend: ActiveBackend,
}

impl StreamSlot {
    pub fn latest_frame(&self) -> Option<VideoFrame> {
        self.frame.lock().clone()
    }

    pub fn status(&self) -> StreamStatus {
        self.status.read().clone()
    }
}

pub struct StreamPoolManager {
    pub hik: Arc<HikSupervisor>,
    visible_permits: Arc<Semaphore>,
    slots: HashMap<String, StreamSlot>,
}

impl Default for StreamPoolManager {
    fn default() -> Self {
        Self::new()
    }
}

impl StreamPoolManager {
    pub fn new() -> Self {
        Self {
            hik: Arc::new(HikSupervisor::new()),
            visible_permits: Arc::new(Semaphore::new(3)),
            slots: HashMap::new(),
        }
    }

    pub fn ensure_stream(
        &mut self,
        key: String,
        source: StreamSource,
        hidden: bool,
        max_fps: u32,
        max_width: u32,
    ) {
        let fps = max_fps.clamp(1, 30);
        if self.slots.contains_key(&key) {
            self.update_slot(&key, hidden, fps);
            return;
        }

        let frame = Arc::new(Mutex::new(None));
        let status = Arc::new(RwLock::new(StreamStatus::Connecting(
            "Conectando câmera...".to_string(),
        )));
        let hidden_flag = Arc::new(AtomicBool::new(hidden));

        let backend = match source {
            StreamSource::HikSdk {
                dvr,
                channel,
                subtype,
            } => {
                let sid = self.hik.subscribe(
                    &dvr,
                    channel,
                    subtype,
                    hidden,
                    fps,
                    max_width,
                    HikStreamTargets {
                        frame: frame.clone(),
                        status: status.clone(),
                    },
                );
                ActiveBackend::Hik {
                    stream_id: sid,
                    max_fps: fps,
                }
            }
            StreamSource::Rtsp { url } => {
                let stopped = Arc::new(AtomicBool::new(false));
                let fps_atomic = Arc::new(AtomicU32::new(fps));
                let t_frame = frame.clone();
                let t_status = status.clone();
                let t_hidden = hidden_flag.clone();
                let t_stopped = stopped.clone();
                let t_fps = fps_atomic.clone();
                let permits = self.visible_permits.clone();
                let task = tokio::spawn(async move {
                    let _permit = if !hidden {
                        permits.acquire().await.ok()
                    } else {
                        None
                    };
                    if t_stopped.load(Ordering::Acquire) {
                        return;
                    }
                    // Release concurrency slot as soon as connection loop takes off
                    drop(_permit);
                    run_rtsp_loop(url, t_frame, t_status, t_hidden, t_stopped, t_fps).await;
                });
                ActiveBackend::Rtsp {
                    stopped,
                    max_fps: fps_atomic,
                    task,
                }
            }
            StreamSource::None => {
                *status.write() = StreamStatus::Offline("Câmera não configurada".to_string());
                ActiveBackend::None
            }
        };

        self.slots.insert(
            key,
            StreamSlot {
                frame,
                status,
                hidden: hidden_flag,
                backend,
            },
        );
    }

    pub fn update_slot(&mut self, key: &str, hidden: bool, max_fps: u32) {
        let Some(slot) = self.slots.get_mut(key) else {
            return;
        };
        let fps = max_fps.clamp(1, 30);
        let was_hidden = slot.hidden.swap(hidden, Ordering::AcqRel);
        match &mut slot.backend {
            ActiveBackend::Hik {
                stream_id,
                max_fps: cur_fps,
            } => {
                if was_hidden != hidden || *cur_fps != fps {
                    *cur_fps = fps;
                    self.hik.update_stream(*stream_id, hidden, fps);
                }
            }
            ActiveBackend::Rtsp {
                max_fps: cur_fps, ..
            } => {
                cur_fps.store(fps, Ordering::Relaxed);
            }
            ActiveBackend::None => {}
        }
    }

    pub fn set_hidden(&self, key: &str, hidden: bool) {
        let Some(slot) = self.slots.get(key) else {
            return;
        };
        let was_hidden = slot.hidden.swap(hidden, Ordering::AcqRel);
        if was_hidden == hidden {
            return;
        }
        if let ActiveBackend::Hik { stream_id, max_fps } = &slot.backend {
            self.hik.update_stream(*stream_id, hidden, *max_fps);
        }
    }

    pub fn remove_stream(&mut self, key: &str) {
        if let Some(slot) = self.slots.remove(key) {
            match slot.backend {
                ActiveBackend::Hik { stream_id, .. } => {
                    self.hik.unsubscribe(stream_id);
                }
                ActiveBackend::Rtsp { stopped, task, .. } => {
                    stopped.store(true, Ordering::Release);
                    task.abort();
                }
                ActiveBackend::None => {}
            }
        }
    }

    pub fn get(&self, key: &str) -> Option<&StreamSlot> {
        self.slots.get(key)
    }

    pub fn keys(&self) -> Vec<String> {
        self.slots.keys().cloned().collect()
    }

    pub fn shutdown(&mut self) {
        let keys: Vec<String> = self.slots.keys().cloned().collect();
        for k in keys {
            self.remove_stream(&k);
        }
        self.hik.shutdown();
    }
}

impl Drop for StreamPoolManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}
