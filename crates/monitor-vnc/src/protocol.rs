use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::decoders::{
    ENC_COPY_RECT, ENC_DESKTOP_SIZE, ENC_HEXTILE, ENC_LAST_RECT, ENC_RAW, ENC_RRE, ENC_TIGHT,
    ENC_ZLIB, ENC_ZRLE,
};
use crate::des_vnc::vnc_encrypt_challenge;

pub const SEC_NONE: u8 = 1;
pub const SEC_VNC_AUTH: u8 = 2;

#[derive(Debug, Error)]
pub enum ProtocolError {
    #[error("Erro de I/O RFB: {0}")]
    Io(#[from] std::io::Error),
    #[error("Servidor não parece ser VNC (banner: {0})")]
    InvalidBanner(String),
    #[error("Falha de autenticação VNC: {0}")]
    AuthFailed(String),
    #[error("Senha VNC necessária ou incorreta")]
    CredentialsRequired,
    #[error("Nenhum tipo de autenticação suportado")]
    NoSupportedSecurity,
}

#[derive(Debug, Clone)]
pub struct ServerInit {
    pub width: u16,
    pub height: u16,
    pub name: String,
}

pub async fn handshake<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    password: &str,
    jpeg_quality: u8,
    compression: u8,
) -> Result<ServerInit, ProtocolError> {
    let mut banner = [0u8; 12];
    stream.read_exact(&mut banner).await?;
    let banner_str = String::from_utf8_lossy(&banner).to_string();
    if !banner_str.starts_with("RFB ") {
        return Err(ProtocolError::InvalidBanner(banner_str.trim().to_string()));
    }

    let server_minor: u32 = banner_str
        .get(8..11)
        .and_then(|s| s.parse().ok())
        .unwrap_or(8);

    // Negotiate 3.3, 3.7, or 3.8
    let use_minor = if server_minor >= 8 {
        8
    } else if server_minor == 7 {
        7
    } else {
        3
    };
    let client_ver = format!("RFB 003.00{use_minor}\n");
    stream.write_all(client_ver.as_bytes()).await?;
    stream.flush().await?;

    let chosen_sec = if use_minor == 3 {
        let sec = stream.read_u32().await?;
        match sec {
            0 => {
                let reason = read_rfb_string(stream).await.unwrap_or_default();
                return Err(ProtocolError::AuthFailed(reason));
            }
            1 => SEC_NONE,
            2 => SEC_VNC_AUTH,
            _ => return Err(ProtocolError::NoSupportedSecurity),
        }
    } else {
        let count = stream.read_u8().await? as usize;
        if count == 0 {
            let reason = read_rfb_string(stream).await.unwrap_or_default();
            return Err(ProtocolError::AuthFailed(reason));
        }
        let mut types = vec![0u8; count];
        stream.read_exact(&mut types).await?;
        let chosen = if types.contains(&SEC_NONE) {
            SEC_NONE
        } else if types.contains(&SEC_VNC_AUTH) {
            SEC_VNC_AUTH
        } else {
            return Err(ProtocolError::NoSupportedSecurity);
        };
        stream.write_u8(chosen).await?;
        stream.flush().await?;
        chosen
    };

    match chosen_sec {
        SEC_NONE => {
            if use_minor >= 8 {
                let status = stream.read_u32().await?;
                if status != 0 {
                    let reason = read_rfb_string(stream).await.unwrap_or_default();
                    return Err(ProtocolError::AuthFailed(reason));
                }
            }
        }
        SEC_VNC_AUTH => {
            let mut challenge = [0u8; 16];
            stream.read_exact(&mut challenge).await?;
            if password.is_empty() {
                return Err(ProtocolError::CredentialsRequired);
            }
            let response = vnc_encrypt_challenge(password, challenge);
            stream.write_all(&response).await?;
            stream.flush().await?;
            let status = stream.read_u32().await?;
            if status != 0 {
                if use_minor >= 8 {
                    let reason = read_rfb_string(stream)
                        .await
                        .unwrap_or_else(|_| "Senha VNC incorreta".to_string());
                    return Err(ProtocolError::AuthFailed(reason));
                }
                return Err(ProtocolError::AuthFailed("Senha VNC incorreta".to_string()));
            }
        }
        _ => return Err(ProtocolError::NoSupportedSecurity),
    }

    // ClientInit: shared = 1
    stream.write_u8(1).await?;
    stream.flush().await?;

    // ServerInit
    let width = stream.read_u16().await?;
    let height = stream.read_u16().await?;
    let mut pf = [0u8; 16];
    stream.read_exact(&mut pf).await?;
    let name = read_rfb_string(stream).await?;

    // SetPixelFormat: 32bpp, depth 24, little-endian, true-color, RGB888 (R@0, G@8, B@16)
    let mut set_pf = [0u8; 20];
    set_pf[0] = 0; // msg-type SetPixelFormat
    set_pf[4] = 32; // bits-per-pixel
    set_pf[5] = 24; // depth
    set_pf[6] = 0; // big-endian-flag (little endian)
    set_pf[7] = 1; // true-colour-flag
    set_pf[8..10].copy_from_slice(&255u16.to_be_bytes()); // red-max
    set_pf[10..12].copy_from_slice(&255u16.to_be_bytes()); // green-max
    set_pf[12..14].copy_from_slice(&255u16.to_be_bytes()); // blue-max
    set_pf[14] = 0; // red-shift
    set_pf[15] = 8; // green-shift
    set_pf[16] = 16; // blue-shift
    stream.write_all(&set_pf).await?;

    // SetEncodings: prefer Tight, ZRLE, Hextile, Zlib, CopyRect, RRE, Raw + pseudo encodings
    let q_enc = -32 + (jpeg_quality.min(9) as i32);
    let c_enc = -256 + (compression.min(9) as i32);
    let encodings: [i32; 11] = [
        ENC_TIGHT,
        ENC_ZRLE,
        ENC_HEXTILE,
        ENC_ZLIB,
        ENC_COPY_RECT,
        ENC_RRE,
        ENC_RAW,
        ENC_DESKTOP_SIZE,
        ENC_LAST_RECT,
        q_enc,
        c_enc,
    ];
    let mut set_enc = Vec::with_capacity(4 + encodings.len() * 4);
    set_enc.push(2); // msg-type SetEncodings
    set_enc.push(0); // padding
    set_enc.extend_from_slice(&(encodings.len() as u16).to_be_bytes());
    for enc in encodings {
        set_enc.extend_from_slice(&enc.to_be_bytes());
    }
    stream.write_all(&set_enc).await?;
    stream.flush().await?;

    Ok(ServerInit {
        width,
        height,
        name,
    })
}

async fn read_rfb_string<R: AsyncRead + Unpin>(reader: &mut R) -> Result<String, std::io::Error> {
    let len = reader.read_u32().await? as usize;
    let capped = len.min(65536);
    let mut buf = vec![0u8; capped];
    reader.read_exact(&mut buf).await?;
    Ok(String::from_utf8_lossy(&buf).to_string())
}

pub async fn send_fb_update_request<W: AsyncWrite + Unpin>(
    writer: &mut W,
    incremental: bool,
    x: u16,
    y: u16,
    w: u16,
    h: u16,
) -> Result<(), std::io::Error> {
    let mut msg = [0u8; 10];
    msg[0] = 3; // FramebufferUpdateRequest
    msg[1] = if incremental { 1 } else { 0 };
    msg[2..4].copy_from_slice(&x.to_be_bytes());
    msg[4..6].copy_from_slice(&y.to_be_bytes());
    msg[6..8].copy_from_slice(&w.to_be_bytes());
    msg[8..10].copy_from_slice(&h.to_be_bytes());
    writer.write_all(&msg).await?;
    writer.flush().await
}

pub async fn send_key_event<W: AsyncWrite + Unpin>(
    writer: &mut W,
    down: bool,
    keysym: u32,
) -> Result<(), std::io::Error> {
    let mut msg = [0u8; 8];
    msg[0] = 4; // KeyEvent
    msg[1] = if down { 1 } else { 0 };
    msg[4..8].copy_from_slice(&keysym.to_be_bytes());
    writer.write_all(&msg).await?;
    writer.flush().await
}

pub async fn send_pointer_event<W: AsyncWrite + Unpin>(
    writer: &mut W,
    button_mask: u8,
    x: u16,
    y: u16,
) -> Result<(), std::io::Error> {
    let mut msg = [0u8; 6];
    msg[0] = 5; // PointerEvent
    msg[1] = button_mask;
    msg[2..4].copy_from_slice(&x.to_be_bytes());
    msg[4..6].copy_from_slice(&y.to_be_bytes());
    writer.write_all(&msg).await?;
    writer.flush().await
}
