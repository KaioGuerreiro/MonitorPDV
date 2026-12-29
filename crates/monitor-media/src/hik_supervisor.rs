use std::collections::HashMap;
use std::io::{BufReader, BufWriter};
use std::net::TcpListener;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use bytes::Bytes;
use monitor_core::{
    read_frame_sync, write_control_sync, DvrConfig, HikCommand, HikEvent, HikTestResult, IpcFrame,
    StreamStatus, VideoFrame,
};
use parking_lot::{Mutex, RwLock};
use rand::RngCore;
use tokio::sync::oneshot;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn find_hik_daemon_path() -> Option<PathBuf> {
    let exe_name = "monitor-pdv-hik.exe";
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(base) = exe.parent() {
            candidates.push(base.join(exe_name));
            let mut anc = Some(base);
            for _ in 0..6 {
                if let Some(dir) = anc {
                    candidates.push(
                        dir.join("target")
                            .join("i686-pc-windows-gnullvm")
                            .join("release")
                            .join(exe_name),
                    );
                    candidates.push(
                        dir.join("target")
                            .join("i686-pc-windows-gnullvm")
                            .join("debug")
                            .join(exe_name),
                    );
                    anc = dir.parent();
                }
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join(exe_name));
        candidates.push(
            cwd.join("target")
                .join("i686-pc-windows-gnullvm")
                .join("release")
                .join(exe_name),
        );
        candidates.push(
            cwd.join("target")
                .join("i686-pc-windows-gnullvm")
                .join("debug")
                .join(exe_name),
        );
    }
    candidates.into_iter().find(|p| p.exists())
}

pub struct HikStreamTargets {
    pub frame: Arc<Mutex<Option<VideoFrame>>>,
    pub status: Arc<RwLock<StreamStatus>>,
}

struct SharedState {
    pending_tests: Mutex<HashMap<u64, oneshot::Sender<HikTestResult>>>,
    streams: Mutex<HashMap<u32, HikStreamTargets>>,
    cmd_tx: Mutex<Option<mpsc::Sender<HikCommand>>>,
    connected: AtomicBool,
    stopping: AtomicBool,
    child_pid: AtomicU32,
}

pub struct HikSupervisor {
    shared: Arc<SharedState>,
    next_stream_id: AtomicU32,
    next_req_id: AtomicU64,
    daemon_thread: Mutex<Option<JoinHandle<()>>>,
}

impl Default for HikSupervisor {
    fn default() -> Self {
        Self::new()
    }
}

impl HikSupervisor {
    pub fn new() -> Self {
        let shared = Arc::new(SharedState {
            pending_tests: Mutex::new(HashMap::new()),
            streams: Mutex::new(HashMap::new()),
            cmd_tx: Mutex::new(None),
            connected: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            child_pid: AtomicU32::new(0),
        });

        let thread_shared = shared.clone();
        let daemon_thread = thread::Builder::new()
            .name("hik-supervisor".to_string())
            .spawn(move || supervisor_loop(thread_shared))
            .ok();

        Self {
            shared,
            next_stream_id: AtomicU32::new(1),
            next_req_id: AtomicU64::new(1),
            daemon_thread: Mutex::new(daemon_thread),
        }
    }

    pub fn is_connected(&self) -> bool {
        self.shared.connected.load(Ordering::Acquire)
    }

    pub fn child_pid(&self) -> u32 {
        self.shared.child_pid.load(Ordering::Acquire)
    }

    pub async fn wait_ready(&self, timeout: Duration) -> bool {
        let deadline = tokio::time::Instant::now() + timeout;
        while tokio::time::Instant::now() < deadline {
            if self.is_connected() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        self.is_connected()
    }

    pub async fn test_dvr(&self, dvr: &DvrConfig, timeout_ms: u32) -> HikTestResult {
        if !self.wait_ready(Duration::from_secs(6)).await {
            return HikTestResult {
                ok: false,
                error_code: -2,
                analog_channels: 0,
                ip_channels: 0,
                start_chan: 1,
                start_d_chan: 33,
                serial: String::new(),
                active_analog_channels: Vec::new(),
                active_ip_channels: Vec::new(),
                channels: Vec::new(),
                message: "Daemon monitor-pdv-hik.exe indisponível.".to_string(),
            };
        }

        let req_id = self.next_req_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.shared.pending_tests.lock().insert(req_id, tx);

        let sent = self.send_command(HikCommand::TestDvr {
            request_id: req_id,
            ip: dvr.ip.clone(),
            port: if dvr.port == 0 {
                dvr.sdk_port.unwrap_or(8000)
            } else {
                dvr.port
            },
            user: dvr.user.clone(),
            pass: dvr.pass.clone(),
            timeout_ms,
        });

        if !sent {
            self.shared.pending_tests.lock().remove(&req_id);
            return HikTestResult {
                ok: false,
                error_code: -3,
                analog_channels: 0,
                ip_channels: 0,
                start_chan: 1,
                start_d_chan: 33,
                serial: String::new(),
                active_analog_channels: Vec::new(),
                active_ip_channels: Vec::new(),
                channels: Vec::new(),
                message: "Falha ao enviar comando de teste ao daemon Hikvision.".to_string(),
            };
        }

        match tokio::time::timeout(Duration::from_millis(timeout_ms as u64 + 6000), rx).await {
            Ok(Ok(res)) => res,
            _ => {
                self.shared.pending_tests.lock().remove(&req_id);
                HikTestResult {
                    ok: false,
                    error_code: -4,
                    analog_channels: 0,
                    ip_channels: 0,
                    start_chan: 1,
                    start_d_chan: 33,
                    serial: String::new(),
                    active_analog_channels: Vec::new(),
                    active_ip_channels: Vec::new(),
                    channels: Vec::new(),
                    message: "Tempo esgotado aguardando resposta do DVR via SDK.".to_string(),
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn subscribe(
        &self,
        dvr: &DvrConfig,
        channel: u32,
        subtype: u32,
        paused: bool,
        max_fps: u32,
        max_width: u32,
        targets: HikStreamTargets,
    ) -> u32 {
        let stream_id = self.next_stream_id.fetch_add(1, Ordering::Relaxed);
        self.shared.streams.lock().insert(stream_id, targets);
        self.send_command(HikCommand::Subscribe {
            stream_id,
            ip: dvr.ip.clone(),
            port: if dvr.port == 0 {
                dvr.sdk_port.unwrap_or(8000)
            } else {
                dvr.port
            },
            user: dvr.user.clone(),
            pass: dvr.pass.clone(),
            channel,
            subtype,
            paused,
            max_fps,
            max_width,
            secret_key: String::new(),
        });
        stream_id
    }

    pub fn update_stream(&self, stream_id: u32, paused: bool, max_fps: u32) {
        self.send_command(HikCommand::UpdateStream {
            stream_id,
            paused,
            max_fps,
        });
    }

    pub fn unsubscribe(&self, stream_id: u32) {
        self.shared.streams.lock().remove(&stream_id);
        self.send_command(HikCommand::Unsubscribe { stream_id });
    }

    fn send_command(&self, cmd: HikCommand) -> bool {
        if let Some(tx) = self.shared.cmd_tx.lock().as_ref() {
            tx.send(cmd).is_ok()
        } else {
            false
        }
    }

    pub fn shutdown(&self) {
        self.shared.stopping.store(true, Ordering::Release);
        let _ = self.send_command(HikCommand::Shutdown);
        let handle = self.daemon_thread.lock().take();
        if let Some(h) = handle {
            let _ = h.join();
        }
    }
}

impl Drop for HikSupervisor {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn supervisor_loop(shared: Arc<SharedState>) {
    while !shared.stopping.load(Ordering::Acquire) {
        let Some(daemon_path) = find_hik_daemon_path() else {
            log::warn!("monitor-pdv-hik.exe não encontrado; tentando novamente em 3s...");
            sleep_stop(&shared.stopping, 3000);
            continue;
        };

        let listener = match TcpListener::bind("127.0.0.1:0") {
            Ok(l) => l,
            Err(e) => {
                log::error!("HikSupervisor bind falhou: {e}");
                sleep_stop(&shared.stopping, 2000);
                continue;
            }
        };
        let port = match listener.local_addr() {
            Ok(a) => a.port(),
            Err(_) => {
                sleep_stop(&shared.stopping, 2000);
                continue;
            }
        };
        let _ = listener.set_nonblocking(true);

        let mut token_bytes = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut token_bytes);
        let token = hex::encode(token_bytes);

        let parent_pid = std::process::id();
        let mut child: Child = match Command::new(&daemon_path)
            .args([
                "--daemon",
                "--connect",
                &format!("127.0.0.1:{port}"),
                "--token",
                &token,
                "--parent-pid",
                &parent_pid.to_string(),
            ])
            .current_dir(daemon_path.parent().unwrap_or_else(|| std::path::Path::new(".")))
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                log::error!("Falha ao iniciar {}: {e}", daemon_path.display());
                sleep_stop(&shared.stopping, 3000);
                continue;
            }
        };
        shared.child_pid.store(child.id(), Ordering::Release);

        // Wait up to 10s for daemon to connect back
        let accept_deadline = std::time::Instant::now() + Duration::from_secs(10);
        let accepted = loop {
            if shared.stopping.load(Ordering::Acquire) {
                break None;
            }
            match listener.accept() {
                Ok((stream, _)) => break Some(stream),
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    if let Ok(Some(status)) = child.try_wait() {
                        log::warn!("monitor-pdv-hik.exe encerrou antes de conectar: {status}");
                        break None;
                    }
                    if std::time::Instant::now() >= accept_deadline {
                        log::warn!("Timeout aguardando conexão do monitor-pdv-hik.exe");
                        break None;
                    }
                    thread::sleep(Duration::from_millis(30));
                }
                Err(_) => break None,
            }
        };

        let Some(stream) = accepted else {
            terminate_child(&mut child);
            shared.child_pid.store(0, Ordering::Release);
            if !shared.stopping.load(Ordering::Acquire) {
                sleep_stop(&shared.stopping, 1500);
            }
            continue;
        };

        let _ = stream.set_nonblocking(false);
        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let write_stream = match stream.try_clone() {
            Ok(s) => s,
            Err(_) => {
                terminate_child(&mut child);
                shared.child_pid.store(0, Ordering::Release);
                continue;
            }
        };

        let mut reader = BufReader::with_capacity(256 * 1024, stream);
        // Verify Auth token
        let authed = match read_frame_sync(&mut reader) {
            Ok(IpcFrame::Control(raw)) => match serde_json::from_slice::<HikCommand>(&raw) {
                Ok(HikCommand::Auth { token: got }) => got == token,
                _ => false,
            },
            _ => false,
        };
        if !authed {
            log::warn!("monitor-pdv-hik.exe falhou na autenticação IPC");
            terminate_child(&mut child);
            shared.child_pid.store(0, Ordering::Release);
            continue;
        }

        let _ = reader.get_ref().set_read_timeout(Some(Duration::from_millis(500)));
        let (cmd_tx, cmd_rx) = mpsc::channel::<HikCommand>();
        *shared.cmd_tx.lock() = Some(cmd_tx);
        shared.connected.store(true, Ordering::Release);

        let writer_stop = Arc::new(AtomicBool::new(false));
        let w_stop_clone = writer_stop.clone();
        let writer_handle = thread::Builder::new()
            .name("hik-sup-writer".to_string())
            .spawn(move || {
                let mut writer = BufWriter::new(write_stream);
                while !w_stop_clone.load(Ordering::Acquire) {
                    match cmd_rx.recv_timeout(Duration::from_millis(200)) {
                        Ok(cmd) => {
                            let is_shutdown = matches!(cmd, HikCommand::Shutdown);
                            if write_control_sync(&mut writer, &cmd).is_err() || is_shutdown {
                                break;
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .ok();

        while !shared.stopping.load(Ordering::Acquire) {
            match read_frame_sync(&mut reader) {
                Ok(IpcFrame::Control(raw)) => {
                    let Ok(ev) = serde_json::from_slice::<HikEvent>(&raw) else {
                        continue;
                    };
                    match ev {
                        HikEvent::TestDvrResult { request_id, result } => {
                            if let Some(tx) = shared.pending_tests.lock().remove(&request_id) {
                                let _ = tx.send(result);
                            }
                        }
                        HikEvent::StreamStatus {
                            stream_id,
                            state,
                            message,
                        } => {
                            if let Some(t) = shared.streams.lock().get(&stream_id) {
                                *t.status.write() = match state.as_str() {
                                    "online" => StreamStatus::Online(message),
                                    "offline" => StreamStatus::Offline(message),
                                    _ => StreamStatus::Connecting(message),
                                };
                            }
                        }
                        HikEvent::AuthOk | HikEvent::AuthFailed { .. } => {}
                    }
                }
                Ok(IpcFrame::Yv12(pkt)) => {
                    if let Some(t) = shared.streams.lock().get(&pkt.stream_id) {
                        *t.frame.lock() = Some(VideoFrame::yv12(
                            pkt.width,
                            pkt.height,
                            Bytes::from(pkt.data),
                            pkt.seq,
                        ));
                    }
                }
                Err(ref e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) =>
                {
                    if let Ok(Some(_)) = child.try_wait() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }

        shared.connected.store(false, Ordering::Release);
        *shared.cmd_tx.lock() = None;
        writer_stop.store(true, Ordering::Release);
        if let Some(wh) = writer_handle {
            let _ = wh.join();
        }
        // Fail any in-flight DVR test requests cleanly
        for (_, tx) in shared.pending_tests.lock().drain() {
            let _ = tx.send(HikTestResult {
                ok: false,
                error_code: -5,
                analog_channels: 0,
                ip_channels: 0,
                start_chan: 1,
                start_d_chan: 33,
                serial: String::new(),
                active_analog_channels: Vec::new(),
                active_ip_channels: Vec::new(),
                channels: Vec::new(),
                message: "Daemon Hikvision desconectado.".to_string(),
            });
        }
        terminate_child(&mut child);
        shared.child_pid.store(0, Ordering::Release);

        if !shared.stopping.load(Ordering::Acquire) {
            sleep_stop(&shared.stopping, 1500);
        }
    }
}

fn terminate_child(child: &mut Child) {
    let deadline = std::time::Instant::now() + Duration::from_millis(800);
    while std::time::Instant::now() < deadline {
        if let Ok(Some(_)) = child.try_wait() {
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn sleep_stop(flag: &AtomicBool, ms: u64) {
    let deadline = std::time::Instant::now() + Duration::from_millis(ms);
    while std::time::Instant::now() < deadline {
        if flag.load(Ordering::Acquire) {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
}
