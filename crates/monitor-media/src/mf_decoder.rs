use bytes::Bytes;
use monitor_core::VideoFrame;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoCodec {
    H264,
    Hevc,
}

#[cfg(windows)]
pub struct MfVideoDecoder {
    transform: windows::Win32::Media::MediaFoundation::IMFTransform,
    width: u32,
    height: u32,
    stride: u32,
    seq: u64,
    _codec: VideoCodec,
}

// SAFETY: MfVideoDecoder initializes Media Foundation in the process-wide MTA and is owned
// exclusively (`&mut self`) by a single RTSP session task.
#[cfg(windows)]
unsafe impl Send for MfVideoDecoder {}

#[cfg(windows)]
impl MfVideoDecoder {
    pub fn new(codec: VideoCodec) -> Result<Self, String> {
        use windows::core::GUID;
        use windows::Win32::Media::MediaFoundation::*;
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER,
            COINIT_MULTITHREADED,
        };

        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET)
                .map_err(|e| format!("MFStartup falhou: {e}"))?;
        }

        let subtype = match codec {
            VideoCodec::H264 => MFVideoFormat_H264,
            VideoCodec::Hevc => MFVideoFormat_HEVC,
        };

        let transform: IMFTransform = match codec {
            VideoCodec::H264 => {
                // Built-in Windows H.264 decoder CLSID: {62CE7E72-4C71-4D20-B15D-452831A87D9D}
                let clsid_h264 = GUID::from_u128(0x62ce7e72_4c71_4d20_b15d_452831a87d9d);
                unsafe { CoCreateInstance(&clsid_h264, None, CLSCTX_INPROC_SERVER) }
                    .map_err(|e| format!("Decoder H.264 Media Foundation indisponível: {e}"))?
            }
            VideoCodec::Hevc => {
                let in_info = MFT_REGISTER_TYPE_INFO {
                    guidMajorType: MFMediaType_Video,
                    guidSubtype: MFVideoFormat_HEVC,
                };
                let mut activates_ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
                let mut count: u32 = 0;
                unsafe {
                    MFTEnumEx(
                        MFT_CATEGORY_VIDEO_DECODER,
                        MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_LOCALMFT | MFT_ENUM_FLAG_SORTANDFILTER,
                        Some(&in_info),
                        None,
                        &mut activates_ptr,
                        &mut count,
                    )
                    .map_err(|e| format!("MFTEnumEx HEVC falhou: {e}"))?;
                }
                if count == 0 || activates_ptr.is_null() {
                    if !activates_ptr.is_null() {
                        unsafe { CoTaskMemFree(Some(activates_ptr as *const _)) };
                    }
                    return Err(
                        "Decoder HEVC/H.265 não encontrado no Windows (instale a extensão de vídeo HEVC ou use sub-stream H.264)."
                            .to_string(),
                    );
                }
                let slice = unsafe { std::slice::from_raw_parts(activates_ptr, count as usize) };
                let activated: Result<IMFTransform, windows::core::Error> = slice[0]
                    .as_ref()
                    .ok_or_else(|| windows::core::Error::from_win32())
                    .and_then(|a| unsafe { a.ActivateObject::<IMFTransform>() });
                // Release activates cleanly
                for item in slice {
                    if let Some(a) = item {
                        let _ = a;
                    }
                }
                unsafe {
                    std::ptr::drop_in_place(std::ptr::slice_from_raw_parts_mut(
                        activates_ptr,
                        count as usize,
                    ));
                    CoTaskMemFree(Some(activates_ptr as *const _));
                }
                activated.map_err(|e| format!("Falha ao ativar decoder HEVC: {e}"))?
            }
        };

        let in_type = unsafe { MFCreateMediaType() }.map_err(|e| e.to_string())?;
        unsafe {
            in_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| e.to_string())?;
            in_type
                .SetGUID(&MF_MT_SUBTYPE, &subtype)
                .map_err(|e| e.to_string())?;
            in_type
                .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .map_err(|e| e.to_string())?;
            transform
                .SetInputType(0, &in_type, 0)
                .map_err(|e| format!("SetInputType falhou: {e}"))?;
        }

        let mut dec = Self {
            transform,
            width: 0,
            height: 0,
            stride: 0,
            seq: 0,
            _codec: codec,
        };
        dec.select_nv12_output()?;
        unsafe {
            let _ = dec.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
            let _ = dec.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
        }
        Ok(dec)
    }

    fn select_nv12_output(&mut self) -> Result<(), String> {
        use windows::Win32::Media::MediaFoundation::*;

        let mut idx = 0u32;
        while let Ok(out_type) = unsafe { self.transform.GetOutputAvailableType(0, idx) } {
            if let Ok(sub) = unsafe { out_type.GetGUID(&MF_MT_SUBTYPE) } {
                if sub == MFVideoFormat_NV12 {
                    unsafe {
                        self.transform
                            .SetOutputType(0, &out_type, 0)
                            .map_err(|e| format!("SetOutputType NV12 falhou: {e}"))?;
                    }
                    self.read_output_dimensions(&out_type);
                    return Ok(());
                }
            }
            idx += 1;
        }
        Err("Decoder Media Foundation não oferece saída NV12.".to_string())
    }

    fn read_output_dimensions(&mut self, mt: &windows::Win32::Media::MediaFoundation::IMFMediaType) {
        use windows::Win32::Media::MediaFoundation::*;
        if let Ok(packed) = unsafe { mt.GetUINT64(&MF_MT_FRAME_SIZE) } {
            self.width = (packed >> 32) as u32;
            self.height = (packed & 0xFFFF_FFFF) as u32;
        }
        if let Ok(stride) = unsafe { mt.GetUINT32(&MF_MT_DEFAULT_STRIDE) } {
            if stride > 0 {
                self.stride = stride;
            }
        }
        if self.stride == 0 {
            self.stride = self.width;
        }
    }

    pub fn decode_annexb(&mut self, annexb: &[u8]) -> Result<Vec<VideoFrame>, String> {
        use windows::Win32::Media::MediaFoundation::*;

        let mut frames = Vec::new();
        if !annexb.is_empty() {
            let mem_buf = unsafe { MFCreateMemoryBuffer(annexb.len() as u32) }
                .map_err(|e| format!("MFCreateMemoryBuffer: {e}"))?;
            unsafe {
                let mut ptr = std::ptr::null_mut();
                mem_buf
                    .Lock(&mut ptr, None, None)
                    .map_err(|e| format!("Buffer Lock: {e}"))?;
                std::ptr::copy_nonoverlapping(annexb.as_ptr(), ptr, annexb.len());
                mem_buf.Unlock().map_err(|e| e.to_string())?;
                mem_buf
                    .SetCurrentLength(annexb.len() as u32)
                    .map_err(|e| e.to_string())?;
            }
            let sample = unsafe { MFCreateSample() }.map_err(|e| e.to_string())?;
            unsafe {
                sample.AddBuffer(&mem_buf).map_err(|e| e.to_string())?;
                if let Err(e) = self.transform.ProcessInput(0, &sample, 0) {
                    if e.code() != MF_E_NOTACCEPTING {
                        return Err(format!("ProcessInput falhou: {e}"));
                    }
                }
            }
        }

        loop {
            let out_info = unsafe { self.transform.GetOutputStreamInfo(0) }
                .map_err(|e| format!("GetOutputStreamInfo: {e}"))?;
            let min_size = out_info
                .cbSize
                .max((self.width.max(64) * self.height.max(64) * 3) / 2);
            let out_buf = unsafe { MFCreateMemoryBuffer(min_size) }.map_err(|e| e.to_string())?;
            let out_sample = unsafe { MFCreateSample() }.map_err(|e| e.to_string())?;
            unsafe {
                out_sample.AddBuffer(&out_buf).map_err(|e| e.to_string())?;
            }

            let mut buffers = [MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: std::mem::ManuallyDrop::new(Some(out_sample)),
                dwStatus: 0,
                pEvents: std::mem::ManuallyDrop::new(None),
            }];
            let mut status = 0u32;
            let res = unsafe { self.transform.ProcessOutput(0, &mut buffers, &mut status) };

            let sample_opt = unsafe { std::mem::ManuallyDrop::take(&mut buffers[0].pSample) };
            let _events_opt = unsafe { std::mem::ManuallyDrop::take(&mut buffers[0].pEvents) };

            match res {
                Ok(()) => {
                    if let Some(s) = sample_opt {
                        if let Ok(buf) = unsafe { s.ConvertToContiguousBuffer() } {
                            let mut ptr = std::ptr::null_mut();
                            let mut cur_len = 0u32;
                            if unsafe { buf.Lock(&mut ptr, None, Some(&mut cur_len)) }.is_ok() {
                                if self.width > 0 && self.height > 0 {
                                    let stride = self.stride.max(self.width);
                                    let needed =
                                        (stride as usize) * (self.height as usize) * 3 / 2;
                                    if cur_len as usize >= needed {
                                        let raw = unsafe {
                                            std::slice::from_raw_parts(ptr, needed)
                                        };
                                        self.seq += 1;
                                        frames.push(VideoFrame::nv12(
                                            self.width,
                                            self.height,
                                            stride,
                                            Bytes::copy_from_slice(raw),
                                            self.seq,
                                        ));
                                    }
                                }
                                let _ = unsafe { buf.Unlock() };
                            }
                        }
                    }
                }
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    self.select_nv12_output()?;
                }
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => {
                    break;
                }
                Err(e) => {
                    return Err(format!("ProcessOutput falhou: {e}"));
                }
            }
        }
        Ok(frames)
    }
}

#[cfg(windows)]
impl Drop for MfVideoDecoder {
    fn drop(&mut self) {
        use windows::Win32::Media::MediaFoundation::{
            MFShutdown, MFT_MESSAGE_NOTIFY_END_OF_STREAM,
        };
        unsafe {
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = MFShutdown();
        }
    }
}
