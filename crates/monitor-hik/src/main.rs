mod isapi;
mod sdk;
mod session_pool;
mod stream_worker;

use std::collections::HashMap;
use std::io::{BufReader, BufWriter};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use monitor_core::{
    decode_base64_url, read_frame_sync, write_control_sync, write_yv12_sync, HikCommand, HikEvent,
    HikTestResult, IpcFrame, Yv12Packet,
};

use crate::isapi::parse_channels_xml;
use crate::sdk::{extract_ascii, find_sdk_directory, translate_error, HikSdk};
use crate::session_pool::{DvrKey, SessionPool};
use crate::stream_worker::{StreamParams, StreamWorker};

enum OutMsg {
    Event(HikEvent),
    Frame(Yv12Packet),
    Stop,
}

fn run_test_dvr(
    sdk: &HikSdk,
    ip: &str,
    port: u16,
    user: &str,
    pass: &str,
    timeout_ms: u32,
) -> HikTestResult {
    if ip.trim().is_empty() || port == 0 {
        return HikTestResult {
            ok: false,
            error_code: -1,
            analog_channels: 0,
            ip_channels: 0,
            start_chan: 1,
            start_d_chan: 33,
            serial: String::new(),
            active_analog_channels: Vec::new(),
            active_ip_channels: Vec::new(),
            channels: Vec::new(),
            message: "IP ou porta do DVR inválido.".to_string(),
        };
    }

    sdk.set_connect_time(timeout_ms);
    let (user_id, dev_info) = match sdk.login_v40(ip.trim(), port, user, pass) {
        Ok(v) => v,
        Err(err) => {
            return HikTestResult {
                ok: false,
                error_code: err as i64,
                analog_channels: 0,
                ip_channels: 0,
                start_chan: 1,
                start_d_chan: 33,
                serial: String::new(),
                active_analog_channels: Vec::new(),
                active_ip_channels: Vec::new(),
                channels: Vec::new(),
                message: format!(
                    "Falha ao conectar em {ip}:{port} — {} (código {err})",
                    translate_error(err)
                ),
            };
        }
    };

    let analog_count = dev_info.by_chan_num as u32;
    let ip_count = (dev_info.by_ip_chan_num as u32) + ((dev_info.by_high_d_chan_num as u32) << 8);
    let start_chan = if dev_info.by_start_chan > 0 {
        dev_info.by_start_chan as u32
    } else {
        1
    };
    let start_d_chan = if dev_info.by_start_d_chan > 0 {
        dev_info.by_start_d_chan as u32
    } else {
        33
    };
    let serial = extract_ascii(&dev_info.s_serial_number);

    let analog_xml = sdk.isapi_get(user_id, "/ISAPI/System/Video/inputs/channels", 65536);
    let proxy_xml = sdk.isapi_get(user_id, "/ISAPI/ContentMgmt/InputProxy/channels", 131072);
    let parsed = parse_channels_xml(analog_xml.as_deref(), proxy_xml.as_deref());

    sdk.logout(user_id);

    let mut parts = Vec::new();
    if analog_count > 0 {
        parts.push(format!("{analog_count} analógicos"));
    }
    if ip_count > 0 {
        parts.push(format!("{ip_count} IP"));
    }
    let ch_info = if parts.is_empty() {
        "canais detectados".to_string()
    } else {
        parts.join(" + ")
    };

    HikTestResult {
        ok: true,
        error_code: 0,
        analog_channels: analog_count,
        ip_channels: ip_count,
        start_chan,
        start_d_chan,
        serial,
        active_analog_channels: parsed.active_analog,
        active_ip_channels: parsed.active_ip,
        channels: parsed.channels,
        message: format!("DVR Hikvision conectado via SDK! ({ch_info}){}", parsed.summary),
    }
}

#[cfg(windows)]
fn start_parent_exit_monitor(parent_pid: u32, shutdown_flag: Arc<AtomicBool>) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE,
    };

    if parent_pid == 0 || parent_pid == std::process::id() {
        return;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, parent_pid);
        if handle.is_null() {
            return;
        }
        let handle_addr = handle as usize;
        let _ = thread::Builder::new()
            .name("hik-parent-watch".to_string())
            .spawn(move || {
                let h = handle_addr as *mut std::ffi::c_void;
                WaitForSingleObject(h, INFINITE);
                CloseHandle(h);
                shutdown_flag.store(true, Ordering::Release);
                thread::sleep(Duration::from_millis(1200));
                std::process::exit(0);
            });
    }
}

#[cfg(not(windows))]
fn start_parent_exit_monitor(_parent_pid: u32, _shutdown_flag: Arc<AtomicBool>) {}

fn run_daemon(connect_addr: &str, token: &str, parent_pid: u32) -> Result<(), String> {
    let shutdown_flag = Arc::new(AtomicBool::new(false));
    start_parent_exit_monitor(parent_pid, shutdown_flag.clone());

    let sdk_dir = find_sdk_directory().ok_or_else(|| {
        "Bibliotecas Hikvision HCNetSDK.dll não encontradas (verifique resources/bin/hiksdk)."
            .to_string()
    })?;
    let sdk = HikSdk::load_and_init(&sdk_dir)?;
    let pool = Arc::new(SessionPool::new(sdk.clone()));

    let stream = TcpStream::connect(connect_addr)
        .map_err(|e| format!("Falha ao conectar IPC {connect_addr}: {e}"))?;
    let _ = stream.set_nodelay(true);
    let read_stream = stream
        .try_clone()
        .map_err(|e| format!("Falha ao clonar socket IPC: {e}"))?;

    let (tx, rx) = mpsc::sync_channel::<OutMsg>(64);

    // Send Auth immediately
    let mut writer = BufWriter::new(stream);
    write_control_sync(
        &mut writer,
        &HikCommand::Auth {
            token: token.to_string(),
        },
    )
    .map_err(|e| format!("Falha ao autenticar no IPC: {e}"))?;

    // Dedicated writer thread (coalesces frames under backpressure by using try_send in callbacks)
    let writer_handle = thread::Builder::new()
        .name("hik-ipc-writer".to_string())
        .spawn(move || {
            while let Ok(msg) = rx.recv() {
                match msg {
                    OutMsg::Event(ev) => {
                        if write_control_sync(&mut writer, &ev).is_err() {
                            break;
                        }
                    }
                    OutMsg::Frame(pkt) => {
                        if write_yv12_sync(
                            &mut writer,
                            pkt.stream_id,
                            pkt.width,
                            pkt.height,
                            pkt.seq,
                            &pkt.data,
                        )
                        .is_err()
                        {
                            break;
                        }
                    }
                    OutMsg::Stop => break,
                }
            }
        })
        .map_err(|e| format!("Falha ao iniciar writer IPC: {e}"))?;

    let mut reader = BufReader::new(read_stream);
    let mut workers: HashMap<u32, StreamWorker> = HashMap::new();

    let tx_frame = tx.clone();
    let on_frame: Arc<dyn Fn(Yv12Packet) + Send + Sync> = Arc::new(move |pkt| {
        // Drop frame if IPC channel is saturated (overwrite-oldest philosophy)
        let _ = tx_frame.try_send(OutMsg::Frame(pkt));
    });

    let tx_status = tx.clone();
    let on_status: Arc<dyn Fn(u32, &'static str, String) + Send + Sync> =
        Arc::new(move |stream_id, state, message| {
            let _ = tx_status.send(OutMsg::Event(HikEvent::StreamStatus {
                stream_id,
                state: state.to_string(),
                message,
            }));
        });

    while !shutdown_flag.load(Ordering::Acquire) {
        match read_frame_sync(&mut reader) {
            Ok(IpcFrame::Control(raw)) => {
                let Ok(cmd) = serde_json::from_slice::<HikCommand>(&raw) else {
                    continue;
                };
                match cmd {
                    HikCommand::TestDvr {
                        request_id,
                        ip,
                        port,
                        user,
                        pass,
                        timeout_ms,
                    } => {
                        let sdk_clone = sdk.clone();
                        let tx_res = tx.clone();
                        let _ = thread::Builder::new()
                            .name(format!("hik-test-{request_id}"))
                            .spawn(move || {
                                let result =
                                    run_test_dvr(&sdk_clone, &ip, port, &user, &pass, timeout_ms);
                                let _ = tx_res.send(OutMsg::Event(HikEvent::TestDvrResult {
                                    request_id,
                                    result,
                                }));
                            });
                    }
                    HikCommand::Subscribe {
                        stream_id,
                        ip,
                        port,
                        user,
                        pass,
                        channel,
                        subtype,
                        paused,
                        max_fps,
                        max_width,
                        secret_key,
                    } => {
                        if let Some(old) = workers.remove(&stream_id) {
                            old.stop();
                        }
                        let worker = StreamWorker::spawn(
                            sdk.clone(),
                            pool.clone(),
                            StreamParams {
                                stream_id,
                                dvr_key: DvrKey {
                                    ip,
                                    port,
                                    user,
                                    pass,
                                },
                                channel,
                                subtype,
                                paused,
                                max_fps,
                                max_width,
                                secret_key,
                            },
                            on_frame.clone(),
                            on_status.clone(),
                        );
                        workers.insert(stream_id, worker);
                    }
                    HikCommand::UpdateStream {
                        stream_id,
                        paused,
                        max_fps,
                    } => {
                        if let Some(w) = workers.get(&stream_id) {
                            w.update(paused, max_fps);
                        }
                    }
                    HikCommand::Unsubscribe { stream_id } => {
                        if let Some(old) = workers.remove(&stream_id) {
                            thread::spawn(move || old.stop());
                        }
                    }
                    HikCommand::Shutdown => {
                        break;
                    }
                    HikCommand::Auth { .. } => {}
                }
            }
            Ok(IpcFrame::Yv12(_)) => {}
            Err(_) => break,
        }
    }

    for (_, w) in workers.drain() {
        w.stop();
    }
    pool.shutdown();
    let _ = tx.send(OutMsg::Stop);
    let _ = writer_handle.join();
    Ok(())
}

fn parse_args() -> HashMap<String, String> {
    let mut opts = HashMap::new();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--test" || a == "--daemon" {
            opts.insert(a[2..].to_string(), "1".to_string());
            i += 1;
            continue;
        }
        if let Some(key) = a.strip_prefix("--") {
            if i + 1 < args.len() {
                opts.insert(key.to_lowercase(), args[i + 1].clone());
                i += 2;
                continue;
            }
        }
        i += 1;
    }
    opts
}

fn main() {
    let opts = parse_args();
    if opts.contains_key("daemon") {
        let connect = opts.get("connect").cloned().unwrap_or_default();
        let token = opts.get("token").cloned().unwrap_or_default();
        let parent_pid = opts
            .get("parent-pid")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        if connect.is_empty() || token.is_empty() {
            eprintln!("Uso: monitor-pdv-hik --daemon --connect <addr> --token <hex> [--parent-pid <pid>]");
            std::process::exit(2);
        }
        if let Err(err) = run_daemon(&connect, &token, parent_pid) {
            eprintln!("{err}");
            std::process::exit(1);
        }
        return;
    }

    if opts.contains_key("test") {
        let ip = opts.get("ip").cloned().unwrap_or_default();
        let port = opts
            .get("port")
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(8000);
        let user = opts
            .get("user-b64")
            .and_then(|s| decode_base64_url(s))
            .or_else(|| opts.get("user").cloned())
            .unwrap_or_else(|| "admin".to_string());
        let pass = opts
            .get("pass-b64")
            .and_then(|s| decode_base64_url(s))
            .or_else(|| opts.get("pass").cloned())
            .unwrap_or_default();
        let timeout_ms = opts
            .get("timeout")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(5000);

        let Some(sdk_dir) = find_sdk_directory() else {
            let res = HikTestResult {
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
                message:
                    "Bibliotecas Hikvision HCNetSDK.dll não encontradas (verifique resources/bin/hiksdk)."
                        .to_string(),
            };
            println!("{}", serde_json::to_string(&res).unwrap());
            std::process::exit(1);
        };

        let sdk = match HikSdk::load_and_init(&sdk_dir) {
            Ok(s) => s,
            Err(msg) => {
                let res = HikTestResult {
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
                    message: msg,
                };
                println!("{}", serde_json::to_string(&res).unwrap());
                std::process::exit(1);
            }
        };

        let res = run_test_dvr(&sdk, &ip, port, &user, &pass, timeout_ms);
        let ok = res.ok;
        println!("{}", serde_json::to_string(&res).unwrap());
        std::process::exit(if ok { 0 } else { 1 });
    }

    eprintln!("Uso: monitor-pdv-hik --daemon ... | --test ...");
    std::process::exit(2);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sdk::*;

    #[test]
    fn test_ffi_struct_sizes_x86() {
        assert_eq!(std::mem::size_of::<FrameInfo>(), 24);
        assert_eq!(std::mem::size_of::<NetDvrLocalSdkPath>(), 384);
        assert_eq!(std::mem::size_of::<NetDvrDeviceInfoV30>(), 80);
        if cfg!(target_pointer_width = "32") {
            assert_eq!(std::mem::size_of::<NetDvrUserLoginInfo>(), 400);
            assert_eq!(std::mem::size_of::<NetDvrDeviceInfoV40>(), 344);
            assert_eq!(std::mem::size_of::<NetDvrXmlConfigInput>(), 56);
            assert_eq!(std::mem::size_of::<NetDvrXmlConfigOutput>(), 56);
            assert_eq!(std::mem::size_of::<NetDvrPreviewInfo>(), 280);
        }
    }

    #[test]
    fn test_isapi_channel_and_ezviz_parsers() {
        let analog = r#"
        <VideoInputChannelList>
            <VideoInputChannel>
                <id>1</id>
                <videoInputEnabled>true</videoInputEnabled>
                <resDesc>1920*1080</resDesc>
                <name>Caixa 01</name>
            </VideoInputChannel>
            <VideoInputChannel>
                <id>2</id>
                <videoInputEnabled>true</videoInputEnabled>
                <resDesc>NO VIDEO</resDesc>
                <name>Caixa 02</name>
            </VideoInputChannel>
            <VideoInputChannel>
                <id>3</id>
                <videoInputEnabled>false</videoInputEnabled>
                <name>Desligada</name>
            </VideoInputChannel>
        </VideoInputChannelList>"#;
        let proxy = r#"
        <InputProxyChannelList>
            <InputProxyChannel>
                <id>33</id>
                <name>PDV IP</name>
                <sourceInputPortDescriptor>
                    <ipAddress>192.168.1.50</ipAddress>
                </sourceInputPortDescriptor>
            </InputProxyChannel>
        </InputProxyChannelList>"#;

        let parsed = parse_channels_xml(Some(analog), Some(proxy));
        assert_eq!(parsed.active_analog, vec![1]);
        assert_eq!(parsed.active_ip, vec![33]);
        assert_eq!(parsed.channels.len(), 2);
        assert_eq!(parsed.channels[0].name, "Caixa 01");
        assert_eq!(parsed.channels[1].name, "PDV IP");
        assert!(parsed.summary.contains("Analógicos 1"));
        assert!(parsed.summary.contains("IP 33"));

        let ezviz = r#"<EZVIZ><enabled>true</enabled><verificationCode>ABCDEF</verificationCode></EZVIZ>"#;
        assert_eq!(crate::isapi::parse_ezviz_verification_code(ezviz), "ABCDEF");
    }

    #[test]
    fn test_real_hcnetsdk_init_cleanup() {
        if !cfg!(all(windows, target_arch = "x86")) {
            return;
        }
        let sdk_dir = find_sdk_directory().expect("resources/bin/hiksdk deve existir");
        let sdk = HikSdk::load_and_init(&sdk_dir).expect("HCNetSDK NET_DVR_Init deve passar");
        // Verify PlayCtrl port allocation/free cycle works cleanly too
        let port = sdk.play_get_port().expect("PlayM4_GetPort deve retornar porta válida");
        sdk.play_free_port(port);
        drop(sdk);
    }
}
