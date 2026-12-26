use bytes::Bytes;
use monitor_core::VideoFrame;
use zune_jpeg::JpegDecoder;

pub fn decode_mjpeg_to_rgba(jpeg: &[u8], seq: u64) -> Result<VideoFrame, String> {
    let mut decoder = JpegDecoder::new(jpeg);
    let pixels = decoder
        .decode()
        .map_err(|e| format!("Falha ao decodificar JPEG: {e:?}"))?;
    let info = decoder
        .info()
        .ok_or_else(|| "Cabeçalho JPEG ausente".to_string())?;
    let w = info.width as u32;
    let h = info.height as u32;
    let px_count = (w as usize) * (h as usize);

    let rgba = if pixels.len() == px_count * 4 {
        pixels
    } else if pixels.len() == px_count * 3 {
        let mut out = Vec::with_capacity(px_count * 4);
        for rgb in pixels.chunks_exact(3) {
            out.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
        out
    } else if pixels.len() == px_count {
        let mut out = Vec::with_capacity(px_count * 4);
        for g in pixels {
            out.extend_from_slice(&[g, g, g, 255]);
        }
        out
    } else {
        return Err(format!(
            "Tamanho inesperado de pixels JPEG: {} para {w}x{h}",
            pixels.len()
        ));
    };

    Ok(VideoFrame::rgba(w, h, Bytes::from(rgba), seq))
}
