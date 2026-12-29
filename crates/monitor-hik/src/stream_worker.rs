use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use monitor_core::Yv12Packet;
use parking_lot::Mutex;

use crate::sdk::{
    map_logical_channel, translate_error, FrameInfo, HikSdk, NET_DVR_STREAMDATA, NET_DVR_SYSHEAD,
    T_YV12,
};
use crate::session_pool::{DvrKey, SessionPool};

struct CallbackState {
    sdk: Arc<HikSdk>,
    stream_id: u32,
    secret_key: Mutex<String>,
    paused: AtomicBool,
    max_fps: AtomicU32,
    max_width: u32,
    stopped: AtomicBool,
    last_data_ms: AtomicU64,
    last_decoded_ms: AtomicU64,
    last_capture_ms: AtomicU64,
    last_stamp: Mutex<Option<i32>>,
    epoch: Instant,
    seq: AtomicU64,
    play_port: Mutex<Option<i32>>,
    sys_head: Mutex<Option<Vec<u8>>>,
    play_started: AtomicBool,
    on_frame: Arc<dyn Fn(Yv12Packet) + Send + Sync>,
    online_notified: AtomicBool,
    on_status: Arc<dyn Fn(u32, &'static str, String) + Send + Sync>,
}

impl CallbackState {
    fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64
    }

    fn ensure_play_started(&self) {
        if self.play_started.load(Ordering::Acquire) || self.stopped.load(Ordering::Acquire) {
            return;
        }
        let mut port_guard = self.play_port.lock();
        if self.play_started.load(Ordering::Acquire) {
            return;
        }
        let Some(port) = self.sdk.play_get_port() else {
            return;
        };
        let sys_head = self.sys_head.lock().clone();
        if !self.sdk.play_open_stream(port, sys_head.as_deref()) {
            self.sdk.play_free_port(port);
            return;
        }
        self.sdk.play_set_display_buf(port, 1);
        let secret = self.secret_key.lock().clone();
        if !secret.is_empty() {
            self.sdk.play_set_secret_key(port, &secret);
        }
        // Raw pointer to self is valid because CallbackState is held alive in an Arc until
        // after NET_DVR_StopRealPlay + PlayM4_Stop + PlayM4_CloseStream + PlayM4_FreePort complete.
        let user_ptr = self as *const CallbackState as *mut c_void;
        self.sdk
            .play_set_dec_callback(port, Some(on_decoded_frame), user_ptr);
        if !self.sdk.play_start(port) {
            self.sdk.play_close_stream(port);
            self.sdk.play_free_port(port);
            return;
        }
        self.last_decoded_ms
            .store(self.now_ms(), Ordering::Release);
        *port_guard = Some(port);
        self.play_started.store(true, Ordering::Release);
    }

    fn stop_play_ctrl(&self) {
        self.play_started.store(false, Ordering::Release);
        if let Some(port) = self.play_port.lock().take() {
            self.sdk.play_stop(port);
            self.sdk.play_close_stream(port);
            self.sdk.play_free_port(port);
        }
    }
}

unsafe extern "system" fn on_real_data(
    _l_real_handle: i32,
    dw_data_type: u32,
    p_buffer: *mut u8,
    dw_buf_size: u32,
    p_user: *mut c_void,
) {
    if p_user.is_null() || p_buffer.is_null() || dw_buf_size == 0 {
        return;
    }
    let state = &*(p_user as *const CallbackState);
    if state.stopped.load(Ordering::Acquire) {
        return;
    }
    state
        .last_data_ms
        .store(state.now_ms(), Ordering::Release);

    let slice = std::slice::from_raw_parts(p_buffer, dw_buf_size as usize);
    if dw_data_type == NET_DVR_SYSHEAD {
        *state.sys_head.lock() = Some(slice.to_vec());
        state.ensure_play_started();
        return;
    }
    if dw_data_type == NET_DVR_STREAMDATA {
        if !state.play_started.load(Ordering::Acquire) {
            state.ensure_play_started();
        }
        if let Some(port) = *state.play_port.lock() {
            state.sdk.play_input_data(port, slice);
        }
    }
}

unsafe extern "system" fn on_decoded_frame(
    _n_port: i32,
    p_buf: *mut u8,
    n_size: i32,
    p_frame_info: *mut FrameInfo,
    n_user: *mut c_void,
    _n_reserved2: i32,
) {
    if n_user.is_null() || p_buf.is_null() || p_frame_info.is_null() {
        return;
    }
    let state = &*(n_user as *const CallbackState);
    if state.stopped.load(Ordering::Acquire) {
        return;
    }
    let info = *p_frame_info;
    if info.n_width <= 0 || info.n_height <= 0 || info.n_type == 5 {
        return;
    }
    let now = state.now_ms();
    state.last_decoded_ms.store(now, Ordering::Release);

    // T_YV12 (planar Y + V + U 4:2:0)
    if info.n_type != T_YV12 {
        return;
    }

    // When hidden in warm pool, skip copying pixels completely while keeping decoder warm.
    if state.paused.load(Ordering::Relaxed) {
        if !state.online_notified.swap(true, Ordering::AcqRel) {
            (state.on_status)(state.stream_id, "online", "SDK ao vivo (pausado)".to_string());
        }
        return;
    }

    let w = info.n_width as usize;
    let h = info.n_height as usize;
    let needed = match w.checked_mul(h).and_then(|px| px.checked_mul(3)).map(|v| v / 2) {
        Some(n) if n > 0 && n_size as usize >= n => n,
        _ => return,
    };

    {
        let mut last_stamp = state.last_stamp.lock();
        if let Some(prev) = *last_stamp {
            if info.n_stamp < prev && (prev - info.n_stamp) < 5000 {
                return;
            }
        }
        *last_stamp = Some(info.n_stamp);
    }

    let fps = state.max_fps.load(Ordering::Relaxed).max(1);
    let min_interval_ms = (1000 / fps) as u64;
    let last_cap = state.last_capture_ms.load(Ordering::Relaxed);
    if last_cap > 0 && now.saturating_sub(last_cap) < min_interval_ms {
        return;
    }
    state.last_capture_ms.store(now, Ordering::Relaxed);

    let src_data = std::slice::from_raw_parts(p_buf, needed);
    let (out_w, out_h, data) = if state.max_width > 0 && w > state.max_width as usize {
        let dst_w = ((state.max_width as usize) & !1).max(2);
        let dst_h = ((h * dst_w) / w).max(2) & !1;
        (dst_w, dst_h, downscale_yv12(src_data, w, h, dst_w, dst_h))
    } else {
        (w, h, src_data.to_vec())
    };
    let seq = state.seq.fetch_add(1, Ordering::Relaxed) + 1;

    if !state.online_notified.swap(true, Ordering::AcqRel) {
        (state.on_status)(state.stream_id, "online", "Hikvision SDK (YV12 GPU)".to_string());
    }

    (state.on_frame)(Yv12Packet {
        stream_id: state.stream_id,
        width: out_w as u32,
        height: out_h as u32,
        seq,
        data,
    });
}

pub(crate) fn downscale_yv12(
    src: &[u8],
    src_w: usize,
    src_h: usize,
    dst_w: usize,
    dst_h: usize,
) -> Vec<u8> {
    let src_y = src_w * src_h;
    let src_cw = src_w / 2;
    let src_ch = src_h / 2;
    let src_c = src_cw * src_ch;

    let dst_y = dst_w * dst_h;
    let dst_cw = dst_w / 2;
    let dst_ch = dst_h / 2;
    let dst_c = dst_cw * dst_ch;

    let mut out = vec![0u8; dst_y + dst_c * 2];

    // Y plane
    for dy in 0..dst_h {
        let sy = dy * src_h / dst_h;
        let srow = sy * src_w;
        let drow = dy * dst_w;
        for dx in 0..dst_w {
            let sx = dx * src_w / dst_w;
            out[drow + dx] = src[srow + sx];
        }
    }

    // V plane then U plane
    for plane in 0..2 {
        let soff = src_y + plane * src_c;
        let doff = dst_y + plane * dst_c;
        for dy in 0..dst_ch {
            let sy = dy * src_ch / dst_ch;
            let srow = soff + sy * src_cw;
            let drow = doff + dy * dst_cw;
            for dx in 0..dst_cw {
                let sx = dx * src_cw / dst_cw;
                out[drow + dx] = src[srow + sx];
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::downscale_yv12;

    #[test]
    fn test_downscale_yv12_planes() {
        let (sw, sh) = (16usize, 8usize);
        let sy = sw * sh;
        let sc = (sw / 2) * (sh / 2);
        let mut src = vec![0u8; sy + sc * 2];
        for i in 0..sy {
            src[i] = 100;
        }
        for i in sy..sy + sc {
            src[i] = 140;
        }
        for i in sy + sc..src.len() {
            src[i] = 180;
        }

        let out = downscale_yv12(&src, sw, sh, 8, 4);
        assert_eq!(out.len(), 8 * 4 * 3 / 2);
        assert!(out[..32].iter().all(|&b| b == 100));
        assert!(out[32..40].iter().all(|&b| b == 140));
        assert!(out[40..48].iter().all(|&b| b == 180));
    }
}

pub struct StreamWorker {
    state: Arc<CallbackState>,
    handle: Option<JoinHandle<()>>,
}

pub struct StreamParams {
    pub stream_id: u32,
    pub dvr_key: DvrKey,
    pub channel: u32,
    pub subtype: u32,
    pub paused: bool,
    pub max_fps: u32,
    pub max_width: u32,
    pub secret_key: String,
}

impl StreamWorker {
    pub fn spawn(
        sdk: Arc<HikSdk>,
        pool: Arc<SessionPool>,
        params: StreamParams,
        on_frame: Arc<dyn Fn(Yv12Packet) + Send + Sync>,
        on_status: Arc<dyn Fn(u32, &'static str, String) + Send + Sync>,
    ) -> Self {
        let state = Arc::new(CallbackState {
            sdk: sdk.clone(),
            stream_id: params.stream_id,
            secret_key: Mutex::new(params.secret_key.clone()),
            paused: AtomicBool::new(params.paused),
            max_fps: AtomicU32::new(params.max_fps.max(1)),
            max_width: params.max_width,
            stopped: AtomicBool::new(false),
            last_data_ms: AtomicU64::new(0),
            last_decoded_ms: AtomicU64::new(0),
            last_capture_ms: AtomicU64::new(0),
            last_stamp: Mutex::new(None),
            epoch: Instant::now(),
            seq: AtomicU64::new(0),
            play_port: Mutex::new(None),
            sys_head: Mutex::new(None),
            play_started: AtomicBool::new(false),
            on_frame,
            online_notified: AtomicBool::new(false),
            on_status: on_status.clone(),
        });

        let thread_state = state.clone();
        let handle = thread::Builder::new()
            .name(format!("hik-stream-{}", params.stream_id))
            .spawn(move || {
                run_worker(sdk, pool, params, thread_state, on_status);
            })
            .ok();

        Self { state, handle }
    }

    pub fn update(&self, paused: bool, max_fps: u32) {
        self.state.paused.store(paused, Ordering::Relaxed);
        self.state.max_fps.store(max_fps.max(1), Ordering::Relaxed);
    }

    pub fn stop(mut self) {
        self.state.stopped.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn run_worker(
    sdk: Arc<HikSdk>,
    pool: Arc<SessionPool>,
    params: StreamParams,
    state: Arc<CallbackState>,
    on_status: Arc<dyn Fn(u32, &'static str, String) + Send + Sync>,
) {
    let mut attempt = 0usize;
    const BACKOFF_SECS: [u64; 4] = [3, 5, 10, 15];

    while !state.stopped.load(Ordering::Acquire) {
        state.online_notified.store(false, Ordering::Release);
        on_status(params.stream_id, "connecting", "Conectando DVR (SDK)...".to_string());

        let session = match pool.acquire(params.dvr_key.clone()) {
            Ok(s) => s,
            Err((_code, msg)) => {
                on_status(params.stream_id, "offline", msg);
                sleep_interruptible(&state.stopped, BACKOFF_SECS[attempt.min(3)]);
                attempt += 1;
                continue;
            }
        };

        let sdk_channel = map_logical_channel(params.channel, &session.dev_info);
        if !session.ezviz_secret.is_empty() {
            let mut secret_guard = state.secret_key.lock();
            if secret_guard.is_empty() {
                *secret_guard = session.ezviz_secret.clone();
            }
        }

        let start_ms = state.now_ms();
        state.last_data_ms.store(start_ms, Ordering::Release);
        state.last_decoded_ms.store(start_ms, Ordering::Release);

        let user_ptr = Arc::as_ptr(&state) as *mut c_void;
        let real_handle = match sdk.real_play_v40(
            session.user_id,
            sdk_channel,
            params.subtype,
            Some(on_real_data),
            user_ptr,
        ) {
            Ok(h) => h,
            Err(code) => {
                let msg = format!(
                    "RealPlay falhou no canal {}: {} (código {code})",
                    params.channel,
                    translate_error(code)
                );
                on_status(params.stream_id, "offline", msg);
                if matches!(code, 7 | 8 | 9 | 10 | 47) {
                    pool.invalidate(&params.dvr_key, session.user_id);
                } else {
                    pool.release(&params.dvr_key);
                }
                sleep_interruptible(&state.stopped, BACKOFF_SECS[attempt.min(3)]);
                attempt += 1;
                continue;
            }
        };

        attempt = 0;
        sdk.make_key_frame(session.user_id, sdk_channel, params.subtype);

        let mut fatal_err: Option<String> = None;
        while !state.stopped.load(Ordering::Acquire) {
            thread::sleep(Duration::from_millis(250));
            let now = state.now_ms();
            let last_data = state.last_data_ms.load(Ordering::Acquire);
            if now.saturating_sub(last_data) > 20_000 {
                fatal_err = Some("Sem dados de vídeo do DVR por >20s".to_string());
                break;
            }
            if state.play_started.load(Ordering::Acquire) {
                let last_dec = state.last_decoded_ms.load(Ordering::Acquire);
                if now.saturating_sub(last_dec) > 20_000 {
                    fatal_err = Some("Decodificador PlayCtrl sem frames por >20s".to_string());
                    break;
                }
            }
        }

        // Orderly shutdown before releasing Arc
        sdk.stop_real_play(real_handle);
        state.stop_play_ctrl();
        pool.release(&params.dvr_key);

        if let Some(msg) = fatal_err {
            if !state.stopped.load(Ordering::Acquire) {
                on_status(params.stream_id, "offline", msg);
                sleep_interruptible(&state.stopped, 2);
            }
        }
    }
}

fn sleep_interruptible(stopped: &AtomicBool, secs: u64) {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < deadline {
        if stopped.load(Ordering::Acquire) {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
}
