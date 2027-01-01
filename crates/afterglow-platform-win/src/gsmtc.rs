//! Windows Global System Media Transport Controls (GSMTC) playback monitor.
//!
//! Runs exclusively on a dedicated MTA worker thread (`COINIT_MULTITHREADED`) so
//! WinRT asynchronous calls never block WebView2's STA UI thread.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
#[cfg(any(target_os = "windows", test))]
use std::time::Instant;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use serde::{Deserialize, Serialize};

/// Difference between Windows FILETIME epoch (1601-01-01) and Unix epoch (1970-01-01)
/// in 100-nanosecond ticks.
const WIN_FILETIME_UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;
const TICKS_PER_SECOND: f64 = 10_000_000.0;
const MAX_ARTWORK_BYTES: usize = 2 * 1024 * 1024;
#[cfg(any(target_os = "windows", test))]
const ARTWORK_RETRY_DELAY: Duration = Duration::from_secs(5);

/// A missing thumbnail is not permanent: some sessions publish artwork only
/// after their metadata first appears. Never retry a valid cached image, and
/// never reuse the former track's artwork.
#[cfg(any(target_os = "windows", test))]
#[derive(Default)]
struct ArtworkCache {
    key: Option<String>,
    url: Option<String>,
    attempted_at: Option<Instant>,
}

#[cfg(any(target_os = "windows", test))]
impl ArtworkCache {
    fn should_decode(&mut self, key: &str, has_thumbnail: bool, now: Instant) -> bool {
        if self.key.as_deref() != Some(key) {
            self.key = Some(key.to_string());
            self.url = None;
            self.attempted_at = None;
        }
        if !has_thumbnail || self.url.is_some() {
            return false;
        }
        if self.attempted_at.map_or(false, |previous| {
            now.saturating_duration_since(previous) < ARTWORK_RETRY_DELAY
        }) {
            return false;
        }
        self.attempted_at = Some(now);
        true
    }
}
/// Maximum age (seconds) for extrapolating a static GSMTC `Position` using
/// `LastUpdatedTime`. Matches the `timeline_stale` (> 10.0 s) threshold so
/// bogus or ancient timestamps never produce unbounded jumps.
pub const MAX_TIMELINE_EXTRAPOLATION_SECS: f64 = 10.0;
const TIMELINE_TS_EPSILON_SECS: f64 = 0.001;
const TIMELINE_POS_EPSILON_SECS: f64 = 0.005;
const FUTURE_SKEW_TOLERANCE_SECS: f64 = 0.5;

/// Result of reconciling a Windows GSMTC timeline snapshot before feeding
/// `afterglow_core::playback_clock::PlaybackClock`.
#[derive(Debug, Clone, PartialEq)]
pub enum TimelineSyncDecision {
    /// Apply the reconciled position (seconds) to `PlaybackClock::sync`.
    Apply {
        position_secs: f64,
        extrapolated: bool,
    },
    /// Ignore a duplicate/static or out-of-order older timeline snapshot while
    /// track identity and playing state remain unchanged.
    IgnoreStale { reason: &'static str },
}

/// Stateful reconciler that translates Windows GSMTC's anchor-based
/// `(Position, LastUpdatedTime, PlaybackRate)` reports into monotonic live
/// positions while preserving genuine seeks, stalls, pauses, and track resets.
#[derive(Debug, Default, Clone)]
pub struct GsmtcTimelineTracker {
    active_identity: Option<String>,
    last_is_playing: Option<bool>,
    last_raw_position_secs: Option<f64>,
    last_updated_unix_secs: Option<f64>,
}

impl GsmtcTimelineTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.active_identity = None;
        self.last_is_playing = None;
        self.last_raw_position_secs = None;
        self.last_updated_unix_secs = None;
    }

    pub fn evaluate(
        &mut self,
        snap: &GsmtcPlaybackSnapshot,
        now_unix_secs: f64,
    ) -> TimelineSyncDecision {
        let raw_pos = if snap.position_secs.is_finite() {
            snap.position_secs.max(0.0)
        } else {
            0.0
        };
        let dur = if snap.duration_secs.is_finite() {
            snap.duration_secs.max(0.0)
        } else {
            0.0
        };
        let rate = snap
            .playback_rate
            .filter(|r| r.is_finite() && *r > 0.0 && *r <= 4.0)
            .unwrap_or(1.0);
        let updated = snap
            .timeline_last_updated_unix_secs
            .filter(|t| t.is_finite());

        let clamp_pos = |p: f64| -> f64 {
            let floored = p.max(0.0);
            if dur > 0.0 {
                floored.min(dur)
            } else {
                floored
            }
        };

        let extrapolate = |pos: f64, ts_opt: Option<f64>| -> (f64, bool) {
            if snap.is_playing && now_unix_secs.is_finite() {
                if let Some(ts) = ts_opt {
                    let age = now_unix_secs - ts;
                    if (-FUTURE_SKEW_TOLERANCE_SECS..=MAX_TIMELINE_EXTRAPOLATION_SECS)
                        .contains(&age)
                    {
                        let dt = age.max(0.0);
                        return (clamp_pos(pos + dt * rate), dt > TIMELINE_TS_EPSILON_SECS);
                    }
                }
            }
            (clamp_pos(pos), false)
        };

        // 1. Track identity change always resets tracking and applies immediately.
        if self.active_identity.as_deref() != Some(snap.session_identity.as_str()) {
            self.active_identity = Some(snap.session_identity.clone());
            self.last_is_playing = Some(snap.is_playing);
            self.last_raw_position_secs = Some(raw_pos);
            self.last_updated_unix_secs = updated;
            let (position_secs, extrapolated) = extrapolate(raw_pos, updated);
            return TimelineSyncDecision::Apply {
                position_secs,
                extrapolated,
            };
        }

        // 2. Reject strictly older out-of-order timeline updates for the same track.
        if let (Some(ts), Some(prev_ts)) = (updated, self.last_updated_unix_secs) {
            if ts < prev_ts - TIMELINE_TS_EPSILON_SECS {
                let reason = if self.last_is_playing != Some(snap.is_playing) {
                    "out_of_order_state_change"
                } else if !snap.is_playing {
                    "older_paused_timeline"
                } else {
                    "older_timeline_timestamp"
                };
                return TimelineSyncDecision::IgnoreStale { reason };
            }
        }

        // 3. Playing state transition always applies immediately (no extrapolation when paused).
        if self.last_is_playing != Some(snap.is_playing) {
            self.last_is_playing = Some(snap.is_playing);
            self.last_raw_position_secs = Some(raw_pos);
            self.last_updated_unix_secs = updated;
            let (position_secs, extrapolated) = extrapolate(raw_pos, updated);
            return TimelineSyncDecision::Apply {
                position_secs,
                extrapolated,
            };
        }

        // 4. Same track, same state: paused scrubbing always applies directly.
        if !snap.is_playing {
            self.last_raw_position_secs = Some(raw_pos);
            self.last_updated_unix_secs = updated;
            return TimelineSyncDecision::Apply {
                position_secs: clamp_pos(raw_pos),
                extrapolated: false,
            };
        }

        // 5. Same track, playing: skip static/repeated GSMTC anchors so periodic
        //    polling cannot hard-snap PlaybackClock backwards between updates.
        let same_pos = (raw_pos - self.last_raw_position_secs.unwrap_or(-1.0)).abs()
            <= TIMELINE_POS_EPSILON_SECS;
        match (updated, self.last_updated_unix_secs) {
            (Some(ts), Some(prev_ts))
                if (ts - prev_ts).abs() <= TIMELINE_TS_EPSILON_SECS && same_pos =>
            {
                return TimelineSyncDecision::IgnoreStale {
                    reason: "unchanged_timeline_anchor",
                };
            }
            (None, None) if same_pos => {
                return TimelineSyncDecision::IgnoreStale {
                    reason: "unchanged_position_without_timestamp",
                };
            }
            _ => {}
        }

        self.last_raw_position_secs = Some(raw_pos);
        self.last_updated_unix_secs = updated;
        let (position_secs, extrapolated) = extrapolate(raw_pos, updated);
        TimelineSyncDecision::Apply {
            position_secs,
            extrapolated,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GsmtcPlayerFilter {
    Automatic,
    Spotify,
    Music,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GsmtcPlayerKind {
    Spotify,
    AppleMusic,
    Other,
}

impl GsmtcPlayerKind {
    pub fn from_source_app_id(source_app_id: &str) -> Self {
        let lower = source_app_id.to_ascii_lowercase();
        if lower.contains("spotify") {
            Self::Spotify
        } else if lower.contains("applemusic")
            || lower.contains("appleinc.applemusic")
            || lower.contains("itunes")
        {
            Self::AppleMusic
        } else {
            Self::Other
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Spotify => "Spotify",
            Self::AppleMusic => "Apple Music",
            Self::Other => "Windows Media",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GsmtcSessionSummary {
    pub source_app_id: String,
    pub player_kind: GsmtcPlayerKind,
    pub playback_status: String,
    pub is_playing: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GsmtcPlaybackSnapshot {
    pub source_app_id: String,
    pub player_kind: GsmtcPlayerKind,
    pub player_label: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub track_number: i32,
    pub genres: Vec<String>,
    pub playback_status: String,
    pub is_playing: bool,
    pub playback_rate: Option<f64>,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub timeline_last_updated_unix_secs: Option<f64>,
    pub timeline_stale: bool,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_seek: bool,
    pub can_next: bool,
    pub can_previous: bool,
    pub artwork_data_url: Option<String>,
    pub session_identity: String,
}

impl GsmtcPlaybackSnapshot {
    /// Deterministic track identity key for change detection & artwork caching.
    pub fn track_key(&self) -> String {
        format!(
            "{}|{}|{}|{}",
            self.source_app_id,
            self.artist.trim(),
            self.title.trim(),
            self.duration_secs.round() as i64
        )
    }
}

#[derive(Debug, Clone)]
pub enum GsmtcEvent {
    MonitoringChanged {
        enabled: bool,
    },
    Snapshot {
        snapshot: Option<GsmtcPlaybackSnapshot>,
        available_sessions: Vec<GsmtcSessionSummary>,
    },
    Error {
        message: String,
    },
}

#[derive(Debug)]
enum WorkerCommand {
    Connect,
    Disconnect,
    SetFilter(GsmtcPlayerFilter),
    Refresh,
    PlayPause,
    Next,
    Previous,
    Seek(f64),
    SessionChanged,
    Shutdown,
}

#[cfg(any(target_os = "windows", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlayPauseAction {
    Play,
    Pause,
    Toggle,
}

#[cfg(any(target_os = "windows", test))]
fn play_pause_action(playing: bool, can_play: bool, can_pause: bool) -> PlayPauseAction {
    if playing && can_pause {
        PlayPauseAction::Pause
    } else if !playing && can_play {
        PlayPauseAction::Play
    } else {
        PlayPauseAction::Toggle
    }
}

/// Thread-safe handle controlling the background MTA GSMTC worker thread.
pub struct GsmtcMonitor {
    tx: Sender<WorkerCommand>,
    worker: Option<JoinHandle<()>>,
}

impl GsmtcMonitor {
    pub fn start<F>(initial_filter: GsmtcPlayerFilter, on_event: F) -> Self
    where
        F: Fn(GsmtcEvent) + Send + Sync + 'static,
    {
        let (tx, rx) = mpsc::channel::<WorkerCommand>();
        let tx_events = tx.clone();
        let cb: Arc<dyn Fn(GsmtcEvent) + Send + Sync> = Arc::new(on_event);
        let worker = thread::Builder::new()
            .name("afterglow-gsmtc-mta".to_string())
            .spawn(move || worker_main(initial_filter, rx, tx_events, cb))
            .ok();
        Self { tx, worker }
    }

    pub fn connect(&self) {
        let _ = self.tx.send(WorkerCommand::Connect);
    }

    pub fn disconnect(&self) {
        let _ = self.tx.send(WorkerCommand::Disconnect);
    }

    pub fn set_filter(&self, filter: GsmtcPlayerFilter) {
        let _ = self.tx.send(WorkerCommand::SetFilter(filter));
    }

    pub fn refresh(&self) {
        let _ = self.tx.send(WorkerCommand::Refresh);
    }

    pub fn play_pause(&self) {
        let _ = self.tx.send(WorkerCommand::PlayPause);
    }

    pub fn next_track(&self) {
        let _ = self.tx.send(WorkerCommand::Next);
    }

    pub fn previous_track(&self) {
        let _ = self.tx.send(WorkerCommand::Previous);
    }

    pub fn seek(&self, position_secs: f64) {
        let _ = self.tx.send(WorkerCommand::Seek(position_secs.max(0.0)));
    }
}

impl Drop for GsmtcMonitor {
    fn drop(&mut self) {
        let _ = self.tx.send(WorkerCommand::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

/// Runs a one-shot synchronous GSMTC session query on a fresh MTA worker thread.
pub fn probe_sessions_once(
    filter: GsmtcPlayerFilter,
) -> Result<(Option<GsmtcPlaybackSnapshot>, Vec<GsmtcSessionSummary>), String> {
    let handle = thread::Builder::new()
        .name("afterglow-gsmtc-probe".to_string())
        .spawn(move || probe_sessions_mta(filter))
        .map_err(|e| format!("Failed to spawn GSMTC probe thread: {e}"))?;
    handle
        .join()
        .map_err(|_| "GSMTC probe thread panicked".to_string())?
}

#[cfg(target_os = "windows")]
fn probe_sessions_mta(
    filter: GsmtcPlayerFilter,
) -> Result<(Option<GsmtcPlaybackSnapshot>, Vec<GsmtcSessionSummary>), String> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
    let res = (|| {
        let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .and_then(|op| op.join())
            .map_err(|e| format!("GSMTC RequestAsync failed: {e}"))?;
        let (session, summaries) = select_session(&mgr, filter);
        let mut artwork_cache = ArtworkCache::default();
        let snap = session.and_then(|s| read_snapshot(&s, &mut artwork_cache));
        Ok((snap, summaries))
    })();
    if com_ok {
        unsafe { CoUninitialize() };
    }
    res
}

#[cfg(not(target_os = "windows"))]
fn probe_sessions_mta(
    _filter: GsmtcPlayerFilter,
) -> Result<(Option<GsmtcPlaybackSnapshot>, Vec<GsmtcSessionSummary>), String> {
    Ok((None, Vec::new()))
}

#[cfg(target_os = "windows")]
fn worker_main(
    initial_filter: GsmtcPlayerFilter,
    rx: Receiver<WorkerCommand>,
    tx_events: Sender<WorkerCommand>,
    on_event: Arc<dyn Fn(GsmtcEvent) + Send + Sync>,
) {
    use windows::Foundation::TypedEventHandler;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession,
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };

    struct ActiveBindings {
        session: GlobalSystemMediaTransportControlsSession,
        source_app_id: String,
        tok_media: Option<i64>,
        tok_playback: Option<i64>,
        tok_timeline: Option<i64>,
    }

    impl ActiveBindings {
        fn detach(self) {
            if let Some(t) = self.tok_media {
                let _ = self.session.RemoveMediaPropertiesChanged(t);
            }
            if let Some(t) = self.tok_playback {
                let _ = self.session.RemovePlaybackInfoChanged(t);
            }
            if let Some(t) = self.tok_timeline {
                let _ = self.session.RemoveTimelinePropertiesChanged(t);
            }
        }
    }

    let mut manager: Option<GlobalSystemMediaTransportControlsSessionManager> = None;
    let mut mgr_tok_current: Option<i64> = None;
    let mut mgr_tok_sessions: Option<i64> = None;
    let mut active: Option<ActiveBindings> = None;
    let mut enabled = false;
    let mut last_manager_error: Option<String> = None;
    let mut filter = initial_filter;
    let mut artwork_cache = ArtworkCache::default();

    let attach_session = |session: GlobalSystemMediaTransportControlsSession,
                          tx: &Sender<WorkerCommand>|
     -> ActiveBindings {
        let source_app_id = session
            .SourceAppUserModelId()
            .map(|s| s.to_string_lossy())
            .unwrap_or_default();
        let tx1 = tx.clone();
        let tok_media = session
            .MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = tx1.send(WorkerCommand::SessionChanged);
                Ok(())
            }))
            .ok();
        let tx2 = tx.clone();
        let tok_playback = session
            .PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                let _ = tx2.send(WorkerCommand::SessionChanged);
                Ok(())
            }))
            .ok();
        let tx3 = tx.clone();
        let tok_timeline = session
            .TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = tx3.send(WorkerCommand::SessionChanged);
                Ok(())
            }))
            .ok();
        ActiveBindings {
            session,
            source_app_id,
            tok_media,
            tok_playback,
            tok_timeline,
        }
    };

    let sync_active = |mgr: &GlobalSystemMediaTransportControlsSessionManager,
                       filter: GsmtcPlayerFilter,
                       active: &mut Option<ActiveBindings>,
                       artwork_cache: &mut ArtworkCache,
                       tx: &Sender<WorkerCommand>,
                       cb: &Arc<dyn Fn(GsmtcEvent) + Send + Sync>| {
        let (candidate, summaries) = select_session(mgr, filter);
        let next_id = candidate
            .as_ref()
            .and_then(|s| s.SourceAppUserModelId().ok())
            .map(|h| h.to_string_lossy());
        let cur_id = active.as_ref().map(|a| a.source_app_id.clone());

        if next_id != cur_id {
            if let Some(old) = active.take() {
                old.detach();
            }
            if let Some(new_sess) = candidate {
                *active = Some(attach_session(new_sess, tx));
            }
            *artwork_cache = ArtworkCache::default();
        }

        let snap = active
            .as_ref()
            .and_then(|a| read_snapshot(&a.session, artwork_cache));
        cb(GsmtcEvent::Snapshot {
            snapshot: snap,
            available_sessions: summaries,
        });
    };

    let ensure_manager =
        |manager: &mut Option<GlobalSystemMediaTransportControlsSessionManager>,
         mgr_tok_current: &mut Option<i64>,
         mgr_tok_sessions: &mut Option<i64>,
         tx: &Sender<WorkerCommand>|
         -> Result<(), String> {
            if manager.is_some() {
                return Ok(());
            }
            let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .and_then(|op| op.join())
                .map_err(|e| format!("GSMTC RequestAsync failed: {e}"))?;
            let tx1 = tx.clone();
            *mgr_tok_current = mgr
                .CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = tx1.send(WorkerCommand::SessionChanged);
                    Ok(())
                }))
                .ok();
            let tx2 = tx.clone();
            *mgr_tok_sessions = mgr
                .SessionsChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = tx2.send(WorkerCommand::SessionChanged);
                    Ok(())
                }))
                .ok();
            *manager = Some(mgr);
            Ok(())
        };

    let detach_all = |manager: &mut Option<GlobalSystemMediaTransportControlsSessionManager>,
                      mgr_tok_current: &mut Option<i64>,
                      mgr_tok_sessions: &mut Option<i64>,
                      active: &mut Option<ActiveBindings>,
                      artwork_cache: &mut ArtworkCache| {
        if let Some(old) = active.take() {
            old.detach();
        }
        if let Some(mgr) = manager.take() {
            if let Some(t) = mgr_tok_current.take() {
                let _ = mgr.RemoveCurrentSessionChanged(t);
            }
            if let Some(t) = mgr_tok_sessions.take() {
                let _ = mgr.RemoveSessionsChanged(t);
            }
        }
        *artwork_cache = ArtworkCache::default();
    };

    loop {
        // Event-driven wait; coalesce bursty WinRT events naturally.
        let timeout = if enabled {
            if manager.is_some() {
                Duration::from_secs(2)
            } else {
                Duration::from_secs(5)
            }
        } else {
            Duration::from_secs(60)
        };
        let cmd = match rx.recv_timeout(timeout) {
            Ok(c) => c,
            Err(RecvTimeoutError::Timeout) => {
                if enabled {
                    WorkerCommand::Refresh
                } else {
                    continue;
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        };

        match cmd {
            WorkerCommand::Connect => {
                // Monitoring expresses the user's intent, even while Windows
                // is initializing or no session is published yet.
                enabled = true;
                on_event(GsmtcEvent::MonitoringChanged { enabled: true });
                match ensure_manager(
                    &mut manager,
                    &mut mgr_tok_current,
                    &mut mgr_tok_sessions,
                    &tx_events,
                ) {
                    Ok(()) => {
                        last_manager_error = None;
                        if let Some(mgr) = manager.as_ref() {
                            sync_active(
                                mgr,
                                filter,
                                &mut active,
                                &mut artwork_cache,
                                &tx_events,
                                &on_event,
                            );
                        }
                    }
                    Err(msg) => {
                        // Keep desired monitoring on. The worker retries on a
                        // bounded interval; a user disconnect cancels retries.
                        if last_manager_error.as_ref() != Some(&msg) {
                            last_manager_error = Some(msg.clone());
                            on_event(GsmtcEvent::Error { message: msg });
                        }
                    }
                }
            }
            WorkerCommand::Disconnect => {
                enabled = false;
                last_manager_error = None;
                detach_all(
                    &mut manager,
                    &mut mgr_tok_current,
                    &mut mgr_tok_sessions,
                    &mut active,
                    &mut artwork_cache,
                );
                on_event(GsmtcEvent::MonitoringChanged { enabled: false });
                on_event(GsmtcEvent::Snapshot {
                    snapshot: None,
                    available_sessions: Vec::new(),
                });
            }
            WorkerCommand::SetFilter(next_filter) => {
                filter = next_filter;
                if enabled {
                    if let Some(mgr) = manager.as_ref() {
                        sync_active(
                            mgr,
                            filter,
                            &mut active,
                            &mut artwork_cache,
                            &tx_events,
                            &on_event,
                        );
                    }
                }
            }
            WorkerCommand::Refresh | WorkerCommand::SessionChanged => {
                if enabled {
                    if manager.is_none() {
                        match ensure_manager(
                            &mut manager,
                            &mut mgr_tok_current,
                            &mut mgr_tok_sessions,
                            &tx_events,
                        ) {
                            Ok(()) => {
                                if last_manager_error.take().is_some() {
                                    on_event(GsmtcEvent::MonitoringChanged { enabled: true });
                                }
                            }
                            Err(msg) => {
                                if last_manager_error.as_ref() != Some(&msg) {
                                    last_manager_error = Some(msg.clone());
                                    on_event(GsmtcEvent::Error { message: msg });
                                }
                            }
                        }
                    }
                    if let Some(mgr) = manager.as_ref() {
                        sync_active(
                            mgr,
                            filter,
                            &mut active,
                            &mut artwork_cache,
                            &tx_events,
                            &on_event,
                        );
                    }
                }
            }
            command @ (WorkerCommand::PlayPause
            | WorkerCommand::Next
            | WorkerCommand::Previous
            | WorkerCommand::Seek(_)) => {
                let (label, outcome) = if let Some(a) = active.as_ref() {
                    match command {
                        WorkerCommand::PlayPause => {
                            // Spotify and other players may expose separate play/pause controls
                            // without supporting the generic toggle command reliably.
                            let direct = a.session.GetPlaybackInfo().ok().and_then(|info| {
                                let playing = info.PlaybackStatus().ok()?
                                    == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
                                let controls = info.Controls().ok()?;
                                match play_pause_action(
                                    playing,
                                    controls.IsPlayEnabled().unwrap_or(false),
                                    controls.IsPauseEnabled().unwrap_or(false),
                                ) {
                                    PlayPauseAction::Play => Some(a.session.TryPlayAsync()),
                                    PlayPauseAction::Pause => Some(a.session.TryPauseAsync()),
                                    PlayPauseAction::Toggle => None,
                                }
                            });
                            let result = direct
                                .unwrap_or_else(|| a.session.TryTogglePlayPauseAsync())
                                .and_then(|op| op.join());
                            ("Play/Pause", result)
                        }
                        WorkerCommand::Next => (
                            "Next track",
                            a.session.TrySkipNextAsync().and_then(|op| op.join()),
                        ),
                        WorkerCommand::Previous => (
                            "Previous track",
                            a.session.TrySkipPreviousAsync().and_then(|op| op.join()),
                        ),
                        WorkerCommand::Seek(pos_secs) => {
                            let ticks = (pos_secs.max(0.0) * TICKS_PER_SECOND).round() as i64;
                            (
                                "Seek",
                                a.session
                                    .TryChangePlaybackPositionAsync(ticks)
                                    .and_then(|op| op.join()),
                            )
                        }
                        _ => unreachable!(),
                    }
                } else {
                    on_event(GsmtcEvent::Error {
                        message: "No active Windows media session".to_string(),
                    });
                    continue;
                };
                // Refresh on every transport action, including next/previous. Retain the
                // player's authoritative state; never invent successful playback.
                if let Some(mgr) = manager.as_ref() {
                    sync_active(
                        mgr,
                        filter,
                        &mut active,
                        &mut artwork_cache,
                        &tx_events,
                        &on_event,
                    );
                }
                match outcome {
                    Ok(true) => {}
                    Ok(false) => on_event(GsmtcEvent::Error {
                        message: format!("{label}: the active player declined the command"),
                    }),
                    Err(err) => on_event(GsmtcEvent::Error {
                        message: format!("{label} failed: {err}"),
                    }),
                }
            }
            WorkerCommand::Shutdown => {
                detach_all(
                    &mut manager,
                    &mut mgr_tok_current,
                    &mut mgr_tok_sessions,
                    &mut active,
                    &mut artwork_cache,
                );
                break;
            }
        }
    }

    if com_ok {
        unsafe { CoUninitialize() };
    }
}

#[cfg(not(target_os = "windows"))]
fn worker_main(
    _initial_filter: GsmtcPlayerFilter,
    rx: Receiver<WorkerCommand>,
    _tx_events: Sender<WorkerCommand>,
    _on_event: Arc<dyn Fn(GsmtcEvent) + Send + Sync>,
) {
    while let Ok(cmd) = rx.recv() {
        if matches!(cmd, WorkerCommand::Shutdown) {
            break;
        }
    }
}

#[cfg(any(target_os = "windows", test))]
fn matches_player_filter(kind: GsmtcPlayerKind, filter: GsmtcPlayerFilter) -> bool {
    match filter {
        GsmtcPlayerFilter::Automatic => true,
        GsmtcPlayerFilter::Spotify => kind == GsmtcPlayerKind::Spotify,
        GsmtcPlayerFilter::Music => kind == GsmtcPlayerKind::AppleMusic,
    }
}

/// Prefer a playing matching session, retaining Windows' current session
/// when it is itself playing. A paused current session must not hide a
/// different app currently playing. Explicit filters never cross providers.
#[cfg(any(target_os = "windows", test))]
fn choose_session_index(
    summaries: &[GsmtcSessionSummary],
    filter: GsmtcPlayerFilter,
    current_source: Option<&str>,
) -> Option<usize> {
    let matches = |s: &GsmtcSessionSummary| matches_player_filter(s.player_kind, filter);
    let current = current_source.and_then(|source| {
        summaries
            .iter()
            .position(|s| matches(s) && s.source_app_id == source)
    });
    current
        .filter(|&index| summaries[index].is_playing)
        .or_else(|| summaries.iter().position(|s| matches(s) && s.is_playing))
        .or(current)
        .or_else(|| summaries.iter().position(matches))
}

#[cfg(target_os = "windows")]
fn select_session(
    mgr: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager,
    filter: GsmtcPlayerFilter,
) -> (
    Option<windows::Media::Control::GlobalSystemMediaTransportControlsSession>,
    Vec<GsmtcSessionSummary>,
) {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus;

    let mut summaries = Vec::new();
    let mut candidates = Vec::new();

    if let Ok(sessions) = mgr.GetSessions() {
        for s in sessions {
            let source_app_id = s
                .SourceAppUserModelId()
                .map(|h| h.to_string_lossy())
                .unwrap_or_default();
            let kind = GsmtcPlayerKind::from_source_app_id(&source_app_id);
            let (status, is_playing) = match s.GetPlaybackInfo() {
                Ok(pb) => match pb.PlaybackStatus() {
                    Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing) => {
                        ("Playing".to_string(), true)
                    }
                    Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused) => {
                        ("Paused".to_string(), false)
                    }
                    Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Stopped) => {
                        ("Stopped".to_string(), false)
                    }
                    Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Opened) => {
                        ("Opened".to_string(), false)
                    }
                    Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Closed) => {
                        ("Closed".to_string(), false)
                    }
                    Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Changing) => {
                        ("Changing".to_string(), false)
                    }
                    _ => ("Unknown".to_string(), false),
                },
                Err(_) => ("Unknown".to_string(), false),
            };
            summaries.push(GsmtcSessionSummary {
                source_app_id: source_app_id.clone(),
                player_kind: kind,
                playback_status: status,
                is_playing,
            });
            candidates.push(s);
        }
    }

    let current = mgr.GetCurrentSession().ok();
    let current_source = current
        .as_ref()
        .and_then(|s| s.SourceAppUserModelId().ok())
        .map(|id| id.to_string_lossy());
    let chosen = choose_session_index(&summaries, filter, current_source.as_deref())
        .and_then(|index| candidates.get(index).cloned())
        // A current session can appear just after enumeration.
        .or_else(|| {
            current.filter(|_| {
                current_source
                    .as_ref()
                    .map(|id| {
                        matches_player_filter(GsmtcPlayerKind::from_source_app_id(id), filter)
                    })
                    .unwrap_or(false)
            })
        });
    (chosen, summaries)
}

#[cfg(target_os = "windows")]
fn read_snapshot(
    session: &windows::Media::Control::GlobalSystemMediaTransportControlsSession,
    artwork_cache: &mut ArtworkCache,
) -> Option<GsmtcPlaybackSnapshot> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus;

    let source_app_id = session
        .SourceAppUserModelId()
        .ok()
        .map(|h| h.to_string_lossy())
        .unwrap_or_default();
    let player_kind = GsmtcPlayerKind::from_source_app_id(&source_app_id);

    let (
        playback_status,
        is_playing,
        playback_rate,
        can_play,
        can_pause,
        can_seek,
        can_next,
        can_previous,
    ) = match session.GetPlaybackInfo() {
        Ok(pb) => {
            let (st, playing) = match pb.PlaybackStatus() {
                Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing) => {
                    ("Playing", true)
                }
                Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused) => {
                    ("Paused", false)
                }
                Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Stopped) => {
                    ("Stopped", false)
                }
                Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Opened) => {
                    ("Opened", false)
                }
                Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Closed) => {
                    ("Closed", false)
                }
                Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Changing) => {
                    ("Changing", false)
                }
                _ => ("Unknown", false),
            };
            let rate = pb.PlaybackRate().ok().and_then(|r| r.Value().ok());
            let (cp, cpa, cs, cn, cpr) = pb
                .Controls()
                .map(|c| {
                    (
                        c.IsPlayEnabled().unwrap_or(false),
                        c.IsPauseEnabled().unwrap_or(false),
                        c.IsPlaybackPositionEnabled().unwrap_or(false),
                        c.IsNextEnabled().unwrap_or(false),
                        c.IsPreviousEnabled().unwrap_or(false),
                    )
                })
                .unwrap_or((false, false, false, false, false));
            (st.to_string(), playing, rate, cp, cpa, cs, cn, cpr)
        }
        Err(_) => (
            "Unknown".to_string(),
            false,
            None,
            false,
            false,
            false,
            false,
            false,
        ),
    };

    let (position_secs, duration_secs, timeline_last_updated_unix_secs, timeline_stale) =
        match session.GetTimelineProperties() {
            Ok(tl) => {
                let pos = tl
                    .Position()
                    .map(|d| d.Duration as f64 / TICKS_PER_SECOND)
                    .unwrap_or(0.0)
                    .max(0.0);
                let start = tl
                    .StartTime()
                    .map(|d| d.Duration as f64 / TICKS_PER_SECOND)
                    .unwrap_or(0.0);
                let end = tl
                    .EndTime()
                    .map(|d| d.Duration as f64 / TICKS_PER_SECOND)
                    .unwrap_or(0.0);
                let dur = (end - start).max(0.0);
                let updated = tl.LastUpdatedTime().ok().and_then(|dt| {
                    if dt.UniversalTime <= WIN_FILETIME_UNIX_EPOCH_TICKS {
                        None
                    } else {
                        Some(
                            (dt.UniversalTime - WIN_FILETIME_UNIX_EPOCH_TICKS) as f64
                                / TICKS_PER_SECOND,
                        )
                    }
                });
                let stale = updated
                    .map(|ts| {
                        let now_unix = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| d.as_secs_f64())
                            .unwrap_or(ts);
                        is_playing && (now_unix - ts) > 10.0
                    })
                    .unwrap_or(false);
                (pos, dur, updated, stale)
            }
            Err(_) => (0.0, 0.0, None, false),
        };

    let props = session
        .TryGetMediaPropertiesAsync()
        .and_then(|op| op.join())
        .ok();
    let (title, artist, album, album_artist, track_number, genres, thumb_ref) = match props {
        Some(p) => {
            let genres_vec: Vec<String> = p
                .Genres()
                .map(|list| list.into_iter().map(|h| h.to_string_lossy()).collect())
                .unwrap_or_default();
            (
                p.Title().map(|h| h.to_string_lossy()).unwrap_or_default(),
                p.Artist().map(|h| h.to_string_lossy()).unwrap_or_default(),
                p.AlbumTitle()
                    .map(|h| h.to_string_lossy())
                    .unwrap_or_default(),
                p.AlbumArtist()
                    .map(|h| h.to_string_lossy())
                    .unwrap_or_default(),
                p.TrackNumber().unwrap_or(0),
                genres_vec,
                p.Thumbnail().ok(),
            )
        }
        None => (
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            0,
            Vec::new(),
            None,
        ),
    };

    if title.trim().is_empty() && artist.trim().is_empty() {
        return None;
    }

    let mut snap = GsmtcPlaybackSnapshot {
        source_app_id,
        player_kind,
        player_label: player_kind.display_name().to_string(),
        title,
        artist,
        album,
        album_artist,
        track_number,
        genres,
        playback_status,
        is_playing,
        playback_rate,
        position_secs,
        duration_secs,
        timeline_last_updated_unix_secs,
        timeline_stale,
        can_play,
        can_pause,
        can_seek,
        can_next,
        can_previous,
        artwork_data_url: None,
        session_identity: String::new(),
    };
    let key = snap.track_key();
    snap.session_identity = key.clone();

    if artwork_cache.should_decode(&key, thumb_ref.is_some(), Instant::now()) {
        artwork_cache.url = thumb_ref.and_then(|t| read_thumbnail_data_url(&t));
    }
    snap.artwork_data_url = artwork_cache.url.clone();

    Some(snap)
}

#[cfg(target_os = "windows")]
fn read_thumbnail_data_url(
    thumb: &windows::Storage::Streams::IRandomAccessStreamReference,
) -> Option<String> {
    use windows::Storage::Streams::DataReader;

    let stream = thumb.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()? as usize;
    if size == 0 || size > MAX_ARTWORK_BYTES {
        return None;
    }
    let content_type = stream
        .ContentType()
        .ok()
        .map(|h| h.to_string_lossy())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "image/jpeg".to_string());
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    let loaded = reader.LoadAsync(size as u32).ok()?.join().ok()? as usize;
    if loaded == 0 {
        return None;
    }
    let mut buf = vec![0u8; loaded];
    reader.ReadBytes(&mut buf).ok()?;
    let encoded = BASE64_STANDARD.encode(&buf);
    Some(format!("data:{content_type};base64,{encoded}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn transport_prefers_explicit_action_when_supported() {
        assert_eq!(
            super::play_pause_action(true, true, true),
            super::PlayPauseAction::Pause
        );
        assert_eq!(
            super::play_pause_action(false, true, true),
            super::PlayPauseAction::Play
        );
        assert_eq!(
            super::play_pause_action(true, true, false),
            super::PlayPauseAction::Toggle
        );
        assert_eq!(
            super::play_pause_action(false, false, true),
            super::PlayPauseAction::Toggle
        );
    }

    use super::*;

    fn snap(
        id: &str,
        pos: f64,
        dur: f64,
        playing: bool,
        updated: Option<f64>,
        rate: Option<f64>,
    ) -> GsmtcPlaybackSnapshot {
        GsmtcPlaybackSnapshot {
            source_app_id: "Spotify.exe".to_string(),
            player_kind: GsmtcPlayerKind::Spotify,
            player_label: "Spotify".to_string(),
            title: "Moth To A Flame (with The Weeknd)".to_string(),
            artist: "Swedish House Mafia".to_string(),
            album: "Dawn FM (Alternate World)".to_string(),
            album_artist: "Swedish House Mafia".to_string(),
            track_number: 1,
            genres: Vec::new(),
            playback_status: if playing { "Playing" } else { "Paused" }.to_string(),
            is_playing: playing,
            playback_rate: rate,
            position_secs: pos,
            duration_secs: dur,
            timeline_last_updated_unix_secs: updated,
            timeline_stale: false,
            can_play: true,
            can_pause: true,
            can_seek: true,
            can_next: true,
            can_previous: true,
            artwork_data_url: None,
            session_identity: id.to_string(),
        }
    }

    fn approx(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn static_spotify_gsmtc_anchor_ignored_on_2s_polls() {
        let mut tracker = GsmtcTimelineTracker::new();
        // Initial timeline anchor at 5.0s updated at t=1000.0
        assert_eq!(
            tracker.evaluate(
                &snap("t1", 5.0, 234.0, true, Some(1000.0), Some(1.0)),
                1000.0
            ),
            TimelineSyncDecision::Apply {
                position_secs: 5.0,
                extrapolated: false,
            }
        );
        // 2s refresh poll returns the exact same static (5.0, 1000.0) anchor
        assert_eq!(
            tracker.evaluate(
                &snap("t1", 5.0, 234.0, true, Some(1000.0), Some(1.0)),
                1002.0
            ),
            TimelineSyncDecision::IgnoreStale {
                reason: "unchanged_timeline_anchor",
            }
        );
        // 4s refresh poll still static -> still ignored (no 2s sawtooth rewind!)
        assert_eq!(
            tracker.evaluate(
                &snap("t1", 5.0, 234.0, true, Some(1000.0), Some(1.0)),
                1004.0
            ),
            TimelineSyncDecision::IgnoreStale {
                reason: "unchanged_timeline_anchor",
            }
        );
        // Fresh 5s update arrives at t=1005.0 -> applied cleanly
        assert_eq!(
            tracker.evaluate(
                &snap("t1", 10.0, 234.0, true, Some(1005.0), Some(1.0)),
                1005.0
            ),
            TimelineSyncDecision::Apply {
                position_secs: 10.0,
                extrapolated: false,
            }
        );
    }

    #[test]
    fn mid_track_connect_and_delayed_fresh_reports_extrapolate_using_last_updated_time() {
        let mut tracker = GsmtcTimelineTracker::new();
        // Joining 3.2s after Spotify anchored at (0.0, 1000.0)
        match tracker.evaluate(
            &snap("t1", 0.0, 234.0, true, Some(1000.0), Some(1.0)),
            1003.2,
        ) {
            TimelineSyncDecision::Apply {
                position_secs,
                extrapolated,
            } => {
                assert!(approx(position_secs, 3.2));
                assert!(extrapolated);
            }
            other => panic!("expected extrapolated Apply, got {other:?}"),
        }
        // Delayed fresh report (10.0s anchored at 1010.0, delivered at 1010.4)
        match tracker.evaluate(
            &snap("t1", 10.0, 234.0, true, Some(1010.0), Some(1.0)),
            1010.4,
        ) {
            TimelineSyncDecision::Apply {
                position_secs,
                extrapolated,
            } => {
                assert!(approx(position_secs, 10.4));
                assert!(extrapolated);
            }
            other => panic!("expected extrapolated Apply, got {other:?}"),
        }
        // Non-1.0 playback rate respected when valid
        match tracker.evaluate(
            &snap("t1", 20.0, 234.0, true, Some(1020.0), Some(1.5)),
            1021.0,
        ) {
            TimelineSyncDecision::Apply {
                position_secs,
                extrapolated,
            } => {
                assert!(approx(position_secs, 21.5));
                assert!(extrapolated);
            }
            other => panic!("expected extrapolated Apply, got {other:?}"),
        }
    }

    #[test]
    fn genuine_forward_and_backward_timeline_updates_apply_and_older_rejected() {
        let mut tracker = GsmtcTimelineTracker::new();
        assert!(matches!(
            tracker.evaluate(&snap("t1", 10.0, 234.0, true, Some(1010.0), None), 1010.0),
            TimelineSyncDecision::Apply { position_secs, .. } if approx(position_secs, 10.0)
        ));
        // Genuine forward seek with newer LastUpdatedTime
        assert!(matches!(
            tracker.evaluate(&snap("t1", 45.0, 234.0, true, Some(1011.0), None), 1011.0),
            TimelineSyncDecision::Apply { position_secs, .. } if approx(position_secs, 45.0)
        ));
        // Genuine backward seek / stall with newer LastUpdatedTime
        assert!(matches!(
            tracker.evaluate(&snap("t1", 12.0, 234.0, true, Some(1012.0), None), 1012.0),
            TimelineSyncDecision::Apply { position_secs, .. } if approx(position_secs, 12.0)
        ));
        // Out-of-order older report (timestamp 1010.5 < 1012.0) is rejected
        assert_eq!(
            tracker.evaluate(&snap("t1", 40.0, 234.0, true, Some(1010.5), None), 1012.5),
            TimelineSyncDecision::IgnoreStale {
                reason: "older_timeline_timestamp",
            }
        );
        // Out-of-order older paused state change is rejected too
        assert_eq!(
            tracker.evaluate(&snap("t1", 9.0, 234.0, false, Some(1009.0), None), 1013.0),
            TimelineSyncDecision::IgnoreStale {
                reason: "out_of_order_state_change",
            }
        );
    }

    #[test]
    fn pause_resume_and_paused_scrubbing_work_without_extrapolation() {
        let mut tracker = GsmtcTimelineTracker::new();
        assert!(matches!(
            tracker.evaluate(&snap("t1", 10.0, 234.0, true, Some(1000.0), None), 1000.0),
            TimelineSyncDecision::Apply { position_secs, .. } if approx(position_secs, 10.0)
        ));
        // Pause at t=1004.0 with pos=14.0, updated=1000.0 (no bump) -> must NOT extrapolate
        assert_eq!(
            tracker.evaluate(&snap("t1", 14.0, 234.0, false, Some(1000.0), None), 1004.0),
            TimelineSyncDecision::Apply {
                position_secs: 14.0,
                extrapolated: false,
            }
        );
        // Paused scrubbing to 60.0 with newer timestamp -> applies directly, no extrapolation
        assert_eq!(
            tracker.evaluate(&snap("t1", 60.0, 234.0, false, Some(1008.0), None), 1010.0),
            TimelineSyncDecision::Apply {
                position_secs: 60.0,
                extrapolated: false,
            }
        );
        // Resume at t=1012.0 with updated=1012.0 -> applies cleanly
        assert_eq!(
            tracker.evaluate(&snap("t1", 60.0, 234.0, true, Some(1012.0), None), 1012.0),
            TimelineSyncDecision::Apply {
                position_secs: 60.0,
                extrapolated: false,
            }
        );
    }

    #[test]
    fn missing_timestamp_ignores_duplicate_position_but_tracks_changes() {
        let mut tracker = GsmtcTimelineTracker::new();
        assert_eq!(
            tracker.evaluate(&snap("t1", 8.0, 200.0, true, None, None), 1000.0),
            TimelineSyncDecision::Apply {
                position_secs: 8.0,
                extrapolated: false,
            }
        );
        assert_eq!(
            tracker.evaluate(&snap("t1", 8.0, 200.0, true, None, None), 1002.0),
            TimelineSyncDecision::IgnoreStale {
                reason: "unchanged_position_without_timestamp",
            }
        );
        assert_eq!(
            tracker.evaluate(&snap("t1", 13.0, 200.0, true, None, None), 1005.0),
            TimelineSyncDecision::Apply {
                position_secs: 13.0,
                extrapolated: false,
            }
        );
    }

    #[test]
    fn handles_non_finite_ancient_and_future_skew_timestamps_and_resets_on_track_change() {
        let mut tracker = GsmtcTimelineTracker::new();
        // Ancient timestamp (> 10s old) does NOT extrapolate wildly
        assert_eq!(
            tracker.evaluate(&snap("t1", 10.0, 200.0, true, Some(900.0), None), 1000.0),
            TimelineSyncDecision::Apply {
                position_secs: 10.0,
                extrapolated: false,
            }
        );
        // Tiny negative clock skew (-0.05s) clamps elapsed to 0
        assert_eq!(
            tracker.evaluate(&snap("t1", 12.0, 200.0, true, Some(1000.05), None), 1000.0),
            TimelineSyncDecision::Apply {
                position_secs: 12.0,
                extrapolated: false,
            }
        );
        // Non-finite position clamped to 0
        assert_eq!(
            tracker.evaluate(
                &snap("t2", f64::NAN, 200.0, true, Some(1005.0), None),
                1005.0
            ),
            TimelineSyncDecision::Apply {
                position_secs: 0.0,
                extrapolated: false,
            }
        );
        // Track change resets older-timestamp guard cleanly
        assert_eq!(
            tracker.evaluate(&snap("t3", 2.0, 180.0, true, Some(500.0), None), 500.0),
            TimelineSyncDecision::Apply {
                position_secs: 2.0,
                extrapolated: false,
            }
        );
        // clear() also resets cleanly
        tracker.clear();
        assert_eq!(
            tracker.evaluate(&snap("t3", 0.0, 180.0, true, Some(400.0), None), 400.0),
            TimelineSyncDecision::Apply {
                position_secs: 0.0,
                extrapolated: false,
            }
        );
    }

    #[test]
    fn long_spotify_playback_with_coarse_updates_and_2s_polls_never_regresses() {
        let mut tracker = GsmtcTimelineTracker::new();
        // Simulate 60 s of Spotify Desktop playback updating GSMTC every 5 s,
        // polled by Afterglow's 2 s fallback refresh timer.
        let mut anchor_pos = 0.0;
        let mut anchor_ts = 1000.0;
        let mut clock_pos = 0.0;
        let mut last_clock_pos = 0.0;

        for t_int in 0..=60 {
            let now = 1000.0 + t_int as f64;
            if t_int > 0 && t_int % 5 == 0 {
                anchor_pos = t_int as f64;
                anchor_ts = now;
            }
            if t_int == 0 || t_int % 5 == 0 || t_int % 2 == 0 {
                let s = snap("moth", anchor_pos, 234.0, true, Some(anchor_ts), Some(1.0));
                if let TimelineSyncDecision::Apply { position_secs, .. } = tracker.evaluate(&s, now)
                {
                    clock_pos = position_secs;
                }
            }
            // Monotonic advance between polls
            assert!(
                clock_pos >= last_clock_pos - 1e-9,
                "position regressed at t={t_int}: {clock_pos} < {last_clock_pos}"
            );
            assert!((clock_pos - t_int as f64).abs() < 1e-6);
            last_clock_pos = clock_pos;
            clock_pos += 1.0;
        }

        // Verify Moth To A Flame lyric boundary progression crosses monotonically
        let boundaries = [3.91, 7.64, 10.90, 14.84, 20.92, 31.57, 36.91, 41.53];
        let mut last_idx = 0usize;
        for step in 0..=450 {
            let pos = step as f64 * 0.1;
            let idx = boundaries
                .iter()
                .enumerate()
                .filter(|(_, &b)| b <= pos)
                .map(|(i, _)| i + 1)
                .last()
                .unwrap_or(0);
            assert!(idx >= last_idx);
            last_idx = idx;
        }
    }
}

#[cfg(test)]
mod automatic_session_selection_tests {
    use super::*;

    fn summary(id: &str, kind: GsmtcPlayerKind, playing: bool) -> GsmtcSessionSummary {
        GsmtcSessionSummary {
            source_app_id: id.to_string(),
            player_kind: kind,
            playback_status: if playing { "Playing" } else { "Paused" }.to_string(),
            is_playing: playing,
        }
    }

    #[test]
    fn delayed_session_and_explicit_filter_are_respected() {
        assert_eq!(
            choose_session_index(&[], GsmtcPlayerFilter::Automatic, None),
            None
        );
        let sessions = vec![
            summary("music", GsmtcPlayerKind::AppleMusic, false),
            summary("spotify", GsmtcPlayerKind::Spotify, true),
        ];
        assert_eq!(
            choose_session_index(&sessions, GsmtcPlayerFilter::Automatic, Some("music")),
            Some(1)
        );
        assert_eq!(
            choose_session_index(&sessions, GsmtcPlayerFilter::Spotify, Some("music")),
            Some(1)
        );
        assert_eq!(
            choose_session_index(&sessions, GsmtcPlayerFilter::Music, Some("spotify")),
            Some(0)
        );
        let simultaneous = vec![
            summary("music", GsmtcPlayerKind::AppleMusic, true),
            summary("spotify", GsmtcPlayerKind::Spotify, true),
        ];
        assert_eq!(
            choose_session_index(&simultaneous, GsmtcPlayerFilter::Automatic, Some("spotify")),
            Some(1)
        );
        assert_eq!(
            choose_session_index(
                &simultaneous[0..1],
                GsmtcPlayerFilter::Spotify,
                Some("music")
            ),
            None
        );
    }
}

#[cfg(test)]
mod artwork_retry_tests {
    use super::*;
    #[test]
    fn retry_late_or_failed_artwork_without_redecoding_valid_cache() {
        let t = Instant::now();
        let mut cache = ArtworkCache::default();
        assert!(!cache.should_decode("a", false, t));
        assert!(cache.should_decode("a", true, t));
        assert!(!cache.should_decode("a", true, t + Duration::from_secs(4)));
        assert!(cache.should_decode("a", true, t + ARTWORK_RETRY_DELAY));
        cache.url = Some("valid-a".to_string());
        assert!(!cache.should_decode("a", true, t + Duration::from_secs(20)));
        assert!(cache.should_decode("b", true, t + Duration::from_secs(20)));
        assert!(cache.url.is_none());
    }
}
