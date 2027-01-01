//! Windows WASAPI system-wide audio loopback capture.
//!
//! - Uses `IMMDeviceEnumerator` + `IAudioClient` (`AUDCLIENT_STREAMFLAGS_LOOPBACK`) + `IAudioCaptureClient`.
//! - Runs exclusively on a dedicated MTA worker thread (`COINIT_MULTITHREADED`).
//! - Zero heap allocations on the capture packet hot path (pre-allocated mono scratch buffer).
//! - Automatically detects default-device changes and recovers from `AUDCLIENT_E_DEVICE_INVALIDATED`.
//!
//! Note on per-process loopback: Windows 10 build 20348+ / Windows 11 supports
//! `AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS` via `ActivateAudioInterfaceAsync`. The target OS here
//! is build `26300` (supported), while Afterglow matches macOS system-wide capture first.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

pub const DEFAULT_WINDOW_SAMPLES: usize = 1024;
const DEFAULT_BUFFER_DURATION_100NS: i64 = 500_000; // 50 ms shared-mode buffer

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioFormatInfo {
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub bits_per_sample: u16,
    pub sample_format: String,
}

#[derive(Debug, Clone)]
pub enum WasapiEvent {
    Started {
        device: AudioDeviceInfo,
        format: AudioFormatInfo,
    },
    Stopped,
    Reconnecting {
        reason: String,
    },
    Error {
        message: String,
    },
}

#[derive(Debug)]
enum WasapiCommand {
    Start { device_id: Option<String> },
    Stop,
    Shutdown,
}

/// Thread-safe handle owning the dedicated WASAPI loopback capture thread.
pub struct WasapiLoopbackCapture {
    tx: Sender<WasapiCommand>,
    worker: Option<JoinHandle<()>>,
}

impl WasapiLoopbackCapture {
    pub fn spawn<FA, FE>(window_samples: usize, on_audio: FA, on_event: FE) -> Self
    where
        FA: Fn(&[f32], f64, f64) + Send + Sync + 'static,
        FE: Fn(WasapiEvent) + Send + Sync + 'static,
    {
        let (tx, rx) = mpsc::channel::<WasapiCommand>();
        let audio_cb: Arc<dyn Fn(&[f32], f64, f64) + Send + Sync> = Arc::new(on_audio);
        let event_cb: Arc<dyn Fn(WasapiEvent) + Send + Sync> = Arc::new(on_event);
        let win_len = window_samples.max(256);
        let worker = thread::Builder::new()
            .name("afterglow-wasapi-loopback".to_string())
            .spawn(move || worker_main(win_len, rx, audio_cb, event_cb))
            .ok();
        Self { tx, worker }
    }

    pub fn start(&self, device_id: Option<String>) {
        let _ = self.tx.send(WasapiCommand::Start { device_id });
    }

    pub fn stop(&self) {
        let _ = self.tx.send(WasapiCommand::Stop);
    }
}

impl Drop for WasapiLoopbackCapture {
    fn drop(&mut self) {
        let _ = self.tx.send(WasapiCommand::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

/// Enumerates active Windows audio render endpoints on a short-lived MTA check.
#[cfg(target_os = "windows")]
pub fn enumerate_output_devices() -> Vec<AudioDeviceInfo> {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
    let devices = enumerate_output_devices_in_mta();
    if com_ok {
        unsafe { CoUninitialize() };
    }
    devices
}

#[cfg(not(target_os = "windows"))]
pub fn enumerate_output_devices() -> Vec<AudioDeviceInfo> {
    Vec::new()
}

#[cfg(target_os = "windows")]
fn enumerate_output_devices_in_mta() -> Vec<AudioDeviceInfo> {
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

    let enumerator: IMMDeviceEnumerator =
        match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
            Ok(e) => e,
            Err(_) => return Vec::new(),
        };

    let default_id = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
        .ok()
        .and_then(|d| device_id_string(&d));

    let collection = match unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) } {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    let count = unsafe { collection.GetCount() }.unwrap_or(0);
    let mut out = Vec::with_capacity(count as usize);
    for idx in 0..count {
        if let Ok(dev) = unsafe { collection.Item(idx) } {
            if let Some(id) = device_id_string(&dev) {
                let name = device_friendly_name(&dev).unwrap_or_else(|| id.clone());
                let is_default = default_id.as_deref() == Some(id.as_str());
                out.push(AudioDeviceInfo {
                    id,
                    name,
                    is_default,
                });
            }
        }
    }
    out.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

#[cfg(target_os = "windows")]
fn device_id_string(dev: &windows::Win32::Media::Audio::IMMDevice) -> Option<String> {
    use windows::Win32::System::Com::CoTaskMemFree;
    let pwstr = unsafe { dev.GetId() }.ok()?;
    let s = unsafe { pwstr.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(pwstr.0 as *const _)) };
    s
}

#[cfg(target_os = "windows")]
fn device_friendly_name(dev: &windows::Win32::Media::Audio::IMMDevice) -> Option<String> {
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
    use windows::Win32::System::Com::STGM_READ;

    let store = unsafe { dev.OpenPropertyStore(STGM_READ) }.ok()?;
    let mut pv = unsafe { store.GetValue(&PKEY_Device_FriendlyName) }.ok()?;
    let pwstr = unsafe { PropVariantToStringAlloc(&pv) }.ok()?;
    let name = unsafe { pwstr.to_string() }.ok();
    unsafe {
        windows::Win32::System::Com::CoTaskMemFree(Some(pwstr.0 as *const _));
        let _ = windows::Win32::System::Com::StructuredStorage::PropVariantClear(&mut pv);
    }
    name
}

#[cfg(target_os = "windows")]
#[derive(Clone, Copy)]
enum SampleKind {
    Float32,
    Int16,
    Int24,
    Int32,
}

#[cfg(target_os = "windows")]
struct ActiveCapture {
    audio_client: windows::Win32::Media::Audio::IAudioClient,
    capture_client: windows::Win32::Media::Audio::IAudioCaptureClient,
    device_id: String,
    following_default: bool,
    sample_rate: u32,
    channels: usize,
    block_align: usize,
    sample_kind: SampleKind,
}

#[cfg(target_os = "windows")]
impl Drop for ActiveCapture {
    fn drop(&mut self) {
        unsafe {
            let _ = self.audio_client.Stop();
        }
    }
}

#[cfg(target_os = "windows")]
fn open_loopback_capture(
    requested_device_id: Option<&str>,
) -> Result<(ActiveCapture, AudioDeviceInfo, AudioFormatInfo), String> {
    use windows::core::PCWSTR;
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator,
        MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX,
        WAVEFORMATEXTENSIBLE,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};

    const WAVE_FORMAT_PCM: u16 = 1;
    const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
    const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;
    const KSDATAFORMAT_SUBTYPE_PCM: windows::core::GUID =
        windows::core::GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);
    const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: windows::core::GUID =
        windows::core::GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);

    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|e| format!("Failed to create MMDeviceEnumerator: {e}"))?;

    let (device, following_default) = match requested_device_id {
        Some(id) if !id.trim().is_empty() => {
            let wide: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
            let dev = unsafe { enumerator.GetDevice(PCWSTR(wide.as_ptr())) }
                .map_err(|e| format!("Selected audio device unavailable: {e}"))?;
            (dev, false)
        }
        _ => {
            let dev = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
                .map_err(|e| format!("No active default output device: {e}"))?;
            (dev, true)
        }
    };

    let dev_id = device_id_string(&device).unwrap_or_default();
    let dev_name = device_friendly_name(&device).unwrap_or_else(|| "Default Output".to_string());

    let audio_client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }
        .map_err(|e| format!("IAudioClient activation failed: {e}"))?;

    let fmt_ptr: *mut WAVEFORMATEX =
        unsafe { audio_client.GetMixFormat() }.map_err(|e| format!("GetMixFormat failed: {e}"))?;
    if fmt_ptr.is_null() {
        return Err("GetMixFormat returned null".to_string());
    }

    let (sample_rate, channels, bits_per_sample, block_align, sample_kind, format_label) = unsafe {
        let wf = *fmt_ptr;
        let bits = wf.wBitsPerSample;
        let kind_res = match wf.wFormatTag {
            WAVE_FORMAT_IEEE_FLOAT if bits == 32 => Ok((SampleKind::Float32, "f32")),
            WAVE_FORMAT_PCM if bits == 16 => Ok((SampleKind::Int16, "i16")),
            WAVE_FORMAT_PCM if bits == 24 => Ok((SampleKind::Int24, "i24")),
            WAVE_FORMAT_PCM if bits == 32 => Ok((SampleKind::Int32, "i32")),
            WAVE_FORMAT_EXTENSIBLE => {
                let ext = *(fmt_ptr as *const WAVEFORMATEXTENSIBLE);
                let sub = ext.SubFormat;
                if sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT && bits == 32 {
                    Ok((SampleKind::Float32, "f32"))
                } else if sub == KSDATAFORMAT_SUBTYPE_PCM && bits == 16 {
                    Ok((SampleKind::Int16, "i16"))
                } else if sub == KSDATAFORMAT_SUBTYPE_PCM && bits == 24 {
                    Ok((SampleKind::Int24, "i24"))
                } else if sub == KSDATAFORMAT_SUBTYPE_PCM && bits == 32 {
                    Ok((SampleKind::Int32, "i32"))
                } else {
                    Err(format!("Unsupported extensible audio format ({bits} bit)"))
                }
            }
            tag => Err(format!("Unsupported WASAPI format tag {tag} ({bits} bit)")),
        };
        match kind_res {
            Ok((sk, label)) => (
                wf.nSamplesPerSec,
                wf.nChannels,
                bits,
                wf.nBlockAlign as usize,
                sk,
                label.to_string(),
            ),
            Err(msg) => {
                CoTaskMemFree(Some(fmt_ptr as *const _));
                return Err(msg);
            }
        }
    };

    if channels == 0 || sample_rate == 0 || block_align == 0 {
        unsafe { CoTaskMemFree(Some(fmt_ptr as *const _)) };
        return Err("Invalid WASAPI mix format parameters".to_string());
    }

    let init_res = unsafe {
        audio_client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
            DEFAULT_BUFFER_DURATION_100NS,
            0,
            fmt_ptr,
            None,
        )
    };
    unsafe { CoTaskMemFree(Some(fmt_ptr as *const _)) };
    init_res.map_err(|e| format!("IAudioClient::Initialize loopback failed: {e}"))?;

    let capture_client: IAudioCaptureClient = unsafe { audio_client.GetService() }
        .map_err(|e| format!("GetService(IAudioCaptureClient) failed: {e}"))?;

    unsafe { audio_client.Start() }.map_err(|e| format!("IAudioClient::Start failed: {e}"))?;

    let dev_info = AudioDeviceInfo {
        id: dev_id.clone(),
        name: dev_name,
        is_default: following_default,
    };
    let fmt_info = AudioFormatInfo {
        sample_rate_hz: sample_rate,
        channels,
        bits_per_sample,
        sample_format: format_label,
    };
    let active = ActiveCapture {
        audio_client,
        capture_client,
        device_id: dev_id,
        following_default,
        sample_rate,
        channels: channels as usize,
        block_align,
        sample_kind,
    };
    Ok((active, dev_info, fmt_info))
}

#[cfg(target_os = "windows")]
fn worker_main(
    window_samples: usize,
    rx: Receiver<WasapiCommand>,
    on_audio: Arc<dyn Fn(&[f32], f64, f64) + Send + Sync>,
    on_event: Arc<dyn Fn(WasapiEvent) + Send + Sync>,
) {
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
    let origin = Instant::now();

    let mut active: Option<ActiveCapture> = None;
    let mut desired_device_id: Option<String> = None;
    let mut capturing = false;
    // Pre-allocated mono accumulator — zero heap allocations inside capture loop.
    let mut mono_buf = vec![0.0_f32; window_samples];
    let mut mono_fill = 0usize;
    let mut last_default_check = Instant::now();

    loop {
        let timeout = if capturing && active.is_some() {
            Duration::from_millis(10)
        } else if capturing {
            Duration::from_millis(500)
        } else {
            Duration::from_secs(60)
        };

        match rx.recv_timeout(timeout) {
            Ok(WasapiCommand::Start { device_id }) => {
                desired_device_id = device_id;
                capturing = true;
                active = None;
                mono_fill = 0;
                match open_loopback_capture(desired_device_id.as_deref()) {
                    Ok((cap, dev, fmt)) => {
                        on_event(WasapiEvent::Started {
                            device: dev,
                            format: fmt,
                        });
                        active = Some(cap);
                        last_default_check = Instant::now();
                    }
                    Err(msg) => {
                        on_event(WasapiEvent::Error { message: msg });
                    }
                }
            }
            Ok(WasapiCommand::Stop) => {
                capturing = false;
                active = None;
                mono_fill = 0;
                on_event(WasapiEvent::Stopped);
            }
            Ok(WasapiCommand::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                drop(active);
                break;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }

        if !capturing {
            continue;
        }

        // Reconnect attempt if currently unattached.
        if active.is_none() {
            match open_loopback_capture(desired_device_id.as_deref()) {
                Ok((cap, dev, fmt)) => {
                    mono_fill = 0;
                    on_event(WasapiEvent::Started {
                        device: dev,
                        format: fmt,
                    });
                    active = Some(cap);
                    last_default_check = Instant::now();
                }
                Err(msg) => {
                    on_event(WasapiEvent::Error { message: msg });
                }
            }
            continue;
        }

        // Check default output device changes once per second when following default.
        if last_default_check.elapsed() >= Duration::from_secs(1) {
            last_default_check = Instant::now();
            if let Some(cap) = active.as_ref() {
                if cap.following_default {
                    if let Ok(en) = unsafe {
                        CoCreateInstance::<_, IMMDeviceEnumerator>(
                            &MMDeviceEnumerator,
                            None,
                            CLSCTX_ALL,
                        )
                    } {
                        if let Ok(def_dev) =
                            unsafe { en.GetDefaultAudioEndpoint(eRender, eConsole) }
                        {
                            if let Some(def_id) = device_id_string(&def_dev) {
                                if def_id != cap.device_id {
                                    active = None;
                                    on_event(WasapiEvent::Reconnecting {
                                        reason: "Default output device changed".to_string(),
                                    });
                                    continue;
                                }
                            }
                        }
                    }
                }
            }
        }

        let mut disconnected_reason: Option<String> = None;
        if let Some(cap) = active.as_ref() {
            loop {
                let packet_frames = match unsafe { cap.capture_client.GetNextPacketSize() } {
                    Ok(n) => n,
                    Err(e) => {
                        disconnected_reason = Some(format!("Capture invalidated: {e}"));
                        break;
                    }
                };
                if packet_frames == 0 {
                    break;
                }

                let mut data_ptr: *mut u8 = std::ptr::null_mut();
                let mut frames_avail: u32 = 0;
                let mut flags: u32 = 0;
                if let Err(e) = unsafe {
                    cap.capture_client.GetBuffer(
                        &mut data_ptr,
                        &mut frames_avail,
                        &mut flags,
                        None,
                        None,
                    )
                } {
                    disconnected_reason = Some(format!("GetBuffer failed: {e}"));
                    break;
                }

                let is_silent = (flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0;
                let frame_count = frames_avail as usize;

                if is_silent || data_ptr.is_null() {
                    for _ in 0..frame_count {
                        mono_buf[mono_fill] = 0.0;
                        mono_fill += 1;
                        if mono_fill == window_samples {
                            on_audio(
                                &mono_buf,
                                cap.sample_rate as f64,
                                origin.elapsed().as_secs_f64(),
                            );
                            mono_fill = 0;
                        }
                    }
                } else {
                    let bytes = unsafe {
                        std::slice::from_raw_parts(data_ptr, frame_count * cap.block_align)
                    };
                    let ch = cap.channels;
                    let inv_ch = 1.0_f32 / ch as f32;
                    for frame in bytes.chunks_exact(cap.block_align) {
                        let sample = match cap.sample_kind {
                            SampleKind::Float32 => {
                                let mut sum = 0.0_f32;
                                for c in 0..ch {
                                    let off = c * 4;
                                    if off + 4 <= frame.len() {
                                        let v = f32::from_le_bytes([
                                            frame[off],
                                            frame[off + 1],
                                            frame[off + 2],
                                            frame[off + 3],
                                        ]);
                                        if v.is_finite() {
                                            sum += v;
                                        }
                                    }
                                }
                                sum * inv_ch
                            }
                            SampleKind::Int16 => {
                                let mut sum = 0.0_f32;
                                for c in 0..ch {
                                    let off = c * 2;
                                    if off + 2 <= frame.len() {
                                        let v = i16::from_le_bytes([frame[off], frame[off + 1]]);
                                        sum += v as f32 / 32768.0;
                                    }
                                }
                                sum * inv_ch
                            }
                            SampleKind::Int24 => {
                                let mut sum = 0.0_f32;
                                for c in 0..ch {
                                    let off = c * 3;
                                    if off + 3 <= frame.len() {
                                        let raw = ((frame[off] as i32) << 8)
                                            | ((frame[off + 1] as i32) << 16)
                                            | ((frame[off + 2] as i32) << 24);
                                        sum += (raw >> 8) as f32 / 8_388_608.0;
                                    }
                                }
                                sum * inv_ch
                            }
                            SampleKind::Int32 => {
                                let mut sum = 0.0_f32;
                                for c in 0..ch {
                                    let off = c * 4;
                                    if off + 4 <= frame.len() {
                                        let v = i32::from_le_bytes([
                                            frame[off],
                                            frame[off + 1],
                                            frame[off + 2],
                                            frame[off + 3],
                                        ]);
                                        sum += v as f32 / 2_147_483_648.0;
                                    }
                                }
                                sum * inv_ch
                            }
                        };
                        mono_buf[mono_fill] = if sample.is_finite() { sample } else { 0.0 };
                        mono_fill += 1;
                        if mono_fill == window_samples {
                            on_audio(
                                &mono_buf,
                                cap.sample_rate as f64,
                                origin.elapsed().as_secs_f64(),
                            );
                            mono_fill = 0;
                        }
                    }
                }

                let _ = unsafe { cap.capture_client.ReleaseBuffer(frames_avail) };
            }
        }

        if let Some(reason) = disconnected_reason {
            active = None;
            mono_fill = 0;
            on_event(WasapiEvent::Reconnecting { reason });
        }
    }

    if com_ok {
        unsafe { CoUninitialize() };
    }
}

#[cfg(not(target_os = "windows"))]
fn worker_main(
    _window_samples: usize,
    rx: Receiver<WasapiCommand>,
    _on_audio: Arc<dyn Fn(&[f32], f64, f64) + Send + Sync>,
    _on_event: Arc<dyn Fn(WasapiEvent) + Send + Sync>,
) {
    while let Ok(cmd) = rx.recv() {
        if matches!(cmd, WasapiCommand::Shutdown) {
            break;
        }
    }
}
