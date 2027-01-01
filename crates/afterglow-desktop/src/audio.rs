//! Wires `WasapiLoopbackCapture` -> `afterglow_core::audio_fft::AudioSpectrumAnalyzer`
//! -> latest-frame mailbox -> ~30 Hz Tauri IPC Channel & cross-window event publisher.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use afterglow_core::audio_fft::{AudioAnalysisFrame, AudioSpectrumAnalyzer, DEFAULT_FFT_SIZE};
use afterglow_platform_win::{
    enumerate_output_devices, AudioDeviceInfo, AudioFormatInfo, WasapiEvent, WasapiLoopbackCapture,
};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter};

use crate::commands::AudioFrameDto;

pub const EVENT_AUDIO_CHANGED: &str = "afterglow://audio-changed";
pub const EVENT_AUDIO_STATUS: &str = "afterglow://audio-status";
const PUBLISH_INTERVAL_MS: u64 = 33; // ~30 Hz

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioCaptureStatusDto {
    pub capturing: bool,
    pub state_label: String,
    pub device_id: Option<String>,
    pub device_name: Option<String>,
    pub format: Option<AudioFormatInfo>,
    pub available_devices: Vec<AudioDeviceInfo>,
    pub frames_processed: u64,
    pub frames_published: u64,
    pub published_hz: f64,
    pub error: Option<String>,
}

impl Default for AudioCaptureStatusDto {
    fn default() -> Self {
        Self {
            capturing: false,
            state_label: "stopped".to_string(),
            device_id: None,
            device_name: None,
            format: None,
            available_devices: Vec::new(),
            frames_processed: 0,
            frames_published: 0,
            published_hz: 0.0,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioStreamPacket {
    pub frame: AudioFrameDto,
    pub frames_processed: u64,
    pub frames_published: u64,
    pub published_hz: f64,
    pub capturing: bool,
}

pub struct AudioMailbox {
    pub latest_frame: AudioAnalysisFrame,
    pub frames_processed: u64,
    pub frames_published: u64,
    pub published_hz: f64,
}

impl Default for AudioMailbox {
    fn default() -> Self {
        Self {
            latest_frame: AudioAnalysisFrame::silent(),
            frames_processed: 0,
            frames_published: 0,
            published_hz: 0.0,
        }
    }
}

pub struct AudioCoordinator {
    app: Mutex<Option<AppHandle>>,
    analyzer: Mutex<AudioSpectrumAnalyzer>,
    pub mailbox: Mutex<AudioMailbox>,
    pub status: Mutex<AudioCaptureStatusDto>,
    channels: Mutex<Vec<Channel<AudioStreamPacket>>>,
    capture: Mutex<Option<WasapiLoopbackCapture>>,
    publisher_started: Mutex<bool>,
    stopping: AtomicBool,
    publication_pending: AtomicBool,
}

impl Default for AudioCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioCoordinator {
    pub fn new() -> Self {
        Self::with_devices(enumerate_output_devices())
    }

    fn with_devices(available_devices: Vec<AudioDeviceInfo>) -> Self {
        Self {
            app: Mutex::new(None),
            analyzer: Mutex::new(AudioSpectrumAnalyzer::new(DEFAULT_FFT_SIZE)),
            mailbox: Mutex::new(AudioMailbox::default()),
            status: Mutex::new(AudioCaptureStatusDto {
                available_devices,
                ..Default::default()
            }),
            channels: Mutex::new(Vec::new()),
            capture: Mutex::new(None),
            publisher_started: Mutex::new(false),
            stopping: AtomicBool::new(false),
            publication_pending: AtomicBool::new(false),
        }
    }

    pub fn attach_and_start(self: &Arc<Self>, app: AppHandle) {
        if self.stopping.load(Ordering::Acquire) {
            return;
        }
        if let Ok(mut g) = self.app.lock() {
            *g = Some(app.clone());
        }

        // Spawn dedicated WASAPI capture worker connected straight to `AudioSpectrumAnalyzer`.
        let mut cap_guard = self.capture.lock().unwrap_or_else(|e| e.into_inner());
        if cap_guard.is_none() {
            let self_audio = Arc::clone(self);
            let self_event = Arc::clone(self);
            *cap_guard = Some(WasapiLoopbackCapture::spawn(
                DEFAULT_FFT_SIZE,
                move |samples, sample_rate, now| {
                    self_audio.on_audio_window(samples, sample_rate, now);
                },
                move |ev| {
                    self_event.on_wasapi_event(ev);
                },
            ));
        }

        let mut pub_started = self
            .publisher_started
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if !*pub_started {
            *pub_started = true;
            let self_pub = Arc::clone(self);
            thread::Builder::new()
                .name("afterglow-audio-publisher".to_string())
                .spawn(move || publisher_loop(self_pub))
                .ok();
        }
    }

    fn on_audio_window(&self, samples: &[f32], sample_rate: f64, now: f64) {
        if self.stopping.load(Ordering::Acquire) {
            return;
        }
        let frame = {
            let mut analyzer = self.analyzer.lock().unwrap_or_else(|e| e.into_inner());
            analyzer.analyze(samples, sample_rate, now)
        };
        let mut mb = self.mailbox.lock().unwrap_or_else(|e| e.into_inner());
        if self.stopping.load(Ordering::Acquire) {
            return;
        }
        mb.latest_frame = frame;
        mb.frames_processed += 1;
    }

    // Every outbound native WebView send runs on the same main thread as
    // shutdown. A queued callback after shutdown observes the gate and does
    // nothing; unlike a worker join this cannot deadlock the UI event loop.
    fn dispatch_on_main(
        self: &Arc<Self>,
        work: impl FnOnce(&Self, &AppHandle) + Send + 'static,
    ) -> bool {
        if self.stopping.load(Ordering::Acquire) {
            return false;
        }
        let Some(app) = self.app.lock().ok().and_then(|g| g.clone()) else {
            return false;
        };
        let coordinator = Arc::clone(self);
        let target = app.clone();
        app.run_on_main_thread(move || {
            if !coordinator.stopping.load(Ordering::Acquire) {
                work(&coordinator, &target);
            }
        })
        .is_ok()
    }

    fn emit_silent_packet(self: &Arc<Self>) {
        let silent = AudioAnalysisFrame::silent();
        let packet = {
            let mut mb = self.mailbox.lock().unwrap_or_else(|e| e.into_inner());
            mb.latest_frame = silent.clone();
            mb.published_hz = 0.0;
            AudioStreamPacket {
                frame: AudioFrameDto::from(&silent),
                frames_processed: mb.frames_processed,
                frames_published: mb.frames_published,
                published_hz: 0.0,
                capturing: false,
            }
        };
        self.dispatch_on_main(move |coordinator, app| {
            let mut list = coordinator
                .channels
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            list.retain(|ch| ch.send(packet.clone()).is_ok());
            drop(list);
            let _ = app.emit(EVENT_AUDIO_CHANGED, AudioFrameDto::from(&silent));
        });
    }

    fn on_wasapi_event(self: &Arc<Self>, ev: WasapiEvent) {
        if self.stopping.load(Ordering::Acquire) {
            return;
        }
        let mut emit_silent = false;
        let mut reset_mailbox = false;
        let next_status = {
            let mut st = self.status.lock().unwrap_or_else(|e| e.into_inner());
            if self.stopping.load(Ordering::Acquire) {
                return;
            }
            match ev {
                WasapiEvent::Started { device, format } => {
                    st.capturing = true;
                    st.state_label = "capturing".to_string();
                    st.device_id = Some(device.id);
                    st.device_name = Some(device.name);
                    st.format = Some(format);
                    st.error = None;
                }
                WasapiEvent::Stopped => {
                    st.capturing = false;
                    st.state_label = "stopped".to_string();
                    st.format = None;
                    st.error = None;
                    emit_silent = true;
                }
                WasapiEvent::Reconnecting { reason } => {
                    st.state_label = "reconnecting".to_string();
                    st.error = Some(reason);
                    reset_mailbox = true;
                }
                WasapiEvent::Error { message } => {
                    st.state_label = "error".to_string();
                    st.error = Some(message);
                    emit_silent = true;
                }
            }
            st.clone()
        };

        // Do not nest status→mailbox: initial channel subscription used to
        // acquire mailbox→status, deadlocking on endpoint reconnection.
        if reset_mailbox {
            let mut mb = self.mailbox.lock().unwrap_or_else(|e| e.into_inner());
            mb.latest_frame = AudioAnalysisFrame::silent();
        }
        if emit_silent {
            self.emit_silent_packet();
        }
        self.dispatch_on_main(move |_, app| {
            let _ = app.emit(EVENT_AUDIO_STATUS, next_status);
        });
    }

    pub fn start_capture(&self, device_id: Option<String>) {
        if self.stopping.load(Ordering::Acquire) {
            return;
        }
        let devices = enumerate_output_devices();
        {
            let mut st = self.status.lock().unwrap_or_else(|e| e.into_inner());
            if self.stopping.load(Ordering::Acquire) {
                return;
            }
            st.available_devices = devices;
            st.capturing = true;
            st.state_label = "starting".to_string();
            st.error = None;
        }
        if let Some(cap) = self
            .capture
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            cap.start(device_id);
        }
    }

    pub fn stop_capture(self: &Arc<Self>) {
        if self.stopping.load(Ordering::Acquire) {
            return;
        }
        if let Some(cap) = self
            .capture
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            cap.stop();
        }
        let next_status = {
            let mut st = self.status.lock().unwrap_or_else(|e| e.into_inner());
            st.capturing = false;
            st.state_label = "stopped".to_string();
            st.error = None;
            st.clone()
        };
        self.emit_silent_packet();
        self.dispatch_on_main(move |_, app| {
            let _ = app.emit(EVENT_AUDIO_STATUS, next_status);
        });
    }

    /// Called on the native main thread before closing child WebViews.
    /// Stop publishing immediately, including already queued UI callbacks.
    pub fn shutdown(&self) {
        if self.stopping.swap(true, Ordering::AcqRel) {
            return;
        }
        self.publication_pending.store(false, Ordering::Release);
        {
            let mut st = self.status.lock().unwrap_or_else(|e| e.into_inner());
            st.capturing = false;
            st.state_label = "stopped".to_string();
            st.format = None;
            st.error = None;
        }
        {
            let mut mb = self.mailbox.lock().unwrap_or_else(|e| e.into_inner());
            mb.latest_frame = AudioAnalysisFrame::silent();
            mb.published_hz = 0.0;
        }
        self.channels
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.app.lock().unwrap_or_else(|e| e.into_inner()).take();
        let capture = self
            .capture
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(cap) = capture {
            // WASAPI handle Drop joins its worker. Never join on the native UI
            // thread; an in-flight COM/driver call may take an arbitrary time.
            let _ = thread::Builder::new()
                .name("afterglow-audio-shutdown".to_string())
                .spawn(move || drop(cap));
        }
    }

    pub fn refresh_devices(&self) -> Vec<AudioDeviceInfo> {
        let devs = enumerate_output_devices();
        let mut st = self.status.lock().unwrap_or_else(|e| e.into_inner());
        st.available_devices = devs.clone();
        devs
    }

    pub fn status_snapshot(&self) -> AudioCaptureStatusDto {
        let mut st = self
            .status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let mb = self.mailbox.lock().unwrap_or_else(|e| e.into_inner());
        st.frames_processed = mb.frames_processed;
        st.frames_published = mb.frames_published;
        st.published_hz = mb.published_hz;
        st
    }

    pub fn latest_frame_dto(&self) -> AudioFrameDto {
        let mb = self.mailbox.lock().unwrap_or_else(|e| e.into_inner());
        AudioFrameDto::from(&mb.latest_frame)
    }

    pub fn subscribe_channel(self: &Arc<Self>, ch: Channel<AudioStreamPacket>) {
        if self.stopping.load(Ordering::Acquire) {
            return;
        }
        let capturing = self
            .status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .capturing;
        let packet = {
            let mb = self.mailbox.lock().unwrap_or_else(|e| e.into_inner());
            AudioStreamPacket {
                frame: AudioFrameDto::from(&mb.latest_frame),
                frames_processed: mb.frames_processed,
                frames_published: mb.frames_published,
                published_hz: mb.published_hz,
                capturing,
            }
        };
        self.dispatch_on_main(move |coordinator, _| {
            if ch.send(packet).is_ok() {
                let mut list = coordinator
                    .channels
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                list.push(ch);
            }
        });
    }
}

fn publisher_loop(coord: Arc<AudioCoordinator>) {
    let mut window_start = Instant::now();
    let mut window_count = 0u64;

    while !coord.stopping.load(Ordering::Acquire) {
        let capturing = coord
            .status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .capturing;
        if !capturing {
            window_start = Instant::now();
            window_count = 0;
            thread::sleep(Duration::from_millis(120));
            continue;
        }

        let start = Instant::now();
        // Only one queued high-rate publication: busy main thread drops
        // intermediate frames instead of accumulating stale IPC callbacks.
        if coord
            .publication_pending
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            thread::sleep(Duration::from_millis(PUBLISH_INTERVAL_MS));
            continue;
        }
        window_count += 1;
        let elapsed = window_start.elapsed().as_secs_f64();

        let packet = {
            let mut mb = coord.mailbox.lock().unwrap_or_else(|e| e.into_inner());
            mb.frames_published += 1;
            if elapsed >= 0.5 {
                mb.published_hz = (window_count as f64 / elapsed * 100.0).round() / 100.0;
                window_start = Instant::now();
                window_count = 0;
            }
            AudioStreamPacket {
                frame: AudioFrameDto::from(&mb.latest_frame),
                frames_processed: mb.frames_processed,
                frames_published: mb.frames_published,
                published_hz: mb.published_hz,
                capturing: true,
            }
        };

        let queued = coord.dispatch_on_main(move |coordinator, app| {
            // Stop/reconnect may happen between producing and displaying a
            // frame; a stopped capture must not publish stale active audio.
            let capturing = coordinator
                .status
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .capturing;
            if capturing {
                let mut list = coordinator
                    .channels
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                list.retain(|ch| ch.send(packet.clone()).is_ok());
                drop(list);
                let _ = app.emit(EVENT_AUDIO_CHANGED, packet.frame);
            }
            coordinator
                .publication_pending
                .store(false, Ordering::Release);
        });
        if !queued {
            coord.publication_pending.store(false, Ordering::Release);
        }

        let spent = start.elapsed();
        let target = Duration::from_millis(PUBLISH_INTERVAL_MS);
        if spent < target {
            thread::sleep(target - spent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_shutdown_closes_publication_gate_and_rejects_late_worker_event() {
        let coordinator = Arc::new(AudioCoordinator::with_devices(Vec::new()));
        coordinator.status.lock().unwrap().capturing = true;
        coordinator
            .publication_pending
            .store(true, Ordering::Release);
        coordinator.shutdown();
        coordinator.shutdown();
        assert!(coordinator.stopping.load(Ordering::Acquire));
        assert!(!coordinator.publication_pending.load(Ordering::Acquire));
        assert!(!coordinator.status_snapshot().capturing);
        assert!(!coordinator.dispatch_on_main(|_, _| panic!("publication after shutdown")));
        coordinator.on_wasapi_event(WasapiEvent::Started {
            device: AudioDeviceInfo {
                id: "synthetic".into(),
                name: "Synthetic".into(),
                is_default: true,
            },
            format: AudioFormatInfo {
                sample_rate_hz: 48000,
                channels: 2,
                bits_per_sample: 32,
                sample_format: "f32".into(),
            },
        });
        assert!(!coordinator.status_snapshot().capturing);
        coordinator.on_audio_window(&[0.0; 1024], 48000.0, 0.0);
        assert_eq!(coordinator.status_snapshot().frames_processed, 0);
    }

    #[test]
    fn audio_publisher_stops_without_waiting_for_ui_dispatch() {
        let coordinator = Arc::new(AudioCoordinator::with_devices(Vec::new()));
        coordinator.status.lock().unwrap().capturing = true;
        let worker = Arc::clone(&coordinator);
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let handle = thread::spawn(move || {
            publisher_loop(worker);
            let _ = done_tx.send(());
        });
        let start = Instant::now();
        while coordinator.status_snapshot().frames_published == 0 {
            assert!(start.elapsed() < Duration::from_secs(2));
            thread::sleep(Duration::from_millis(5));
        }
        coordinator.shutdown();
        done_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("publisher must stop after shutdown");
        handle.join().unwrap();
    }
}
