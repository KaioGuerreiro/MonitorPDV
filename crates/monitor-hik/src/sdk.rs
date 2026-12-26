use std::ffi::{c_void, CString};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use libloading::Library;

pub const NET_DVR_SYSHEAD: u32 = 1;
pub const NET_DVR_STREAMDATA: u32 = 2;
pub const NET_SDK_INIT_CFG_SDK_PATH: i32 = 2;
pub const T_YV12: i32 = 3;

pub type RealDataCallbackV30 = Option<
    unsafe extern "system" fn(
        l_real_handle: i32,
        dw_data_type: u32,
        p_buffer: *mut u8,
        dw_buf_size: u32,
        p_user: *mut c_void,
    ),
>;

pub type DecCallbackFun = Option<
    unsafe extern "system" fn(
        n_port: i32,
        p_buf: *mut u8,
        n_size: i32,
        p_frame_info: *mut FrameInfo,
        n_user: *mut c_void,
        n_reserved2: i32,
    ),
>;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameInfo {
    pub n_width: i32,
    pub n_height: i32,
    pub n_stamp: i32,
    pub n_type: i32,
    pub n_frame_rate: i32,
    pub dw_frame_num: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct NetDvrLocalSdkPath {
    pub s_path: [u8; 256],
    pub by_res: [u8; 128],
}

impl Default for NetDvrLocalSdkPath {
    fn default() -> Self {
        Self {
            s_path: [0u8; 256],
            by_res: [0u8; 128],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct NetDvrDeviceInfoV30 {
    pub s_serial_number: [u8; 48],
    pub by_alarm_in_port_num: u8,
    pub by_alarm_out_port_num: u8,
    pub by_disk_num: u8,
    pub by_dvr_type: u8,
    pub by_chan_num: u8,
    pub by_start_chan: u8,
    pub by_audio_chan_num: u8,
    pub by_ip_chan_num: u8,
    pub by_zero_chan_num: u8,
    pub by_main_proto: u8,
    pub by_sub_proto: u8,
    pub by_support: u8,
    pub by_support1: u8,
    pub by_support2: u8,
    pub w_dev_type: u16,
    pub by_support3: u8,
    pub by_multi_stream_proto: u8,
    pub by_start_d_chan: u8,
    pub by_start_d_talk_chan: u8,
    pub by_high_d_chan_num: u8,
    pub by_support4: u8,
    pub by_language_type: u8,
    pub by_voice_in_chan_num: u8,
    pub by_start_voice_in_chan_no: u8,
    pub by_support5: u8,
    pub by_support6: u8,
    pub by_mirror_chan_num: u8,
    pub w_start_mirror_chan_no: u16,
    pub by_support7: u8,
    pub by_res2: u8,
}

impl Default for NetDvrDeviceInfoV30 {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct NetDvrUserLoginInfo {
    pub s_device_address: [u8; 129],
    pub by_use_transport: u8,
    pub w_port: u16,
    pub s_user_name: [u8; 64],
    pub s_password: [u8; 64],
    pub cb_login_result: *mut c_void,
    pub p_user: *mut c_void,
    pub b_use_asyn_login: i32,
    pub by_proxy_type: u8,
    pub by_use_utc_time: u8,
    pub by_login_mode: u8,
    pub by_https: u8,
    pub i_proxy_id: i32,
    pub by_verify_mode: u8,
    pub by_res3: [u8; 119],
}

impl Default for NetDvrUserLoginInfo {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct NetDvrDeviceInfoV40 {
    pub stru_device_v30: NetDvrDeviceInfoV30,
    pub by_support_lock: u8,
    pub by_retry_login_time: u8,
    pub by_password_level: u8,
    pub by_proxy_type: u8,
    pub dw_surplus_lock_time: u32,
    pub by_char_encode_type: u8,
    pub by_support_dev5: u8,
    pub by_support: u8,
    pub by_login_mode: u8,
    pub by_res2: [u8; 252],
}

impl Default for NetDvrDeviceInfoV40 {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct NetDvrXmlConfigInput {
    pub dw_size: u32,
    pub lp_request_url: *mut c_void,
    pub dw_request_url_len: u32,
    pub lp_in_buffer: *mut c_void,
    pub dw_in_buffer_size: u32,
    pub dw_recv_time_out: u32,
    pub by_res: [u8; 32],
}

impl Default for NetDvrXmlConfigInput {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct NetDvrXmlConfigOutput {
    pub dw_size: u32,
    pub lp_out_buffer: *mut c_void,
    pub dw_out_buffer_size: u32,
    pub dw_returned_xml_size: u32,
    pub lp_status_buffer: *mut c_void,
    pub dw_status_size: u32,
    pub by_res: [u8; 32],
}

impl Default for NetDvrXmlConfigOutput {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct NetDvrPreviewInfo {
    pub l_channel: i32,
    pub dw_stream_type: u32,
    pub dw_link_mode: u32,
    pub h_play_wnd: *mut c_void,
    pub b_blocked: u32,
    pub b_passback_record: u32,
    pub by_preview_mode: u8,
    pub by_stream_id: [u8; 32],
    pub by_proto_type: u8,
    pub by_res1: u8,
    pub by_video_coding_type: u8,
    pub dw_display_buf_num: u32,
    pub by_npq_mode: u8,
    pub by_res: [u8; 215],
}

impl Default for NetDvrPreviewInfo {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

pub fn to_fixed_bytes<const N: usize>(text: &str) -> [u8; N] {
    let mut buf = [0u8; N];
    let src = text.as_bytes();
    let len = src.len().min(N.saturating_sub(1));
    buf[..len].copy_from_slice(&src[..len]);
    buf
}

pub fn extract_ascii(raw: &[u8]) -> String {
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    String::from_utf8_lossy(&raw[..end]).trim().to_string()
}

pub fn find_sdk_directory() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(base) = exe.parent() {
            candidates.push(base.join("hiksdk"));
            candidates.push(base.to_path_buf());
            // When running tests from target/i686-pc-windows-gnu/debug/deps
            let mut ancestor = Some(base);
            for _ in 0..6 {
                if let Some(dir) = ancestor {
                    candidates.push(dir.join("resources").join("bin").join("hiksdk"));
                    ancestor = dir.parent();
                }
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("resources").join("bin").join("hiksdk"));
    }
    candidates.push(PathBuf::from(
        r"C:\Program Files (x86)\iVMS-4200 Site\iVMS-4200 Client\Client",
    ));
    candidates.push(PathBuf::from(
        r"C:\Program Files\iVMS-4200 Station\iVMS-4200\iVMS-4200 Client",
    ));

    candidates
        .into_iter()
        .find(|dir| dir.join("HCNetSDK.dll").exists())
}

#[cfg(windows)]
fn configure_dll_search_path(sdk_dir: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::SetDllDirectoryW;

    let wide: Vec<u16> = sdk_dir
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        SetDllDirectoryW(wide.as_ptr());
    }
    let com_dir = sdk_dir.join("HCNetSDKCom");
    let current = std::env::var("PATH").unwrap_or_default();
    let new_path = format!(
        "{};{};{}",
        sdk_dir.display(),
        com_dir.display(),
        current
    );
    std::env::set_var("PATH", new_path);
}

#[cfg(not(windows))]
fn configure_dll_search_path(_sdk_dir: &Path) {}

pub struct HikSdk {
    _hc_lib: Library,
    _play_lib: Library,
    pub _sdk_dir: PathBuf,

    net_dvr_set_sdk_init_cfg:
        unsafe extern "system" fn(i32, *mut NetDvrLocalSdkPath) -> i32,
    net_dvr_init: unsafe extern "system" fn() -> i32,
    net_dvr_cleanup: unsafe extern "system" fn() -> i32,
    net_dvr_get_last_error: unsafe extern "system" fn() -> u32,
    net_dvr_set_connect_time: unsafe extern "system" fn(u32, u32) -> i32,
    net_dvr_set_reconnect: unsafe extern "system" fn(u32, i32) -> i32,
    net_dvr_set_log_to_file: unsafe extern "system" fn(i32, *const i8, i32) -> i32,
    net_dvr_login_v40:
        unsafe extern "system" fn(*mut NetDvrUserLoginInfo, *mut NetDvrDeviceInfoV40) -> i32,
    net_dvr_logout: unsafe extern "system" fn(i32) -> i32,
    net_dvr_real_play_v40: unsafe extern "system" fn(
        i32,
        *mut NetDvrPreviewInfo,
        RealDataCallbackV30,
        *mut c_void,
    ) -> i32,
    net_dvr_stop_real_play: unsafe extern "system" fn(i32) -> i32,
    net_dvr_make_key_frame: unsafe extern "system" fn(i32, i32) -> i32,
    net_dvr_make_key_frame_sub: unsafe extern "system" fn(i32, i32) -> i32,
    net_dvr_std_xml_config: unsafe extern "system" fn(
        i32,
        *mut NetDvrXmlConfigInput,
        *mut NetDvrXmlConfigOutput,
    ) -> i32,

    play_get_port: unsafe extern "system" fn(*mut i32) -> i32,
    play_free_port: unsafe extern "system" fn(i32) -> i32,
    play_set_stream_open_mode: unsafe extern "system" fn(i32, u32) -> i32,
    play_set_display_buf: unsafe extern "system" fn(i32, u32) -> i32,
    play_open_stream: unsafe extern "system" fn(i32, *const u8, u32, u32) -> i32,
    play_close_stream: unsafe extern "system" fn(i32) -> i32,
    play_play: unsafe extern "system" fn(i32, *mut c_void) -> i32,
    play_stop: unsafe extern "system" fn(i32) -> i32,
    play_input_data: unsafe extern "system" fn(i32, *const u8, u32) -> i32,
    play_set_secret_key: unsafe extern "system" fn(i32, i32, *const u8, i32) -> i32,
    play_set_dec_callback_mend:
        unsafe extern "system" fn(i32, DecCallbackFun, *mut c_void) -> i32,
}

unsafe impl Send for HikSdk {}
unsafe impl Sync for HikSdk {}

impl HikSdk {
    pub fn load_and_init(sdk_dir: &Path) -> Result<Arc<Self>, String> {
        configure_dll_search_path(sdk_dir);

        let hc_path = sdk_dir.join("HCNetSDK.dll");
        let play_path = sdk_dir.join("PlayCtrl.dll");

        let hc_lib = unsafe { Library::new(&hc_path) }
            .map_err(|e| format!("Falha ao carregar {}: {e}", hc_path.display()))?;
        let play_lib = unsafe { Library::new(&play_path) }
            .map_err(|e| format!("Falha ao carregar {}: {e}", play_path.display()))?;

        macro_rules! sym {
            ($lib:expr, $name:literal, $ty:ty) => {
                unsafe {
                    *$lib
                        .get::<$ty>($name)
                        .map_err(|e| format!("Símbolo ausente: {e}"))?
                }
            };
        }

        let sdk = Self {
            net_dvr_set_sdk_init_cfg: sym!(
                hc_lib,
                b"NET_DVR_SetSDKInitCfg\0",
                unsafe extern "system" fn(i32, *mut NetDvrLocalSdkPath) -> i32
            ),
            net_dvr_init: sym!(hc_lib, b"NET_DVR_Init\0", unsafe extern "system" fn() -> i32),
            net_dvr_cleanup: sym!(
                hc_lib,
                b"NET_DVR_Cleanup\0",
                unsafe extern "system" fn() -> i32
            ),
            net_dvr_get_last_error: sym!(
                hc_lib,
                b"NET_DVR_GetLastError\0",
                unsafe extern "system" fn() -> u32
            ),
            net_dvr_set_connect_time: sym!(
                hc_lib,
                b"NET_DVR_SetConnectTime\0",
                unsafe extern "system" fn(u32, u32) -> i32
            ),
            net_dvr_set_reconnect: sym!(
                hc_lib,
                b"NET_DVR_SetReconnect\0",
                unsafe extern "system" fn(u32, i32) -> i32
            ),
            net_dvr_set_log_to_file: sym!(
                hc_lib,
                b"NET_DVR_SetLogToFile\0",
                unsafe extern "system" fn(i32, *const i8, i32) -> i32
            ),
            net_dvr_login_v40: sym!(
                hc_lib,
                b"NET_DVR_Login_V40\0",
                unsafe extern "system" fn(*mut NetDvrUserLoginInfo, *mut NetDvrDeviceInfoV40) -> i32
            ),
            net_dvr_logout: sym!(
                hc_lib,
                b"NET_DVR_Logout\0",
                unsafe extern "system" fn(i32) -> i32
            ),
            net_dvr_real_play_v40: sym!(
                hc_lib,
                b"NET_DVR_RealPlay_V40\0",
                unsafe extern "system" fn(
                    i32,
                    *mut NetDvrPreviewInfo,
                    RealDataCallbackV30,
                    *mut c_void,
                ) -> i32
            ),
            net_dvr_stop_real_play: sym!(
                hc_lib,
                b"NET_DVR_StopRealPlay\0",
                unsafe extern "system" fn(i32) -> i32
            ),
            net_dvr_make_key_frame: sym!(
                hc_lib,
                b"NET_DVR_MakeKeyFrame\0",
                unsafe extern "system" fn(i32, i32) -> i32
            ),
            net_dvr_make_key_frame_sub: sym!(
                hc_lib,
                b"NET_DVR_MakeKeyFrameSub\0",
                unsafe extern "system" fn(i32, i32) -> i32
            ),
            net_dvr_std_xml_config: sym!(
                hc_lib,
                b"NET_DVR_STDXMLConfig\0",
                unsafe extern "system" fn(
                    i32,
                    *mut NetDvrXmlConfigInput,
                    *mut NetDvrXmlConfigOutput,
                ) -> i32
            ),

            play_get_port: sym!(
                play_lib,
                b"PlayM4_GetPort\0",
                unsafe extern "system" fn(*mut i32) -> i32
            ),
            play_free_port: sym!(
                play_lib,
                b"PlayM4_FreePort\0",
                unsafe extern "system" fn(i32) -> i32
            ),
            play_set_stream_open_mode: sym!(
                play_lib,
                b"PlayM4_SetStreamOpenMode\0",
                unsafe extern "system" fn(i32, u32) -> i32
            ),
            play_set_display_buf: sym!(
                play_lib,
                b"PlayM4_SetDisplayBuf\0",
                unsafe extern "system" fn(i32, u32) -> i32
            ),
            play_open_stream: sym!(
                play_lib,
                b"PlayM4_OpenStream\0",
                unsafe extern "system" fn(i32, *const u8, u32, u32) -> i32
            ),
            play_close_stream: sym!(
                play_lib,
                b"PlayM4_CloseStream\0",
                unsafe extern "system" fn(i32) -> i32
            ),
            play_play: sym!(
                play_lib,
                b"PlayM4_Play\0",
                unsafe extern "system" fn(i32, *mut c_void) -> i32
            ),
            play_stop: sym!(
                play_lib,
                b"PlayM4_Stop\0",
                unsafe extern "system" fn(i32) -> i32
            ),
            play_input_data: sym!(
                play_lib,
                b"PlayM4_InputData\0",
                unsafe extern "system" fn(i32, *const u8, u32) -> i32
            ),
            play_set_secret_key: sym!(
                play_lib,
                b"PlayM4_SetSecretKey\0",
                unsafe extern "system" fn(i32, i32, *const u8, i32) -> i32
            ),
            play_set_dec_callback_mend: sym!(
                play_lib,
                b"PlayM4_SetDecCallBackMend\0",
                unsafe extern "system" fn(i32, DecCallbackFun, *mut c_void) -> i32
            ),

            _hc_lib: hc_lib,
            _play_lib: play_lib,
            _sdk_dir: sdk_dir.to_path_buf(),
        };

        let mut path_cfg = NetDvrLocalSdkPath::default();
        path_cfg.s_path = to_fixed_bytes(&sdk_dir.to_string_lossy());
        unsafe {
            (sdk.net_dvr_set_sdk_init_cfg)(NET_SDK_INIT_CFG_SDK_PATH, &mut path_cfg);
        }

        if unsafe { (sdk.net_dvr_init)() } == 0 {
            let err = unsafe { (sdk.net_dvr_get_last_error)() };
            return Err(format!(
                "Falha ao inicializar HCNetSDK ({} — código {err}).",
                translate_error(err)
            ));
        }

        if let Ok(empty) = CString::new("") {
            unsafe {
                (sdk.net_dvr_set_log_to_file)(0, empty.as_ptr(), 0);
            }
        }
        unsafe {
            (sdk.net_dvr_set_connect_time)(5000, 1);
            (sdk.net_dvr_set_reconnect)(5000, 0);
        }

        Ok(Arc::new(sdk))
    }

    pub fn last_error(&self) -> u32 {
        unsafe { (self.net_dvr_get_last_error)() }
    }

    pub fn set_connect_time(&self, timeout_ms: u32) {
        unsafe {
            (self.net_dvr_set_connect_time)(timeout_ms.clamp(1000, 30000), 1);
        }
    }

    pub fn login_v40(
        &self,
        ip: &str,
        port: u16,
        user: &str,
        pass: &str,
    ) -> Result<(i32, NetDvrDeviceInfoV30), u32> {
        let mut info = NetDvrUserLoginInfo {
            s_device_address: to_fixed_bytes(ip),
            by_use_transport: 0,
            w_port: port,
            s_user_name: to_fixed_bytes(user),
            s_password: to_fixed_bytes(pass),
            by_login_mode: 2, // Self-adaptive
            ..Default::default()
        };
        let mut dev40 = NetDvrDeviceInfoV40::default();
        let uid = unsafe { (self.net_dvr_login_v40)(&mut info, &mut dev40) };
        if uid >= 0 {
            return Ok((uid, dev40.stru_device_v30));
        }
        let err = self.last_error();
        if err == 17 || err == 29 {
            info.by_login_mode = 0;
            let uid2 = unsafe { (self.net_dvr_login_v40)(&mut info, &mut dev40) };
            if uid2 >= 0 {
                return Ok((uid2, dev40.stru_device_v30));
            }
            return Err(self.last_error());
        }
        Err(err)
    }

    pub fn logout(&self, user_id: i32) {
        if user_id >= 0 {
            unsafe {
                (self.net_dvr_logout)(user_id);
            }
        }
    }

    pub fn isapi_get(&self, user_id: i32, path: &str, out_buf_size: usize) -> Option<String> {
        let req_str = format!("GET {path}\0");
        let mut req_bytes = req_str.into_bytes();
        let req_len = (req_bytes.len() - 1) as u32;
        let mut out_buf = vec![0u8; out_buf_size];
        let mut status_buf = vec![0u8; 4096];

        let mut inp = NetDvrXmlConfigInput {
            dw_size: std::mem::size_of::<NetDvrXmlConfigInput>() as u32,
            lp_request_url: req_bytes.as_mut_ptr() as *mut c_void,
            dw_request_url_len: req_len,
            dw_recv_time_out: 3000,
            ..Default::default()
        };
        let mut outp = NetDvrXmlConfigOutput {
            dw_size: std::mem::size_of::<NetDvrXmlConfigOutput>() as u32,
            lp_out_buffer: out_buf.as_mut_ptr() as *mut c_void,
            dw_out_buffer_size: out_buf.len() as u32,
            lp_status_buffer: status_buf.as_mut_ptr() as *mut c_void,
            dw_status_size: status_buf.len() as u32,
            ..Default::default()
        };

        let ok = unsafe { (self.net_dvr_std_xml_config)(user_id, &mut inp, &mut outp) };
        if ok == 0 || outp.dw_returned_xml_size == 0 {
            return None;
        }
        let len = (outp.dw_returned_xml_size as usize).min(out_buf.len());
        Some(String::from_utf8_lossy(&out_buf[..len]).to_string())
    }

    pub fn real_play_v40(
        &self,
        user_id: i32,
        sdk_channel: i32,
        subtype: u32,
        cb: RealDataCallbackV30,
        user_data: *mut c_void,
    ) -> Result<i32, u32> {
        let mut preview = NetDvrPreviewInfo {
            l_channel: sdk_channel,
            dw_stream_type: subtype,
            dw_link_mode: 0, // TCP
            h_play_wnd: std::ptr::null_mut(),
            b_blocked: 1,
            b_passback_record: 0,
            by_preview_mode: 0,
            by_proto_type: 0,
            ..Default::default()
        };
        let handle = unsafe { (self.net_dvr_real_play_v40)(user_id, &mut preview, cb, user_data) };
        if handle < 0 {
            Err(self.last_error())
        } else {
            Ok(handle)
        }
    }

    pub fn stop_real_play(&self, real_handle: i32) {
        if real_handle >= 0 {
            unsafe {
                (self.net_dvr_stop_real_play)(real_handle);
            }
        }
    }

    pub fn make_key_frame(&self, user_id: i32, sdk_channel: i32, subtype: u32) {
        unsafe {
            if subtype == 1 {
                (self.net_dvr_make_key_frame_sub)(user_id, sdk_channel);
            } else {
                (self.net_dvr_make_key_frame)(user_id, sdk_channel);
            }
        }
    }

    pub fn play_get_port(&self) -> Option<i32> {
        let mut port = -1i32;
        if unsafe { (self.play_get_port)(&mut port) } != 0 && port >= 0 {
            Some(port)
        } else {
            None
        }
    }

    pub fn play_free_port(&self, port: i32) {
        if port >= 0 {
            unsafe {
                (self.play_free_port)(port);
            }
        }
    }

    pub fn play_open_stream(&self, port: i32, sys_head: Option<&[u8]>) -> bool {
        unsafe {
            (self.play_set_stream_open_mode)(port, 0);
            let (ptr, len) = match sys_head {
                Some(h) if !h.is_empty() => (h.as_ptr(), h.len() as u32),
                _ => (std::ptr::null(), 0),
            };
            (self.play_open_stream)(port, ptr, len, 2 * 1024 * 1024) != 0
        }
    }

    pub fn play_set_display_buf(&self, port: i32, num: u32) {
        unsafe {
            (self.play_set_display_buf)(port, num);
        }
    }

    pub fn play_set_secret_key(&self, port: i32, secret: &str) {
        if secret.is_empty() {
            return;
        }
        let mut pad16 = [0u8; 16];
        let src = secret.as_bytes();
        let copy_len = src.len().min(16);
        pad16[..copy_len].copy_from_slice(&src[..copy_len]);
        unsafe {
            (self.play_set_secret_key)(port, 1, pad16.as_ptr(), 128);
        }
    }

    pub fn play_set_dec_callback(
        &self,
        port: i32,
        cb: DecCallbackFun,
        user_data: *mut c_void,
    ) {
        unsafe {
            (self.play_set_dec_callback_mend)(port, cb, user_data);
        }
    }

    pub fn play_start(&self, port: i32) -> bool {
        unsafe { (self.play_play)(port, std::ptr::null_mut()) != 0 }
    }

    pub fn play_stop(&self, port: i32) {
        if port >= 0 {
            unsafe {
                (self.play_stop)(port);
            }
        }
    }

    pub fn play_close_stream(&self, port: i32) {
        if port >= 0 {
            unsafe {
                (self.play_close_stream)(port);
            }
        }
    }

    pub fn play_input_data(&self, port: i32, data: &[u8]) -> bool {
        if port < 0 || data.is_empty() {
            return false;
        }
        unsafe { (self.play_input_data)(port, data.as_ptr(), data.len() as u32) != 0 }
    }
}

impl Drop for HikSdk {
    fn drop(&mut self) {
        unsafe {
            (self.net_dvr_cleanup)();
        }
    }
}

pub fn map_logical_channel(logical_channel: u32, dev_info: &NetDvrDeviceInfoV30) -> i32 {
    let analog_count = dev_info.by_chan_num as i32;
    let start_chan = if dev_info.by_start_chan > 0 {
        dev_info.by_start_chan as i32
    } else {
        1
    };
    let start_d_chan = if dev_info.by_start_d_chan > 0 {
        dev_info.by_start_d_chan as i32
    } else {
        33
    };
    let ch = logical_channel as i32;
    if analog_count > 0 {
        if ch <= analog_count {
            start_chan + (ch - 1)
        } else {
            start_d_chan + (ch - analog_count - 1)
        }
    } else {
        start_d_chan + (ch - 1)
    }
}

pub fn translate_error(code: u32) -> &'static str {
    match code {
        1 => "Usuário ou senha incorretos",
        2 => "Sem permissão de visualização remota no DVR (verifique permissões do usuário)",
        4 => "Número de canal inválido ou canal sem câmera",
        5 => "Limite de conexões simultâneas no DVR excedido",
        7 => "Falha de rede / tempo esgotado conectando ao DVR",
        8 => "Falha ao enviar dados ao DVR",
        9 => "Falha ao receber dados do DVR",
        10 => "Tempo esgotado aguardando resposta do DVR",
        17 => "Parâmetro inválido",
        29 => "Operação falhou no dispositivo",
        47 => "Usuário bloqueado ou sem permissão",
        52 => "Máximo de usuários logados no DVR",
        152 => "Usuário bloqueado por tentativas inválidas",
        155 => "Versão de protocolo de login não suportada pelo DVR",
        _ => "Erro Hikvision SDK",
    }
}
