use bytes::Bytes;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    /// Planar Y + V + U (4:2:0) as produced by Hikvision PlayCtrl `T_YV12` (nType == 3).
    Yv12,
    /// Semi-planar Y + interleaved UV (4:2:0) as produced by Windows Media Foundation decoders.
    Nv12,
    /// Packed RGBA8 (4 bytes per pixel) as produced by VNC and MJPEG decoders.
    Rgba,
}

#[derive(Debug, Clone)]
pub struct VideoFrame {
    pub format: PixelFormat,
    pub width: u32,
    pub height: u32,
    /// Row stride in bytes for the luma plane (Yv12/Nv12) or pixel buffer (Rgba).
    pub stride: u32,
    pub data: Bytes,
    pub seq: u64,
}

impl VideoFrame {
    pub fn yv12(width: u32, height: u32, data: Bytes, seq: u64) -> Self {
        Self {
            format: PixelFormat::Yv12,
            width,
            height,
            stride: width,
            data,
            seq,
        }
    }

    pub fn nv12(width: u32, height: u32, stride: u32, data: Bytes, seq: u64) -> Self {
        Self {
            format: PixelFormat::Nv12,
            width,
            height,
            stride,
            data,
            seq,
        }
    }

    pub fn rgba(width: u32, height: u32, data: Bytes, seq: u64) -> Self {
        Self {
            format: PixelFormat::Rgba,
            width,
            height,
            stride: width * 4,
            data,
            seq,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamStatus {
    Connecting(String),
    Online(String),
    Offline(String),
}

impl StreamStatus {
    pub fn is_online(&self) -> bool {
        matches!(self, StreamStatus::Online(_))
    }

    pub fn message(&self) -> &str {
        match self {
            StreamStatus::Connecting(m)
            | StreamStatus::Online(m)
            | StreamStatus::Offline(m) => m.as_str(),
        }
    }

    pub fn state_name(&self) -> &'static str {
        match self {
            StreamStatus::Connecting(_) => "connecting",
            StreamStatus::Online(_) => "online",
            StreamStatus::Offline(_) => "offline",
        }
    }
}
