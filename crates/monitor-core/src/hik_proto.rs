use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};

pub const FRAME_TAG_CONTROL: u8 = 0;
pub const FRAME_TAG_YV12: u8 = 1;
pub const MAX_CONTROL_LEN: usize = 4 * 1024 * 1024;
pub const MAX_VIDEO_LEN: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HikChannelInfo {
    pub id: u32,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HikTestResult {
    pub ok: bool,
    #[serde(default)]
    pub error_code: i64,
    #[serde(default)]
    pub analog_channels: u32,
    #[serde(default)]
    pub ip_channels: u32,
    #[serde(default)]
    pub start_chan: u32,
    #[serde(default)]
    pub start_d_chan: u32,
    #[serde(default)]
    pub serial: String,
    #[serde(default)]
    pub active_analog_channels: Vec<u32>,
    #[serde(default)]
    pub active_ip_channels: Vec<u32>,
    #[serde(default)]
    pub channels: Vec<HikChannelInfo>,
    #[serde(default)]
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum HikCommand {
    Auth {
        token: String,
    },
    TestDvr {
        request_id: u64,
        ip: String,
        port: u16,
        user: String,
        pass: String,
        timeout_ms: u32,
    },
    Subscribe {
        stream_id: u32,
        ip: String,
        port: u16,
        user: String,
        pass: String,
        channel: u32,
        subtype: u32,
        paused: bool,
        max_fps: u32,
        #[serde(default)]
        max_width: u32,
        #[serde(default)]
        secret_key: String,
    },
    UpdateStream {
        stream_id: u32,
        paused: bool,
        max_fps: u32,
    },
    Unsubscribe {
        stream_id: u32,
    },
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "ev", rename_all = "camelCase")]
pub enum HikEvent {
    AuthOk,
    AuthFailed {
        reason: String,
    },
    TestDvrResult {
        request_id: u64,
        result: HikTestResult,
    },
    StreamStatus {
        stream_id: u32,
        state: String,
        message: String,
    },
}

#[derive(Debug, Clone)]
pub struct Yv12Packet {
    pub stream_id: u32,
    pub width: u32,
    pub height: u32,
    pub seq: u64,
    pub data: Vec<u8>,
}

#[derive(Debug)]
pub enum IpcFrame {
    Control(Vec<u8>),
    Yv12(Yv12Packet),
}

pub fn write_control_sync<W: Write, T: Serialize>(writer: &mut W, msg: &T) -> io::Result<()> {
    let payload = serde_json::to_vec(msg)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let len = payload.len() as u32;
    let mut header = [0u8; 5];
    header[0] = FRAME_TAG_CONTROL;
    header[1..5].copy_from_slice(&len.to_le_bytes());
    writer.write_all(&header)?;
    writer.write_all(&payload)?;
    writer.flush()
}

pub fn write_yv12_sync<W: Write>(
    writer: &mut W,
    stream_id: u32,
    width: u32,
    height: u32,
    seq: u64,
    data: &[u8],
) -> io::Result<()> {
    let mut header = [0u8; 25];
    header[0] = FRAME_TAG_YV12;
    header[1..5].copy_from_slice(&stream_id.to_le_bytes());
    header[5..9].copy_from_slice(&width.to_le_bytes());
    header[9..13].copy_from_slice(&height.to_le_bytes());
    header[13..21].copy_from_slice(&seq.to_le_bytes());
    header[21..25].copy_from_slice(&(data.len() as u32).to_le_bytes());
    writer.write_all(&header)?;
    writer.write_all(data)?;
    writer.flush()
}

pub fn read_frame_sync<R: Read>(reader: &mut R) -> io::Result<IpcFrame> {
    let mut tag = [0u8; 1];
    reader.read_exact(&mut tag)?;
    match tag[0] {
        FRAME_TAG_CONTROL => {
            let mut len_buf = [0u8; 4];
            reader.read_exact(&mut len_buf)?;
            let len = u32::from_le_bytes(len_buf) as usize;
            if len > MAX_CONTROL_LEN {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "control frame too large",
                ));
            }
            let mut buf = vec![0u8; len];
            reader.read_exact(&mut buf)?;
            Ok(IpcFrame::Control(buf))
        }
        FRAME_TAG_YV12 => {
            let mut meta = [0u8; 24];
            reader.read_exact(&mut meta)?;
            let stream_id = u32::from_le_bytes(meta[0..4].try_into().unwrap());
            let width = u32::from_le_bytes(meta[4..8].try_into().unwrap());
            let height = u32::from_le_bytes(meta[8..12].try_into().unwrap());
            let seq = u64::from_le_bytes(meta[12..20].try_into().unwrap());
            let len = u32::from_le_bytes(meta[20..24].try_into().unwrap()) as usize;
            if len > MAX_VIDEO_LEN {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "video frame too large",
                ));
            }
            let mut data = vec![0u8; len];
            reader.read_exact(&mut data)?;
            Ok(IpcFrame::Yv12(Yv12Packet {
                stream_id,
                width,
                height,
                seq,
                data,
            }))
        }
        other => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unknown IPC frame tag: {other}"),
        )),
    }
}
