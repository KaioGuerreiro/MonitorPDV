use bytes::Bytes;
use monitor_core::VideoFrame;
use parking_lot::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirtyRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

struct FramebufferInner {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    dirty: Option<DirtyRect>,
    generation: u64,
}

pub struct Framebuffer {
    inner: Mutex<FramebufferInner>,
}

impl Framebuffer {
    pub fn new(width: u32, height: u32) -> Self {
        let len = (width as usize) * (height as usize) * 4;
        Self {
            inner: Mutex::new(FramebufferInner {
                width,
                height,
                rgba: vec![0u8; len],
                dirty: None,
                generation: 0,
            }),
        }
    }

    pub fn size(&self) -> (u32, u32) {
        let g = self.inner.lock();
        (g.width, g.height)
    }

    pub fn resize(&self, width: u32, height: u32) {
        let mut g = self.inner.lock();
        if g.width == width && g.height == height {
            return;
        }
        g.width = width;
        g.height = height;
        g.rgba = vec![0u8; (width as usize) * (height as usize) * 4];
        g.dirty = Some(DirtyRect {
            x: 0,
            y: 0,
            w: width,
            h: height,
        });
        g.generation += 1;
    }

    fn mark_dirty(g: &mut FramebufferInner, x: u32, y: u32, w: u32, h: u32) {
        if w == 0 || h == 0 || g.width == 0 || g.height == 0 {
            return;
        }
        let x1 = x.min(g.width);
        let y1 = y.min(g.height);
        let x2 = x.saturating_add(w).min(g.width);
        let y2 = y.saturating_add(h).min(g.height);
        if x2 <= x1 || y2 <= y1 {
            return;
        }
        g.dirty = Some(match g.dirty {
            None => DirtyRect {
                x: x1,
                y: y1,
                w: x2 - x1,
                h: y2 - y1,
            },
            Some(d) => {
                let nx1 = d.x.min(x1);
                let ny1 = d.y.min(y1);
                let nx2 = (d.x + d.w).max(x2);
                let ny2 = (d.y + d.h).max(y2);
                DirtyRect {
                    x: nx1,
                    y: ny1,
                    w: nx2 - nx1,
                    h: ny2 - ny1,
                }
            }
        });
        g.generation += 1;
    }

    pub fn fill_rect(&self, x: u32, y: u32, w: u32, h: u32, r: u8, g_ch: u8, b: u8) {
        let mut guard = self.inner.lock();
        let fw = guard.width;
        let fh = guard.height;
        let x2 = x.saturating_add(w).min(fw);
        let y2 = y.saturating_add(h).min(fh);
        let px = [r, g_ch, b, 255u8];
        for row in y..y2 {
            let start = ((row * fw + x) * 4) as usize;
            let end = ((row * fw + x2) * 4) as usize;
            if end <= guard.rgba.len() {
                for chunk in guard.rgba[start..end].chunks_exact_mut(4) {
                    chunk.copy_from_slice(&px);
                }
            }
        }
        Self::mark_dirty(&mut guard, x, y, x2.saturating_sub(x), y2.saturating_sub(y));
    }

    pub fn write_rgba_rect(&self, x: u32, y: u32, w: u32, h: u32, src: &[u8]) {
        let mut guard = self.inner.lock();
        let fw = guard.width;
        let fh = guard.height;
        if x >= fw || y >= fh || w == 0 || h == 0 {
            return;
        }
        let copy_w = w.min(fw - x) as usize;
        let copy_h = h.min(fh - y) as usize;
        let src_stride = (w as usize) * 4;
        for row in 0..copy_h {
            let src_off = row * src_stride;
            let src_end = src_off + copy_w * 4;
            let dst_off = (((y as usize + row) * fw as usize) + x as usize) * 4;
            let dst_end = dst_off + copy_w * 4;
            if src_end <= src.len() && dst_end <= guard.rgba.len() {
                guard.rgba[dst_off..dst_end].copy_from_slice(&src[src_off..src_end]);
                // Ensure opaque alpha for GPU sampling
                for px in guard.rgba[dst_off..dst_end].chunks_exact_mut(4) {
                    px[3] = 255;
                }
            }
        }
        Self::mark_dirty(&mut guard, x, y, copy_w as u32, copy_h as u32);
    }

    pub fn write_rgb_rect(&self, x: u32, y: u32, w: u32, h: u32, src_rgb: &[u8]) {
        let mut guard = self.inner.lock();
        let fw = guard.width;
        let fh = guard.height;
        if x >= fw || y >= fh || w == 0 || h == 0 {
            return;
        }
        let copy_w = w.min(fw - x) as usize;
        let copy_h = h.min(fh - y) as usize;
        let src_stride = (w as usize) * 3;
        for row in 0..copy_h {
            let src_row_off = row * src_stride;
            let dst_row_off = (((y as usize + row) * fw as usize) + x as usize) * 4;
            for col in 0..copy_w {
                let s = src_row_off + col * 3;
                let d = dst_row_off + col * 4;
                if s + 3 <= src_rgb.len() && d + 4 <= guard.rgba.len() {
                    guard.rgba[d] = src_rgb[s];
                    guard.rgba[d + 1] = src_rgb[s + 1];
                    guard.rgba[d + 2] = src_rgb[s + 2];
                    guard.rgba[d + 3] = 255;
                }
            }
        }
        Self::mark_dirty(&mut guard, x, y, copy_w as u32, copy_h as u32);
    }

    pub fn copy_rect(&self, src_x: u32, src_y: u32, dst_x: u32, dst_y: u32, w: u32, h: u32) {
        let mut guard = self.inner.lock();
        let fw = guard.width as usize;
        let fh = guard.height as usize;
        let copy_w = w as usize;
        let copy_h = h as usize;
        if src_x as usize + copy_w > fw
            || src_y as usize + copy_h > fh
            || dst_x as usize + copy_w > fw
            || dst_y as usize + copy_h > fh
        {
            return;
        }
        let row_bytes = copy_w * 4;
        let mut tmp = vec![0u8; row_bytes * copy_h];
        for row in 0..copy_h {
            let s = ((src_y as usize + row) * fw + src_x as usize) * 4;
            tmp[row * row_bytes..(row + 1) * row_bytes].copy_from_slice(&guard.rgba[s..s + row_bytes]);
        }
        for row in 0..copy_h {
            let d = ((dst_y as usize + row) * fw + dst_x as usize) * 4;
            guard.rgba[d..d + row_bytes].copy_from_slice(&tmp[row * row_bytes..(row + 1) * row_bytes]);
        }
        Self::mark_dirty(&mut guard, dst_x, dst_y, w, h);
    }

    pub fn snapshot_if_newer(&self, last_gen: u64) -> Option<VideoFrame> {
        self.snapshot_if_newer_scaled(last_gen, 0)
    }

    pub fn snapshot_if_newer_scaled(&self, last_gen: u64, max_width: u32) -> Option<VideoFrame> {
        let mut guard = self.inner.lock();
        if guard.width == 0 || guard.height == 0 || guard.generation == last_gen {
            return None;
        }
        guard.dirty = None;
        if max_width == 0 || guard.width <= max_width {
            let data = Bytes::copy_from_slice(&guard.rgba);
            return Some(VideoFrame::rgba(
                guard.width,
                guard.height,
                data,
                guard.generation,
            ));
        }

        let src_w = guard.width as usize;
        let src_h = guard.height as usize;
        let dst_w = (max_width as usize).max(2);
        let dst_h = ((src_h as u64 * dst_w as u64) / src_w as u64).max(2) as usize;
        let mut out = vec![0u8; dst_w * dst_h * 4];
        for dy in 0..dst_h {
            let sy = dy * src_h / dst_h;
            let srow = sy * src_w * 4;
            let drow = dy * dst_w * 4;
            for dx in 0..dst_w {
                let sx = dx * src_w / dst_w;
                let si = srow + sx * 4;
                let di = drow + dx * 4;
                out[di..di + 4].copy_from_slice(&guard.rgba[si..si + 4]);
            }
        }
        Some(VideoFrame::rgba(
            dst_w as u32,
            dst_h as u32,
            Bytes::from(out),
            guard.generation,
        ))
    }

    pub fn snapshot_always(&self) -> Option<VideoFrame> {
        let guard = self.inner.lock();
        if guard.width == 0 || guard.height == 0 {
            return None;
        }
        Some(VideoFrame::rgba(
            guard.width,
            guard.height,
            Bytes::copy_from_slice(&guard.rgba),
            guard.generation,
        ))
    }

    pub fn generation(&self) -> u64 {
        self.inner.lock().generation
    }

    pub fn take_dirty(&self) -> Option<DirtyRect> {
        self.inner.lock().dirty.take()
    }
}

#[cfg(test)]
mod tests {
    use super::Framebuffer;

    #[test]
    fn test_snapshot_if_newer_scaled() {
        let fb = Framebuffer::new(16, 8);
        fb.fill_rect(0, 0, 16, 8, 10, 20, 30);
        let scaled = fb.snapshot_if_newer_scaled(0, 8).expect("should scale");
        assert_eq!(scaled.width, 8);
        assert_eq!(scaled.height, 4);
        assert_eq!(scaled.data.len(), 8 * 4 * 4);
        assert_eq!(&scaled.data[0..4], &[10, 20, 30, 255]);
        assert!(fb.snapshot_if_newer_scaled(scaled.seq, 8).is_none());
    }
}
