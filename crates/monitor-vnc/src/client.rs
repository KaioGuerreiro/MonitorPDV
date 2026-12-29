use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VncQuality {
    pub jpeg_quality: u8,
    pub compression: u8,
}

impl Default for VncQuality {
    fn default() -> Self {
        Self {
            jpeg_quality: 5,
            compression: 6,
        }
    }
}

use monitor_core::StreamStatus;
use parking_lot::RwLock;
use tokio::io::{AsyncReadExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::decoders::RfbDecoders;
use crate::framebuffer::Framebuffer;
use crate::protocol::{
    handshake, send_fb_update_request, send_key_event, send_pointer_event, ProtocolError,
};

#[derive(Debug, Clone)]
pub enum VncCommand {
    RequestFullRefresh,
    KeyEvent { down: bool, keysym: u32 },
    PointerEvent { button_mask: u8, x: u16, y: u16 },
    Stop,
}

#[derive(Debug, Clone)]
pub struct VncTestResult {
    pub ok: bool,
    pub message: String,
}

pub async fn test_vnc_connection(host: &str, port: u16) -> VncTestResult {
    let clean_host = host.trim();
    if clean_host.is_empty() {
        return VncTestResult {
            ok: false,
            message: "Informe o IP ou host do VNC.".to_string(),
        };
    }
    let clean_port = if port == 0 { 5900 } else { port };
    let addr = format!("{clean_host}:{clean_port}");

    let stream = match tokio::time::timeout(Duration::from_secs(4), TcpStream::connect(&addr)).await
    {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => {
            return VncTestResult {
                ok: false,
                message: format!("Erro TCP ({e}) em {addr}"),
            };
        }
        Err(_) => {
            return VncTestResult {
                ok: false,
                message: format!("Tempo esgotado conectando a {addr}"),
            };
        }
    };

    let mut reader = BufReader::new(stream);
    let mut buf = [0u8; 32];
    match tokio::time::timeout(Duration::from_millis(2500), reader.read(&mut buf)).await {
        Ok(Ok(n)) if n > 0 => {
            let txt = String::from_utf8_lossy(&buf[..n]).trim().to_string();
            if txt.starts_with("RFB ") {
                VncTestResult {
                    ok: true,
                    message: format!("VNC acessível em {addr} ({txt})"),
                }
            } else {
                VncTestResult {
                    ok: true,
                    message: format!(
                        "Porta {clean_port} aberta em {clean_host} (resposta: {})",
                        if txt.is_empty() { "binário" } else { &txt }
                    ),
                }
            }
        }
        Ok(Ok(_)) => VncTestResult {
            ok: false,
            message: format!("Conexão encerrada por {addr} sem banner RFB"),
        },
        Ok(Err(e)) => VncTestResult {
            ok: false,
            message: format!("Erro lendo banner VNC de {addr}: {e}"),
        },
        Err(_) => VncTestResult {
            ok: true,
            message: format!("Porta {clean_port} aberta em {clean_host} (aguardando RFB)"),
        },
    }
}

pub struct VncSession {
    pub fb: Arc<Framebuffer>,
    status: Arc<RwLock<StreamStatus>>,
    hidden: Arc<AtomicBool>,
    view_only: Arc<AtomicBool>,
    max_fps: Arc<AtomicU32>,
    stopped: Arc<AtomicBool>,
    cmd_tx: mpsc::UnboundedSender<VncCommand>,
    task: Option<JoinHandle<()>>,
}

impl VncSession {
    pub fn spawn(
        host: String,
        port: u16,
        password: String,
        view_only: bool,
        hidden: bool,
    ) -> Self {
        Self::spawn_with_options(
            host,
            port,
            password,
            view_only,
            hidden,
            VncQuality::default(),
            10,
        )
    }

    pub fn spawn_with_options(
        host: String,
        port: u16,
        password: String,
        view_only: bool,
        hidden: bool,
        quality: VncQuality,
        max_fps: u32,
    ) -> Self {
        let fb = Arc::new(Framebuffer::new(0, 0));
        let status = Arc::new(RwLock::new(StreamStatus::Connecting(
            "Conectando VNC...".to_string(),
        )));
        let hidden_flag = Arc::new(AtomicBool::new(hidden));
        let view_only_flag = Arc::new(AtomicBool::new(view_only));
        let max_fps_flag = Arc::new(AtomicU32::new(max_fps.clamp(1, 30)));
        let stopped_flag = Arc::new(AtomicBool::new(false));
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();

        let task_fb = fb.clone();
        let task_status = status.clone();
        let task_hidden = hidden_flag.clone();
        let task_view_only = view_only_flag.clone();
        let task_max_fps = max_fps_flag.clone();
        let task_stopped = stopped_flag.clone();

        let task = tokio::spawn(async move {
            run_vnc_loop(
                host,
                port,
                password,
                quality,
                task_fb,
                task_status,
                task_hidden,
                task_view_only,
                task_max_fps,
                task_stopped,
                cmd_rx,
            )
            .await;
        });

        Self {
            fb,
            status,
            hidden: hidden_flag,
            view_only: view_only_flag,
            max_fps: max_fps_flag,
            stopped: stopped_flag,
            cmd_tx,
            task: Some(task),
        }
    }

    pub fn set_max_fps(&self, max_fps: u32) {
        self.max_fps.store(max_fps.clamp(1, 30), Ordering::Relaxed);
    }

    pub fn status(&self) -> StreamStatus {
        self.status.read().clone()
    }

    pub fn set_hidden(&self, hidden: bool) {
        let was_hidden = self.hidden.swap(hidden, Ordering::AcqRel);
        if was_hidden && !hidden {
            let _ = self.cmd_tx.send(VncCommand::RequestFullRefresh);
        }
    }

    pub fn set_view_only(&self, view_only: bool) {
        self.view_only.store(view_only, Ordering::Release);
    }

    pub fn send_key(&self, down: bool, keysym: u32) {
        if !self.view_only.load(Ordering::Acquire) {
            let _ = self.cmd_tx.send(VncCommand::KeyEvent { down, keysym });
        }
    }

    pub fn send_pointer(&self, button_mask: u8, x: u16, y: u16) {
        if !self.view_only.load(Ordering::Acquire) {
            let _ = self
                .cmd_tx
                .send(VncCommand::PointerEvent { button_mask, x, y });
        }
    }

    pub fn request_refresh(&self) {
        let _ = self.cmd_tx.send(VncCommand::RequestFullRefresh);
    }
}

impl Drop for VncSession {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        let _ = self.cmd_tx.send(VncCommand::Stop);
        if let Some(handle) = self.task.take() {
            handle.abort();
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_vnc_loop(
    host: String,
    port: u16,
    password: String,
    quality: VncQuality,
    fb: Arc<Framebuffer>,
    status: Arc<RwLock<StreamStatus>>,
    hidden: Arc<AtomicBool>,
    view_only: Arc<AtomicBool>,
    max_fps: Arc<AtomicU32>,
    stopped: Arc<AtomicBool>,
    mut cmd_rx: mpsc::UnboundedReceiver<VncCommand>,
) {
    const BACKOFF_SECS: [u64; 4] = [3, 5, 10, 15];
    let mut attempt = 0usize;
    let clean_port = if port == 0 { 5900 } else { port };
    let addr = format!("{}:{clean_port}", host.trim());

    if host.trim().is_empty() {
        *status.write() = StreamStatus::Offline("VNC não configurado".to_string());
        return;
    }

    while !stopped.load(Ordering::Acquire) {
        *status.write() = StreamStatus::Connecting("Conectando VNC...".to_string());

        let connect_res =
            tokio::time::timeout(Duration::from_secs(15), TcpStream::connect(&addr)).await;
        let stream = match connect_res {
            Ok(Ok(s)) => s,
            Ok(Err(e)) => {
                *status.write() = StreamStatus::Offline(format!("VNC inacessível ({e})"));
                sleep_or_stop(&stopped, &mut cmd_rx, BACKOFF_SECS[attempt.min(3)]).await;
                attempt += 1;
                continue;
            }
            Err(_) => {
                *status.write() = StreamStatus::Offline("Timeout conectando VNC".to_string());
                sleep_or_stop(&stopped, &mut cmd_rx, BACKOFF_SECS[attempt.min(3)]).await;
                attempt += 1;
                continue;
            }
        };
        let _ = stream.set_nodelay(true);

        let (read_half, mut write_half) = stream.into_split();
        let mut reader = BufReader::with_capacity(64 * 1024, read_half);

        // Perform RFB handshake
        let mut combined = ReunitedRef {
            r: &mut reader,
            w: &mut write_half,
        };
        let init = match tokio::time::timeout(
            Duration::from_secs(15),
            handshake(
                &mut combined,
                &password,
                quality.jpeg_quality,
                quality.compression,
            ),
        )
        .await
        {
            Ok(Ok(si)) => si,
            Ok(Err(ProtocolError::CredentialsRequired)) => {
                *status.write() =
                    StreamStatus::Offline("Senha VNC necessária ou incorreta".to_string());
                return;
            }
            Ok(Err(ProtocolError::AuthFailed(reason))) => {
                *status.write() = StreamStatus::Offline(if reason.is_empty() {
                    "Falha de autenticação VNC".to_string()
                } else {
                    reason
                });
                return;
            }
            Ok(Err(e)) => {
                *status.write() = StreamStatus::Offline(e.to_string());
                sleep_or_stop(&stopped, &mut cmd_rx, BACKOFF_SECS[attempt.min(3)]).await;
                attempt += 1;
                continue;
            }
            Err(_) => {
                *status.write() = StreamStatus::Offline("Timeout no handshake VNC".to_string());
                sleep_or_stop(&stopped, &mut cmd_rx, BACKOFF_SECS[attempt.min(3)]).await;
                attempt += 1;
                continue;
            }
        };

        fb.resize(init.width as u32, init.height as u32);
        *status.write() = StreamStatus::Online("VNC conectado".to_string());
        attempt = 0;

        let mut decoders = RfbDecoders::new();
        let (mut fw, mut fh) = (init.width, init.height);
        if send_fb_update_request(&mut write_half, false, 0, 0, fw, fh)
            .await
            .is_err()
        {
            continue;
        }

        let mut last_activity = Instant::now();
        let mut probe_sent_at: Option<Instant> = None;
        let mut last_full_refresh = Instant::now();
        let mut last_req_at = Instant::now();
        let mut pending_req_at: Option<Instant> = None;
        let mut watchdog = tokio::time::interval(Duration::from_secs(5));
        watchdog.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        let disconnect_reason: String;
        loop {
            if stopped.load(Ordering::Acquire) {
                return;
            }

            tokio::select! {
                cmd_opt = cmd_rx.recv() => {
                    match cmd_opt {
                        Some(VncCommand::Stop) | None => return,
                        Some(VncCommand::RequestFullRefresh) => {
                            let (cur_w, cur_h) = fb.size();
                            if cur_w > 0 && cur_h > 0 {
                                fw = cur_w as u16;
                                fh = cur_h as u16;
                                if send_fb_update_request(&mut write_half, false, 0, 0, fw, fh).await.is_err() {
                                    disconnect_reason = "VNC desconectado".to_string();
                                    break;
                                }
                                last_full_refresh = Instant::now();
                                last_req_at = Instant::now();
                                pending_req_at = None;
                            }
                        }
                        Some(VncCommand::KeyEvent { down, keysym }) => {
                            if !view_only.load(Ordering::Acquire)
                                && send_key_event(&mut write_half, down, keysym).await.is_err()
                            {
                                disconnect_reason = "VNC desconectado".to_string();
                                break;
                            }
                        }
                        Some(VncCommand::PointerEvent { button_mask, x, y }) => {
                            if !view_only.load(Ordering::Acquire)
                                && send_pointer_event(&mut write_half, button_mask, x, y).await.is_err()
                            {
                                disconnect_reason = "VNC desconectado".to_string();
                                break;
                            }
                        }
                    }
                }
                _ = async {
                    if let Some(deadline) = pending_req_at {
                        tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)).await;
                    }
                }, if pending_req_at.is_some() => {
                    pending_req_at = None;
                    if !hidden.load(Ordering::Acquire) {
                        let (cur_w, cur_h) = fb.size();
                        if cur_w > 0 && cur_h > 0 {
                            fw = cur_w as u16;
                            fh = cur_h as u16;
                            if send_fb_update_request(&mut write_half, true, 0, 0, fw, fh).await.is_err() {
                                disconnect_reason = "VNC desconectado".to_string();
                                break;
                            }
                            last_req_at = Instant::now();
                        }
                    }
                }
                _ = watchdog.tick() => {
                    if let Some(probe_t) = probe_sent_at {
                        if probe_t.elapsed() >= Duration::from_secs(10) {
                            disconnect_reason = "VNC congelado — reconectando...".to_string();
                            break;
                        }
                    } else if last_activity.elapsed() >= Duration::from_secs(12) {
                        if send_fb_update_request(&mut write_half, false, 0, 0, 1, 1).await.is_err() {
                            disconnect_reason = "VNC desconectado".to_string();
                            break;
                        }
                        probe_sent_at = Some(Instant::now());
                    } else if !hidden.load(Ordering::Acquire) && last_full_refresh.elapsed() >= Duration::from_secs(30) {
                        let (cur_w, cur_h) = fb.size();
                        if cur_w > 0 && cur_h > 0 {
                            fw = cur_w as u16;
                            fh = cur_h as u16;
                            let _ = send_fb_update_request(&mut write_half, false, 0, 0, fw, fh).await;
                            last_full_refresh = Instant::now();
                        }
                    }
                }
                msg_res = reader.read_u8() => {
                    let msg_type = match msg_res {
                        Ok(t) => t,
                        Err(_) => {
                            disconnect_reason = "VNC desconectado".to_string();
                            break;
                        }
                    };
                    last_activity = Instant::now();
                    probe_sent_at = None;

                    match msg_type {
                        0 => {
                            // FramebufferUpdate
                            if reader.read_u8().await.is_err() {
                                disconnect_reason = "VNC erro de protocolo".to_string();
                                break;
                            }
                            let num_rects = match reader.read_u16().await {
                                Ok(n) => n,
                                Err(_) => {
                                    disconnect_reason = "VNC erro de protocolo".to_string();
                                    break;
                                }
                            };
                            let mut err_msg = None;
                            for _ in 0..num_rects {
                                let mut rhdr = [0u8; 12];
                                if reader.read_exact(&mut rhdr).await.is_err() {
                                    err_msg = Some("VNC conexão encerrada".to_string());
                                    break;
                                }
                                let rx = u16::from_be_bytes([rhdr[0], rhdr[1]]);
                                let ry = u16::from_be_bytes([rhdr[2], rhdr[3]]);
                                let rw = u16::from_be_bytes([rhdr[4], rhdr[5]]);
                                let rh = u16::from_be_bytes([rhdr[6], rhdr[7]]);
                                let enc = i32::from_be_bytes([rhdr[8], rhdr[9], rhdr[10], rhdr[11]]);
                                match decoders.decode_rect(&mut reader, &fb, rx, ry, rw, rh, enc).await {
                                    Ok(true) => break, // LastRect
                                    Ok(false) => {
                                        let _ = enc;
                                    }
                                    Err(e) => {
                                        err_msg = Some(format!("Erro VNC: {e}"));
                                        break;
                                    }
                                }
                            }
                            if let Some(m) = err_msg {
                                disconnect_reason = m;
                                break;
                            }
                            if !hidden.load(Ordering::Acquire) {
                                let min_interval = Duration::from_millis(
                                    (1000 / max_fps.load(Ordering::Relaxed).clamp(1, 30)) as u64,
                                );
                                if last_req_at.elapsed() >= min_interval {
                                    let (cur_w, cur_h) = fb.size();
                                    if cur_w > 0 && cur_h > 0 {
                                        fw = cur_w as u16;
                                        fh = cur_h as u16;
                                        if send_fb_update_request(&mut write_half, true, 0, 0, fw, fh).await.is_err() {
                                            disconnect_reason = "VNC desconectado".to_string();
                                            break;
                                        }
                                        last_req_at = Instant::now();
                                        pending_req_at = None;
                                    }
                                } else {
                                    pending_req_at = Some(last_req_at + min_interval);
                                }
                            }
                        }
                        1 => {
                            // SetColourMapEntries
                            let mut hdr = [0u8; 5];
                            if reader.read_exact(&mut hdr).await.is_err() {
                                disconnect_reason = "VNC desconectado".to_string();
                                break;
                            }
                            let n = u16::from_be_bytes([hdr[3], hdr[4]]) as usize;
                            let mut skip = vec![0u8; n * 6];
                            if reader.read_exact(&mut skip).await.is_err() {
                                disconnect_reason = "VNC desconectado".to_string();
                                break;
                            }
                        }
                        2 => {
                            // Bell (no payload)
                        }
                        3 => {
                            // ServerCutText
                            let mut hdr = [0u8; 7];
                            if reader.read_exact(&mut hdr).await.is_err() {
                                disconnect_reason = "VNC desconectado".to_string();
                                break;
                            }
                            let len = u32::from_be_bytes([hdr[3], hdr[4], hdr[5], hdr[6]]) as usize;
                            let mut skip = vec![0u8; len.min(1024 * 1024)];
                            if reader.read_exact(&mut skip).await.is_err() {
                                disconnect_reason = "VNC desconectado".to_string();
                                break;
                            }
                        }
                        _ => {
                            disconnect_reason = format!("Mensagem VNC desconhecida: {msg_type}");
                            break;
                        }
                    }
                }
            }
        }

        *status.write() = StreamStatus::Offline(disconnect_reason);
        sleep_or_stop(&stopped, &mut cmd_rx, BACKOFF_SECS[attempt.min(3)]).await;
        attempt += 1;
    }
}

async fn sleep_or_stop(
    stopped: &AtomicBool,
    cmd_rx: &mut mpsc::UnboundedReceiver<VncCommand>,
    secs: u64,
) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
    while tokio::time::Instant::now() < deadline {
        if stopped.load(Ordering::Acquire) {
            return;
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(200)) => {}
            cmd = cmd_rx.recv() => {
                if matches!(cmd, Some(VncCommand::Stop) | None) {
                    stopped.store(true, Ordering::Release);
                    return;
                }
            }
        }
    }
}

struct ReunitedRef<'a, R, W> {
    r: &'a mut R,
    w: &'a mut W,
}

impl<R: tokio::io::AsyncRead + Unpin, W: Unpin> tokio::io::AsyncRead for ReunitedRef<'_, R, W> {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.get_mut().r).poll_read(cx, buf)
    }
}

impl<R: Unpin, W: tokio::io::AsyncWrite + Unpin> tokio::io::AsyncWrite for ReunitedRef<'_, R, W> {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut self.get_mut().w).poll_write(cx, buf)
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.get_mut().w).poll_flush(cx)
    }

    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.get_mut().w).poll_shutdown(cx)
    }
}
