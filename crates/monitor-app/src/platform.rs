use std::path::{Path, PathBuf};

use image::imageops::FilterType;
use image::{Rgba, RgbaImage};
use monitor_core::{AppConfig, VideoFrame};

pub const ICON_PNG_BYTES: &[u8] = include_bytes!("../../../assets/icon.png");

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct MonitorInfo {
    pub id: i64,
    pub index: usize,
    pub primary: bool,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub work_x: i32,
    pub work_y: i32,
    pub work_w: u32,
    pub work_h: u32,
    pub label: String,
    pub summary: String,
}

#[derive(Debug, Clone)]
pub struct DisplayAssignment {
    pub display: MonitorInfo,
    pub dedicated: bool,
}

#[cfg(windows)]
pub fn list_displays() -> Vec<MonitorInfo> {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    use windows_sys::Win32::Foundation::{BOOL, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
    };

    const MONITORINFOF_PRIMARY: u32 = 1;

    unsafe extern "system" fn callback(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let list = &mut *(data as *mut Vec<(i64, bool, RECT, RECT, String)>);
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut info.monitorInfo as *mut _ as *mut _) != 0 {
            let end = info
                .szDevice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(info.szDevice.len());
            let name = String::from_utf16_lossy(&info.szDevice[..end]);
            let mut hasher = DefaultHasher::new();
            name.hash(&mut hasher);
            let id = (hasher.finish() & 0x7FFF_FFFF_FFFF_FFFF) as i64;
            let primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0;
            list.push((
                id,
                primary,
                info.monitorInfo.rcMonitor,
                info.monitorInfo.rcWork,
                name,
            ));
        }
        1
    }

    let mut raw: Vec<(i64, bool, RECT, RECT, String)> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(callback),
            &mut raw as *mut _ as LPARAM,
        );
    }

    raw.sort_by_key(|item| (item.2.left, item.2.top));

    raw.into_iter()
        .enumerate()
        .map(|(i, (id, primary, mon, work, name))| {
            let w = (mon.right - mon.left).max(1) as u32;
            let h = (mon.bottom - mon.top).max(1) as u32;
            let ww = (work.right - work.left).max(1) as u32;
            let wh = (work.bottom - work.top).max(1) as u32;
            let idx = i + 1;
            let summary = format!(
                "Monitor {idx}{} — {w}×{h}",
                if primary { " (Principal)" } else { "" }
            );
            MonitorInfo {
                id,
                index: idx,
                primary,
                x: mon.left,
                y: mon.top,
                width: w,
                height: h,
                work_x: work.left,
                work_y: work.top,
                work_w: ww,
                work_h: wh,
                label: if name.is_empty() {
                    format!("Monitor {idx}")
                } else {
                    name
                },
                summary,
            }
        })
        .collect()
}

#[cfg(not(windows))]
pub fn list_displays() -> Vec<MonitorInfo> {
    Vec::new()
}

/// 3-pass monitor assignment matching `src/main/windowManager.js`.
pub fn assign_displays(
    config: &AppConfig,
    displays: &[MonitorInfo],
) -> Vec<Option<DisplayAssignment>> {
    let tv_count = config.general.tv_count.max(1);
    let mut used = vec![false; displays.len()];
    let mut assignments: Vec<Option<DisplayAssignment>> = vec![None; tv_count];

    // Pass 1: honor saved displayId
    for (i, slot) in assignments.iter_mut().enumerate() {
        if let Some(saved_id) = config.tvs.get(i).and_then(|t| t.display_id) {
            if let Some(pos) = displays
                .iter()
                .position(|d| d.id == saved_id && !used[displays.iter().position(|x| x.id == d.id).unwrap_or(0)])
            {
                if !used[pos] {
                    used[pos] = true;
                    *slot = Some(DisplayAssignment {
                        display: displays[pos].clone(),
                        dedicated: true,
                    });
                }
            }
        }
    }

    // Pass 2: assign remaining unused displays left-to-right
    for slot in &mut assignments {
        if slot.is_some() {
            continue;
        }
        if let Some(pos) = used.iter().position(|&u| !u) {
            used[pos] = true;
            *slot = Some(DisplayAssignment {
                display: displays[pos].clone(),
                dedicated: true,
            });
        }
    }

    // Pass 3: simulated windows on primary display when simulateMissingTvs is enabled
    if config.general.simulate_missing_tvs && !displays.is_empty() {
        for slot in &mut assignments {
            if slot.is_none() {
                *slot = Some(DisplayAssignment {
                    display: displays[0].clone(),
                    dedicated: false,
                });
            }
        }
    }

    assignments
}

pub fn load_app_icon_rgba() -> Option<(Vec<u8>, u32, u32)> {
    let img = image::load_from_memory(ICON_PNG_BYTES).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Some((img.into_raw(), w, h))
}

#[cfg(windows)]
pub struct SingleInstanceGuard {
    handle: *mut std::ffi::c_void,
}

#[cfg(windows)]
impl SingleInstanceGuard {
    pub fn acquire() -> Option<Self> {
        use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
        use windows_sys::Win32::System::Threading::CreateMutexW;

        let name: Vec<u16> = "Local\\MonitorPDV_Rust_SingleInstance"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if handle.is_null() {
            return None;
        }
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(handle);
            }
            return None;
        }
        Some(Self { handle })
    }
}

#[cfg(windows)]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.handle);
            }
        }
    }
}

#[cfg(windows)]
pub fn prevent_display_sleep(enable: bool) {
    use windows_sys::Win32::System::Power::{
        SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
    };
    unsafe {
        if enable {
            SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);
        } else {
            SetThreadExecutionState(ES_CONTINUOUS);
        }
    }
}

#[cfg(windows)]
pub fn apply_autostart(enabled: bool) {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_SET_VALUE, REG_SZ,
    };

    let subkey: Vec<u16> = r"Software\Microsoft\Windows\CurrentVersion\Run"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let value_name: Vec<u16> = "MonitorPDV"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    let mut hkey: HKEY = std::ptr::null_mut();
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if opened != ERROR_SUCCESS {
        return;
    }

    if enabled {
        if let Ok(exe) = std::env::current_exe() {
            let cmd = format!("\"{}\"", exe.display());
            let data: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
            unsafe {
                RegSetValueExW(
                    hkey,
                    value_name.as_ptr(),
                    0,
                    REG_SZ,
                    data.as_ptr() as *const u8,
                    (data.len() * 2) as u32,
                );
            }
        }
    } else {
        unsafe {
            RegDeleteValueW(hkey, value_name.as_ptr());
        }
    }

    unsafe {
        RegCloseKey(hkey);
    }
}

fn sanitize_filename(name: &str) -> String {
    let mut out = String::new();
    let mut last_us = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
            last_us = false;
        } else if !last_us {
            out.push('_');
            last_us = true;
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "pdv".to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

fn frame_to_rgba_image(frame: &VideoFrame) -> Option<RgbaImage> {
    let w = frame.width;
    let h = frame.height;
    if w == 0 || h == 0 {
        return None;
    }
    match frame.format {
        monitor_core::PixelFormat::Rgba => {
            let needed = (w * h * 4) as usize;
            if frame.data.len() < needed {
                return None;
            }
            RgbaImage::from_raw(w, h, frame.data[..needed].to_vec())
        }
        monitor_core::PixelFormat::Yv12 => {
            let cw = (w / 2).max(1) as usize;
            let ch = (h / 2).max(1) as usize;
            let y_size = (w as usize) * (h as usize);
            let uv_size = cw * ch;
            if frame.data.len() < y_size + uv_size * 2 {
                return None;
            }
            let y_plane = &frame.data[..y_size];
            let v_plane = &frame.data[y_size..y_size + uv_size];
            let u_plane = &frame.data[y_size + uv_size..y_size + uv_size * 2];
            let mut img = RgbaImage::new(w, h);
            for row in 0..h as usize {
                for col in 0..w as usize {
                    let y = (y_plane[row * w as usize + col] as f32 - 16.0).max(0.0) * 1.1643836;
                    let u = u_plane[(row / 2) * cw + (col / 2)] as f32 - 128.0;
                    let v = v_plane[(row / 2) * cw + (col / 2)] as f32 - 128.0;
                    let r = (y + 1.5960268 * v).clamp(0.0, 255.0) as u8;
                    let g = (y - 0.3917623 * u - 0.8129676 * v).clamp(0.0, 255.0) as u8;
                    let b = (y + 2.0172321 * u).clamp(0.0, 255.0) as u8;
                    img.put_pixel(col as u32, row as u32, Rgba([r, g, b, 255]));
                }
            }
            Some(img)
        }
        monitor_core::PixelFormat::Nv12 => {
            let stride = frame.stride.max(w) as usize;
            let ch = (h / 2).max(1) as usize;
            let y_size = stride * (h as usize);
            let uv_size = stride * ch;
            if frame.data.len() < y_size + uv_size {
                return None;
            }
            let y_plane = &frame.data[..y_size];
            let uv_plane = &frame.data[y_size..y_size + uv_size];
            let mut img = RgbaImage::new(w, h);
            for row in 0..h as usize {
                for col in 0..w as usize {
                    let y = (y_plane[row * stride + col] as f32 - 16.0).max(0.0) * 1.1643836;
                    let uv_idx = (row / 2) * stride + (col / 2) * 2;
                    let u = uv_plane[uv_idx] as f32 - 128.0;
                    let v = uv_plane[uv_idx + 1] as f32 - 128.0;
                    let r = (y + 1.5960268 * v).clamp(0.0, 255.0) as u8;
                    let g = (y - 0.3917623 * u - 0.8129676 * v).clamp(0.0, 255.0) as u8;
                    let b = (y + 2.0172321 * u).clamp(0.0, 255.0) as u8;
                    img.put_pixel(col as u32, row as u32, Rgba([r, g, b, 255]));
                }
            }
            Some(img)
        }
    }
}

pub fn save_snapshot_png_to_dir(
    out_dir: &Path,
    pdv_name: &str,
    vnc_frame: Option<&VideoFrame>,
    cam_frame: Option<&VideoFrame>,
) -> Result<PathBuf, String> {
    let mut canvas = RgbaImage::from_pixel(1280, 520, Rgba([8, 11, 17, 255]));

    if let Some(vf) = vnc_frame.and_then(frame_to_rgba_image) {
        let resized = image::imageops::resize(&vf, 628, 504, FilterType::Triangle);
        image::imageops::overlay(&mut canvas, &resized, 8, 8);
    }
    if let Some(cf) = cam_frame.and_then(frame_to_rgba_image) {
        let resized = image::imageops::resize(&cf, 628, 504, FilterType::Triangle);
        image::imageops::overlay(&mut canvas, &resized, 644, 8);
    }

    std::fs::create_dir_all(out_dir).map_err(|e| format!("Falha ao criar pasta: {e}"))?;

    let stamp = chrono::Local::now().format("%Y-%m-%dT%H-%M-%S").to_string();
    let file_path = out_dir.join(format!("{}-{stamp}.png", sanitize_filename(pdv_name)));
    canvas
        .save(&file_path)
        .map_err(|e| format!("Falha ao salvar PNG: {e}"))?;
    Ok(file_path)
}

pub fn save_snapshot_png(
    pdv_name: &str,
    vnc_frame: Option<&VideoFrame>,
    cam_frame: Option<&VideoFrame>,
) -> Result<PathBuf, String> {
    let pictures_dir = directories::UserDirs::new()
        .and_then(|u| u.picture_dir().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    let out_dir = pictures_dir.join("MonitorPDV");
    save_snapshot_png_to_dir(&out_dir, pdv_name, vnc_frame, cam_frame)
}

/// Maps a winit `Key` to an X11 keysym for RFB `KeyEvent`.
pub fn keysym_from_winit(key: &winit::keyboard::Key) -> Option<u32> {
    use winit::keyboard::{Key, NamedKey};
    match key {
        Key::Character(s) => {
            let ch = s.chars().next()?;
            let code = ch as u32;
            if (0x20..=0x7E).contains(&code) || (0xA0..=0xFF).contains(&code) {
                Some(code)
            } else {
                Some(0x0100_0000 | code)
            }
        }
        Key::Named(n) => Some(match n {
            NamedKey::Enter => 0xFF0D,
            NamedKey::Tab => 0xFF09,
            NamedKey::Backspace => 0xFF08,
            NamedKey::Escape => 0xFF1B,
            NamedKey::Delete => 0xFFFF,
            NamedKey::Insert => 0xFF63,
            NamedKey::Home => 0xFF50,
            NamedKey::End => 0xFF57,
            NamedKey::PageUp => 0xFF55,
            NamedKey::PageDown => 0xFF56,
            NamedKey::ArrowLeft => 0xFF51,
            NamedKey::ArrowUp => 0xFF52,
            NamedKey::ArrowRight => 0xFF53,
            NamedKey::ArrowDown => 0xFF54,
            NamedKey::Space => 0x0020,
            NamedKey::Shift => 0xFFE1,
            NamedKey::Control => 0xFFE3,
            NamedKey::Alt => 0xFFE9,
            NamedKey::Super => 0xFFEB,
            NamedKey::F1 => 0xFFBE,
            NamedKey::F2 => 0xFFBF,
            NamedKey::F3 => 0xFFC0,
            NamedKey::F4 => 0xFFC1,
            NamedKey::F5 => 0xFFC2,
            NamedKey::F6 => 0xFFC3,
            NamedKey::F7 => 0xFFC4,
            NamedKey::F8 => 0xFFC5,
            NamedKey::F9 => 0xFFC6,
            NamedKey::F10 => 0xFFC7,
            NamedKey::F11 => 0xFFC8,
            NamedKey::F12 => 0xFFC9,
            _ => return None,
        }),
        _ => None,
    }
}
