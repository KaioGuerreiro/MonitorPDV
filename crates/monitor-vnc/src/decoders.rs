use flate2::{Decompress, FlushDecompress};
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt};
use zune_jpeg::JpegDecoder;

use crate::framebuffer::Framebuffer;

pub const ENC_RAW: i32 = 0;
pub const ENC_COPY_RECT: i32 = 1;
pub const ENC_RRE: i32 = 2;
pub const ENC_HEXTILE: i32 = 5;
pub const ENC_ZLIB: i32 = 6;
pub const ENC_TIGHT: i32 = 7;
pub const ENC_ZRLE: i32 = 16;
pub const ENC_DESKTOP_SIZE: i32 = -223;
pub const ENC_LAST_RECT: i32 = -224;

#[derive(Debug, Error)]
pub enum DecodeError {
    #[error("Erro de I/O RFB: {0}")]
    Io(#[from] std::io::Error),
    #[error("Erro zlib: {0}")]
    Zlib(String),
    #[error("Erro JPEG: {0}")]
    Jpeg(String),
    #[error("Encoding não suportado: {0}")]
    UnsupportedEncoding(i32),
    #[error("Dados RFB inválidos: {0}")]
    InvalidData(String),
}

pub struct RfbDecoders {
    zlib_stream: Decompress,
    zrle_stream: Decompress,
    tight_streams: [Decompress; 4],
    scratch: Vec<u8>,
}

impl Default for RfbDecoders {
    fn default() -> Self {
        Self::new()
    }
}

impl RfbDecoders {
    pub fn new() -> Self {
        Self {
            zlib_stream: Decompress::new(true),
            zrle_stream: Decompress::new(true),
            tight_streams: [
                Decompress::new(true),
                Decompress::new(true),
                Decompress::new(true),
                Decompress::new(true),
            ],
            scratch: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        self.zlib_stream = Decompress::new(true);
        self.zrle_stream = Decompress::new(true);
        self.tight_streams = [
            Decompress::new(true),
            Decompress::new(true),
            Decompress::new(true),
            Decompress::new(true),
        ];
    }

    fn decompress_into(
        stream: &mut Decompress,
        input: &[u8],
        out: &mut Vec<u8>,
        expected_min: usize,
    ) -> Result<(), DecodeError> {
        out.clear();
        if expected_min > 0 {
            out.reserve(expected_min);
        }
        let mut consumed = 0usize;
        let mut chunk = [0u8; 32768];
        loop {
            let before_in = stream.total_in();
            let before_out = stream.total_out();
            let status = stream
                .decompress(&input[consumed..], &mut chunk, FlushDecompress::Sync)
                .map_err(|e| DecodeError::Zlib(e.to_string()))?;
            let read = (stream.total_in() - before_in) as usize;
            let written = (stream.total_out() - before_out) as usize;
            consumed += read;
            if written > 0 {
                out.extend_from_slice(&chunk[..written]);
            }
            if matches!(status, flate2::Status::StreamEnd) {
                break;
            }
            if read == 0 && written == 0 {
                break;
            }
        }
        Ok(())
    }

    pub async fn decode_rect<R: AsyncRead + Unpin>(
        &mut self,
        reader: &mut R,
        fb: &Framebuffer,
        x: u16,
        y: u16,
        w: u16,
        h: u16,
        encoding: i32,
    ) -> Result<bool, DecodeError> {
        match encoding {
            ENC_LAST_RECT => Ok(true),
            ENC_DESKTOP_SIZE => {
                fb.resize(w as u32, h as u32);
                Ok(false)
            }
            ENC_RAW => {
                let len = (w as usize) * (h as usize) * 4;
                self.scratch.resize(len, 0);
                reader.read_exact(&mut self.scratch).await?;
                fb.write_rgba_rect(x as u32, y as u32, w as u32, h as u32, &self.scratch);
                Ok(false)
            }
            ENC_COPY_RECT => {
                let mut buf = [0u8; 4];
                reader.read_exact(&mut buf).await?;
                let src_x = u16::from_be_bytes([buf[0], buf[1]]) as u32;
                let src_y = u16::from_be_bytes([buf[2], buf[3]]) as u32;
                fb.copy_rect(src_x, src_y, x as u32, y as u32, w as u32, h as u32);
                Ok(false)
            }
            ENC_RRE => {
                let mut hdr = [0u8; 8];
                reader.read_exact(&mut hdr).await?;
                let num_sub = u32::from_be_bytes(hdr[0..4].try_into().unwrap());
                fb.fill_rect(x as u32, y as u32, w as u32, h as u32, hdr[4], hdr[5], hdr[6]);
                let mut sub = [0u8; 12];
                for _ in 0..num_sub {
                    reader.read_exact(&mut sub).await?;
                    let sx = u16::from_be_bytes([sub[4], sub[5]]) as u32;
                    let sy = u16::from_be_bytes([sub[6], sub[7]]) as u32;
                    let sw = u16::from_be_bytes([sub[8], sub[9]]) as u32;
                    let sh = u16::from_be_bytes([sub[10], sub[11]]) as u32;
                    fb.fill_rect(
                        x as u32 + sx,
                        y as u32 + sy,
                        sw,
                        sh,
                        sub[0],
                        sub[1],
                        sub[2],
                    );
                }
                Ok(false)
            }
            ENC_HEXTILE => {
                self.decode_hextile(reader, fb, x as u32, y as u32, w as u32, h as u32)
                    .await?;
                Ok(false)
            }
            ENC_ZLIB => {
                let zlen = reader.read_u32().await? as usize;
                let mut compressed = vec![0u8; zlen];
                reader.read_exact(&mut compressed).await?;
                let expected = (w as usize) * (h as usize) * 4;
                Self::decompress_into(&mut self.zlib_stream, &compressed, &mut self.scratch, expected)?;
                if self.scratch.len() < expected {
                    return Err(DecodeError::InvalidData(format!(
                        "Zlib rect too short: got {}, expected {expected}",
                        self.scratch.len()
                    )));
                }
                fb.write_rgba_rect(x as u32, y as u32, w as u32, h as u32, &self.scratch[..expected]);
                Ok(false)
            }
            ENC_ZRLE => {
                let zlen = reader.read_u32().await? as usize;
                let mut compressed = vec![0u8; zlen];
                reader.read_exact(&mut compressed).await?;
                Self::decompress_into(&mut self.zrle_stream, &compressed, &mut self.scratch, 0)?;
                decode_zrle_tiles(&self.scratch, fb, x as u32, y as u32, w as u32, h as u32)?;
                Ok(false)
            }
            ENC_TIGHT => {
                self.decode_tight(reader, fb, x as u32, y as u32, w as u32, h as u32)
                    .await?;
                Ok(false)
            }
            other => Err(DecodeError::UnsupportedEncoding(other)),
        }
    }

    async fn decode_hextile<R: AsyncRead + Unpin>(
        &mut self,
        reader: &mut R,
        fb: &Framebuffer,
        rx: u32,
        ry: u32,
        rw: u32,
        rh: u32,
    ) -> Result<(), DecodeError> {
        let mut bg = [0u8, 0u8, 0u8];
        let mut fg = [0u8, 0u8, 0u8];
        let mut ty = 0u32;
        while ty < rh {
            let th = (rh - ty).min(16);
            let mut tx = 0u32;
            while tx < rw {
                let tw = (rw - tx).min(16);
                let flags = reader.read_u8().await?;
                if flags & 0x01 != 0 {
                    // Raw
                    let len = (tw * th * 4) as usize;
                    self.scratch.resize(len, 0);
                    reader.read_exact(&mut self.scratch).await?;
                    fb.write_rgba_rect(rx + tx, ry + ty, tw, th, &self.scratch);
                    tx += 16;
                    continue;
                }
                if flags & 0x02 != 0 {
                    let mut p = [0u8; 4];
                    reader.read_exact(&mut p).await?;
                    bg = [p[0], p[1], p[2]];
                }
                fb.fill_rect(rx + tx, ry + ty, tw, th, bg[0], bg[1], bg[2]);
                if flags & 0x04 != 0 {
                    let mut p = [0u8; 4];
                    reader.read_exact(&mut p).await?;
                    fg = [p[0], p[1], p[2]];
                }
                if flags & 0x08 != 0 {
                    let count = reader.read_u8().await? as usize;
                    let colored = flags & 0x10 != 0;
                    for _ in 0..count {
                        let color = if colored {
                            let mut p = [0u8; 4];
                            reader.read_exact(&mut p).await?;
                            [p[0], p[1], p[2]]
                        } else {
                            fg
                        };
                        let xy = reader.read_u8().await?;
                        let wh = reader.read_u8().await?;
                        let sx = (xy >> 4) as u32;
                        let sy = (xy & 0x0F) as u32;
                        let sw = (wh >> 4) as u32 + 1;
                        let sh = (wh & 0x0F) as u32 + 1;
                        fb.fill_rect(
                            rx + tx + sx,
                            ry + ty + sy,
                            sw,
                            sh,
                            color[0],
                            color[1],
                            color[2],
                        );
                    }
                }
                tx += 16;
            }
            ty += 16;
        }
        Ok(())
    }

    async fn read_compact_len<R: AsyncRead + Unpin>(reader: &mut R) -> Result<usize, DecodeError> {
        let mut len: usize = 0;
        let b0 = reader.read_u8().await?;
        len |= (b0 & 0x7F) as usize;
        if b0 & 0x80 != 0 {
            let b1 = reader.read_u8().await?;
            len |= ((b1 & 0x7F) as usize) << 7;
            if b1 & 0x80 != 0 {
                let b2 = reader.read_u8().await?;
                len |= (b2 as usize) << 14;
            }
        }
        Ok(len)
    }

    async fn decode_tight<R: AsyncRead + Unpin>(
        &mut self,
        reader: &mut R,
        fb: &Framebuffer,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
    ) -> Result<(), DecodeError> {
        let ctrl = reader.read_u8().await?;
        for i in 0..4 {
            if ctrl & (1 << i) != 0 {
                self.tight_streams[i] = Decompress::new(true);
            }
        }
        let mode = ctrl >> 4;
        if mode == 0x08 {
            // FillCompression (3-byte TPIXEL)
            let mut px = [0u8; 3];
            reader.read_exact(&mut px).await?;
            fb.fill_rect(x, y, w, h, px[0], px[1], px[2]);
            return Ok(());
        }
        if mode == 0x09 {
            // JpegCompression
            let len = Self::read_compact_len(reader).await?;
            let mut jpeg_data = vec![0u8; len];
            reader.read_exact(&mut jpeg_data).await?;
            let mut decoder = JpegDecoder::new(jpeg_data.as_slice());
            let pixels = decoder
                .decode()
                .map_err(|e| DecodeError::Jpeg(format!("{e:?}")))?;
            let info = decoder
                .info()
                .ok_or_else(|| DecodeError::Jpeg("missing jpeg info".to_string()))?;
            let jw = info.width as u32;
            let jh = info.height as u32;
            if pixels.len() == (jw * jh * 3) as usize {
                fb.write_rgb_rect(x, y, jw.min(w), jh.min(h), &pixels);
            } else if pixels.len() == (jw * jh) as usize {
                // Grayscale JPEG
                let mut rgb = Vec::with_capacity(pixels.len() * 3);
                for g in pixels {
                    rgb.extend_from_slice(&[g, g, g]);
                }
                fb.write_rgb_rect(x, y, jw.min(w), jh.min(h), &rgb);
            }
            return Ok(());
        }
        if mode & 0x08 != 0 {
            return Err(DecodeError::InvalidData(format!(
                "Unknown tight compression control: 0x{ctrl:02x}"
            )));
        }

        // BasicCompression
        let stream_idx = (mode & 0x03) as usize;
        let read_filter = mode & 0x04 != 0;
        let filter_id = if read_filter {
            reader.read_u8().await?
        } else {
            0
        };

        let mut palette: Vec<[u8; 3]> = Vec::new();
        let expected_bytes = match filter_id {
            0 => (w * h * 3) as usize, // Copy filter
            1 => {
                // Palette filter
                let num_colors = reader.read_u8().await? as usize + 1;
                let mut pal_bytes = vec![0u8; num_colors * 3];
                reader.read_exact(&mut pal_bytes).await?;
                palette = pal_bytes
                    .chunks_exact(3)
                    .map(|c| [c[0], c[1], c[2]])
                    .collect();
                if num_colors == 2 {
                    ((w.div_ceil(8)) * h) as usize
                } else {
                    (w * h) as usize
                }
            }
            2 => (w * h * 3) as usize, // Gradient filter
            other => {
                return Err(DecodeError::InvalidData(format!(
                    "Unknown tight filter: {other}"
                )));
            }
        };

        if expected_bytes < 12 {
            self.scratch.resize(expected_bytes, 0);
            reader.read_exact(&mut self.scratch).await?;
        } else {
            let clen = Self::read_compact_len(reader).await?;
            let mut compressed = vec![0u8; clen];
            reader.read_exact(&mut compressed).await?;
            Self::decompress_into(
                &mut self.tight_streams[stream_idx],
                &compressed,
                &mut self.scratch,
                expected_bytes,
            )?;
        }

        if self.scratch.len() < expected_bytes {
            return Err(DecodeError::InvalidData(format!(
                "Tight payload too short: got {}, expected {expected_bytes}",
                self.scratch.len()
            )));
        }

        match filter_id {
            0 => {
                fb.write_rgb_rect(x, y, w, h, &self.scratch[..expected_bytes]);
            }
            1 => {
                let mut rgb = vec![0u8; (w * h * 3) as usize];
                if palette.len() == 2 {
                    let row_bytes = w.div_ceil(8) as usize;
                    for row in 0..h as usize {
                        for col in 0..w as usize {
                            let byte = self.scratch[row * row_bytes + (col / 8)];
                            let bit = (byte >> (7 - (col % 8))) & 1;
                            let c = palette[bit as usize];
                            let d = (row * w as usize + col) * 3;
                            rgb[d..d + 3].copy_from_slice(&c);
                        }
                    }
                } else {
                    for (i, &idx) in self.scratch[..(w * h) as usize].iter().enumerate() {
                        let c = palette.get(idx as usize).copied().unwrap_or([0, 0, 0]);
                        let d = i * 3;
                        rgb[d..d + 3].copy_from_slice(&c);
                    }
                }
                fb.write_rgb_rect(x, y, w, h, &rgb);
            }
            2 => {
                // Gradient predictor filter
                let mut rgb = vec![0u8; (w * h * 3) as usize];
                let stride = (w * 3) as usize;
                for row in 0..h as usize {
                    for col in 0..w as usize {
                        let idx = row * stride + col * 3;
                        for ch in 0..3 {
                            let left = if col > 0 {
                                rgb[idx - 3 + ch] as i32
                            } else {
                                0
                            };
                            let top = if row > 0 {
                                rgb[idx - stride + ch] as i32
                            } else {
                                0
                            };
                            let top_left = if row > 0 && col > 0 {
                                rgb[idx - stride - 3 + ch] as i32
                            } else {
                                0
                            };
                            let pred = (left + top - top_left).clamp(0, 255);
                            rgb[idx + ch] = ((pred + self.scratch[idx + ch] as i32) & 0xFF) as u8;
                        }
                    }
                }
                fb.write_rgb_rect(x, y, w, h, &rgb);
            }
            _ => {}
        }

        Ok(())
    }
}

fn read_cpixel(data: &[u8], pos: &mut usize) -> Result<[u8; 3], DecodeError> {
    if *pos + 3 > data.len() {
        return Err(DecodeError::InvalidData("ZRLE truncated cpixel".to_string()));
    }
    let px = [data[*pos], data[*pos + 1], data[*pos + 2]];
    *pos += 3;
    Ok(px)
}

fn read_u8_slice(data: &[u8], pos: &mut usize) -> Result<u8, DecodeError> {
    if *pos >= data.len() {
        return Err(DecodeError::InvalidData("ZRLE truncated byte".to_string()));
    }
    let b = data[*pos];
    *pos += 1;
    Ok(b)
}

pub fn decode_zrle_tiles(
    data: &[u8],
    fb: &Framebuffer,
    rx: u32,
    ry: u32,
    rw: u32,
    rh: u32,
) -> Result<(), DecodeError> {
    let mut pos = 0usize;
    let mut tile_rgb = Vec::with_capacity(64 * 64 * 3);
    let mut ty = 0u32;
    while ty < rh {
        let th = (rh - ty).min(64);
        let mut tx = 0u32;
        while tx < rw {
            let tw = (rw - tx).min(64);
            let subenc = read_u8_slice(data, &mut pos)?;
            let is_rle = subenc & 0x80 != 0;
            let pal_size = (subenc & 0x7F) as usize;
            let pixels = (tw * th) as usize;

            if !is_rle && pal_size == 0 {
                // Raw CPIXEL tile
                tile_rgb.clear();
                for _ in 0..pixels {
                    let px = read_cpixel(data, &mut pos)?;
                    tile_rgb.extend_from_slice(&px);
                }
                fb.write_rgb_rect(rx + tx, ry + ty, tw, th, &tile_rgb);
            } else if !is_rle && pal_size == 1 {
                // Solid tile
                let px = read_cpixel(data, &mut pos)?;
                fb.fill_rect(rx + tx, ry + ty, tw, th, px[0], px[1], px[2]);
            } else if !is_rle && (2..=16).contains(&pal_size) {
                // Packed palette tile
                let mut palette = Vec::with_capacity(pal_size);
                for _ in 0..pal_size {
                    palette.push(read_cpixel(data, &mut pos)?);
                }
                let bpp = if pal_size <= 2 {
                    1
                } else if pal_size <= 4 {
                    2
                } else {
                    4
                };
                let mask = (1u8 << bpp) - 1;
                tile_rgb.clear();
                for _row in 0..th {
                    let mut byte = 0u8;
                    let mut bits_left = 0u8;
                    for _col in 0..tw {
                        if bits_left == 0 {
                            byte = read_u8_slice(data, &mut pos)?;
                            bits_left = 8;
                        }
                        bits_left -= bpp;
                        let idx = ((byte >> bits_left) & mask) as usize;
                        let c = palette.get(idx).copied().unwrap_or([0, 0, 0]);
                        tile_rgb.extend_from_slice(&c);
                    }
                }
                fb.write_rgb_rect(rx + tx, ry + ty, tw, th, &tile_rgb);
            } else if is_rle && pal_size == 0 {
                // Plain RLE
                tile_rgb.clear();
                let mut written = 0usize;
                while written < pixels {
                    let px = read_cpixel(data, &mut pos)?;
                    let mut run = 1usize;
                    loop {
                        let b = read_u8_slice(data, &mut pos)?;
                        run += b as usize;
                        if b != 255 {
                            break;
                        }
                    }
                    let count = run.min(pixels - written);
                    for _ in 0..count {
                        tile_rgb.extend_from_slice(&px);
                    }
                    written += count;
                }
                fb.write_rgb_rect(rx + tx, ry + ty, tw, th, &tile_rgb);
            } else if is_rle && pal_size >= 2 {
                // Palette RLE
                let mut palette = Vec::with_capacity(pal_size);
                for _ in 0..pal_size {
                    palette.push(read_cpixel(data, &mut pos)?);
                }
                tile_rgb.clear();
                let mut written = 0usize;
                while written < pixels {
                    let idx_byte = read_u8_slice(data, &mut pos)?;
                    let pal_idx = (idx_byte & 0x7F) as usize;
                    let run = if idx_byte & 0x80 != 0 {
                        let mut r = 1usize;
                        loop {
                            let b = read_u8_slice(data, &mut pos)?;
                            r += b as usize;
                            if b != 255 {
                                break;
                            }
                        }
                        r
                    } else {
                        1
                    };
                    let c = palette.get(pal_idx).copied().unwrap_or([0, 0, 0]);
                    let count = run.min(pixels - written);
                    for _ in 0..count {
                        tile_rgb.extend_from_slice(&c);
                    }
                    written += count;
                }
                fb.write_rgb_rect(rx + tx, ry + ty, tw, th, &tile_rgb);
            } else {
                return Err(DecodeError::InvalidData(format!(
                    "Invalid ZRLE subencoding: 0x{subenc:02x}"
                )));
            }
            tx += 64;
        }
        ty += 64;
    }
    Ok(())
}
