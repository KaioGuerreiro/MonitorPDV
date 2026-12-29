use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::StreamExt;
use monitor_core::{StreamStatus, VideoFrame};
use parking_lot::{Mutex, RwLock};
use retina::client::{
    PlayOptions, Session, SessionOptions, SetupOptions, TcpTransportOptions, Transport,
};
use retina::codec::{CodecItem, ParametersRef};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use url::Url;

use crate::mf_decoder::{MfVideoDecoder, VideoCodec};
use crate::mjpeg_decoder::decode_mjpeg_to_rgba;

#[derive(Debug, Clone)]
pub struct RtspTestResult {
    pub ok: bool,
    pub message: String,
}

pub async fn test_rtsp_connection(rtsp_url: &str) -> RtspTestResult {
    let clean = rtsp_url.trim();
    if clean.is_empty() {
        return RtspTestResult {
            ok: false,
            message: "URL RTSP não informada ou DVR inválido.".to_string(),
        };
    }

    let parsed = match Url::parse(clean) {
        Ok(u) if u.scheme().eq_ignore_ascii_case("rtsp") => u,
        _ => {
            return RtspTestResult {
                ok: false,
                message: "Formato de URL RTSP inválido.".to_string(),
            };
        }
    };

    let host = match parsed.host_str() {
        Some(h) if !h.is_empty() => h,
        _ => {
            return RtspTestResult {
                ok: false,
                message: "Host RTSP inválido.".to_string(),
            };
        }
    };
    let port = parsed.port().unwrap_or(554);
    let mut sanitized = format!("rtsp://{host}:{port}{}", parsed.path());
    if let Some(q) = parsed.query() {
        sanitized.push('?');
        sanitized.push_str(q);
    }

    let addr = format!("{host}:{port}");
    let mut stream = match tokio::time::timeout(Duration::from_secs(4), TcpStream::connect(&addr)).await
    {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => {
            return RtspTestResult {
                ok: false,
                message: format!("Erro TCP ({e}) em {addr}"),
            };
        }
        Err(_) => {
            return RtspTestResult {
                ok: false,
                message: format!("Tempo esgotado conectando ao RTSP {addr}"),
            };
        }
    };

    let req = format!(
        "OPTIONS {sanitized} RTSP/1.0\r\nCSeq: 1\r\nUser-Agent: MonitorPDV/1.0\r\n\r\n"
    );
    if let Err(e) = stream.write_all(req.as_bytes()).await {
        return RtspTestResult {
            ok: false,
            message: format!("Erro enviando OPTIONS RTSP: {e}"),
        };
    }
    let _ = stream.flush().await;

    let mut buf = [0u8; 512];
    match tokio::time::timeout(Duration::from_secs(4), stream.read(&mut buf)).await {
        Ok(Ok(n)) if n > 0 => {
            let text = String::from_utf8_lossy(&buf[..n]);
            let first = text.lines().next().unwrap_or("").trim().to_string();
            if first.starts_with("RTSP/") {
                RtspTestResult {
                    ok: true,
                    message: format!("Câmera/DVR respondeu: {first}"),
                }
            } else {
                RtspTestResult {
                    ok: true,
                    message: format!("Porta RTSP {addr} acessível."),
                }
            }
        }
        Ok(Ok(_)) => RtspTestResult {
            ok: false,
            message: format!("Conexão encerrada por {addr} sem resposta RTSP."),
        },
        Ok(Err(e)) => RtspTestResult {
            ok: false,
            message: format!("Erro lendo resposta RTSP de {addr}: {e}"),
        },
        Err(_) => RtspTestResult {
            ok: false,
            message: format!(
                "Porta {port} aberta em {host}, mas não respondeu RTSP (se for porta do iVMS-4200, use o padrão \"Hikvision SDK / iVMS-4200\")."
            ),
        },
    }
}

/// Converts AVCC (`avcC`) or HVCC (`hvcC`) extra data into Annex-B parameter set NALUs.
pub fn extra_data_to_annexb(extra: &[u8], is_hevc: bool) -> Vec<u8> {
    let mut out = Vec::new();
    if is_hevc {
        if extra.len() < 23 {
            return out;
        }
        let num_arrays = extra[22] as usize;
        let mut pos = 23usize;
        for _ in 0..num_arrays {
            if pos + 3 > extra.len() {
                break;
            }
            let num_nalus = u16::from_be_bytes([extra[pos + 1], extra[pos + 2]]) as usize;
            pos += 3;
            for _ in 0..num_nalus {
                if pos + 2 > extra.len() {
                    return out;
                }
                let nlen = u16::from_be_bytes([extra[pos], extra[pos + 1]]) as usize;
                pos += 2;
                if pos + nlen > extra.len() {
                    return out;
                }
                out.extend_from_slice(&[0, 0, 0, 1]);
                out.extend_from_slice(&extra[pos..pos + nlen]);
                pos += nlen;
            }
        }
    } else {
        if extra.len() < 7 {
            return out;
        }
        let num_sps = (extra[5] & 0x1F) as usize;
        let mut pos = 6usize;
        for _ in 0..num_sps {
            if pos + 2 > extra.len() {
                return out;
            }
            let len = u16::from_be_bytes([extra[pos], extra[pos + 1]]) as usize;
            pos += 2;
            if pos + len > extra.len() {
                return out;
            }
            out.extend_from_slice(&[0, 0, 0, 1]);
            out.extend_from_slice(&extra[pos..pos + len]);
            pos += len;
        }
        if pos >= extra.len() {
            return out;
        }
        let num_pps = extra[pos] as usize;
        pos += 1;
        for _ in 0..num_pps {
            if pos + 2 > extra.len() {
                return out;
            }
            let len = u16::from_be_bytes([extra[pos], extra[pos + 1]]) as usize;
            pos += 2;
            if pos + len > extra.len() {
                return out;
            }
            out.extend_from_slice(&[0, 0, 0, 1]);
            out.extend_from_slice(&extra[pos..pos + len]);
            pos += len;
        }
    }
    out
}

/// Converts 4-byte length-prefixed AVCC/HVCC NALUs into Annex-B (`00 00 00 01`).
pub fn length_prefixed_to_annexb(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 16);
    let mut pos = 0usize;
    while pos + 4 <= data.len() {
        let len = u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
        pos += 4;
        if len == 0 || pos + len > data.len() {
            break;
        }
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(&data[pos..pos + len]);
        pos += len;
    }
    out
}

pub async fn run_rtsp_loop(
    raw_url: String,
    frame_slot: Arc<Mutex<Option<VideoFrame>>>,
    status_slot: Arc<RwLock<StreamStatus>>,
    hidden: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
    max_fps: Arc<AtomicU32>,
) {
    const BACKOFF_SECS: [u64; 4] = [3, 5, 10, 15];
    let mut attempt = 0usize;

    let mut parsed = match Url::parse(raw_url.trim()) {
        Ok(u) => u,
        Err(e) => {
            *status_slot.write() = StreamStatus::Offline(format!("URL RTSP inválida: {e}"));
            return;
        }
    };

    let creds = if !parsed.username().is_empty() {
        let user = percent_decode(parsed.username());
        let pass = parsed.password().map(percent_decode).unwrap_or_default();
        let _ = parsed.set_username("");
        let _ = parsed.set_password(None);
        Some(retina::client::Credentials {
            username: user,
            password: pass,
        })
    } else {
        None
    };

    while !stopped.load(Ordering::Acquire) {
        *status_slot.write() = StreamStatus::Connecting("Conectando RTSP...".to_string());

        let mut opts = SessionOptions::default().user_agent("MonitorPDV/1.0".to_string());
        if let Some(c) = creds.clone() {
            opts = opts.creds(Some(c));
        }

        let mut session = match tokio::time::timeout(
            Duration::from_secs(12),
            Session::describe(parsed.clone(), opts),
        )
        .await
        {
            Ok(Ok(s)) => s,
            Ok(Err(e)) => {
                *status_slot.write() = StreamStatus::Offline(format!("Erro RTSP: {e}"));
                sleep_stop(&stopped, BACKOFF_SECS[attempt.min(3)]).await;
                attempt += 1;
                continue;
            }
            Err(_) => {
                *status_slot.write() = StreamStatus::Offline("Timeout RTSP".to_string());
                sleep_stop(&stopped, BACKOFF_SECS[attempt.min(3)]).await;
                attempt += 1;
                continue;
            }
        };

        let Some(video_idx) = session.streams().iter().position(|s| s.media() == "video") else {
            *status_slot.write() = StreamStatus::Offline("Stream sem trilha de vídeo".to_string());
            return;
        };

        let encoding_name = session.streams()[video_idx].encoding_name().to_lowercase();
        let mut param_annexb = Vec::new();
        let is_mjpeg = encoding_name == "jpeg";
        let is_hevc = encoding_name == "h265" || encoding_name == "hevc";

        if !is_mjpeg {
            if let Some(ParametersRef::Video(vp)) = session.streams()[video_idx].parameters() {
                param_annexb = extra_data_to_annexb(vp.extra_data(), is_hevc);
            }
        }

        if let Err(e) = session
            .setup(
                video_idx,
                SetupOptions::default()
                    .transport(Transport::Tcp(TcpTransportOptions::default())),
            )
            .await
        {
            *status_slot.write() = StreamStatus::Offline(format!("SETUP RTSP falhou: {e}"));
            sleep_stop(&stopped, BACKOFF_SECS[attempt.min(3)]).await;
            attempt += 1;
            continue;
        }

        let mut demuxed = match session.play(PlayOptions::default()).await {
            Ok(played) => match played.demuxed() {
                Ok(d) => d,
                Err(e) => {
                    *status_slot.write() = StreamStatus::Offline(format!("Demux RTSP falhou: {e}"));
                    sleep_stop(&stopped, BACKOFF_SECS[attempt.min(3)]).await;
                    attempt += 1;
                    continue;
                }
            },
            Err(e) => {
                *status_slot.write() = StreamStatus::Offline(format!("PLAY RTSP falhou: {e}"));
                sleep_stop(&stopped, BACKOFF_SECS[attempt.min(3)]).await;
                attempt += 1;
                continue;
            }
        };

        let mut decoder: Option<MfVideoDecoder> = if !is_mjpeg {
            let codec = if is_hevc {
                VideoCodec::Hevc
            } else {
                VideoCodec::H264
            };
            match MfVideoDecoder::new(codec) {
                Ok(d) => Some(d),
                Err(msg) => {
                    *status_slot.write() = StreamStatus::Offline(msg);
                    return;
                }
            }
        } else {
            None
        };

        let mut mjpeg_seq = 0u64;
        let mut sent_params = false;
        let mut online_sent = false;
        let mut last_emit: Option<Instant> = None;
        attempt = 0;

        while !stopped.load(Ordering::Acquire) {
            let item = tokio::time::timeout(Duration::from_secs(15), demuxed.next()).await;
            match item {
                Ok(Some(Ok(CodecItem::VideoFrame(vf)))) => {
                    if vf.stream_id() != video_idx {
                        continue;
                    }
                    if is_mjpeg {
                        if hidden.load(Ordering::Acquire) {
                            continue;
                        }
                        let min_ms =
                            (1000 / max_fps.load(Ordering::Relaxed).clamp(1, 30)) as u64;
                        if last_emit.is_some_and(|t| t.elapsed() < Duration::from_millis(min_ms)) {
                            continue;
                        }
                        mjpeg_seq += 1;
                        if let Ok(frame) = decode_mjpeg_to_rgba(vf.data(), mjpeg_seq) {
                            if !online_sent {
                                online_sent = true;
                                *status_slot.write() =
                                    StreamStatus::Online("RTSP MJPEG ao vivo".to_string());
                            }
                            *frame_slot.lock() = Some(frame);
                            last_emit = Some(Instant::now());
                        }
                    } else if let Some(dec) = decoder.as_mut() {
                        if !sent_params || vf.is_random_access_point() {
                            if !param_annexb.is_empty() {
                                let _ = dec.decode_annexb(&param_annexb);
                            }
                            sent_params = true;
                        }
                        let annexb = length_prefixed_to_annexb(vf.data());
                        if let Ok(decoded_frames) = dec.decode_annexb(&annexb) {
                            if !decoded_frames.is_empty() && !online_sent {
                                online_sent = true;
                                let label = if is_hevc {
                                    "RTSP H.265 (MF NV12)"
                                } else {
                                    "RTSP H.264 (MF NV12)"
                                };
                                *status_slot.write() = StreamStatus::Online(label.to_string());
                            }
                            if !hidden.load(Ordering::Acquire) {
                                let min_ms =
                                    (1000 / max_fps.load(Ordering::Relaxed).clamp(1, 30)) as u64;
                                if last_emit
                                    .is_some_and(|t| t.elapsed() < Duration::from_millis(min_ms))
                                {
                                    continue;
                                }
                                if let Some(last) = decoded_frames.into_iter().last() {
                                    *frame_slot.lock() = Some(last);
                                    last_emit = Some(Instant::now());
                                }
                            }
                        }
                    }
                }
                Ok(Some(Ok(_))) => {}
                Ok(Some(Err(e))) => {
                    *status_slot.write() = StreamStatus::Offline(format!("RTSP erro: {e}"));
                    break;
                }
                Ok(None) => {
                    *status_slot.write() = StreamStatus::Offline("RTSP encerrado".to_string());
                    break;
                }
                Err(_) => {
                    *status_slot.write() =
                        StreamStatus::Offline("Câmera congelada — reconectando...".to_string());
                    break;
                }
            }
        }

        sleep_stop(&stopped, BACKOFF_SECS[attempt.min(3)]).await;
        attempt += 1;
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

async fn sleep_stop(stopped: &AtomicBool, secs: u64) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
    while tokio::time::Instant::now() < deadline {
        if stopped.load(Ordering::Acquire) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}
