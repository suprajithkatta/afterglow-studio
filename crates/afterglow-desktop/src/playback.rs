//! Integrates `GsmtcMonitor` events with `afterglow_core::playback_clock::PlaybackClock`,
//! `afterglow_core::providers::engine::UniversalLyricsEngine`, and cross-window Tauri events.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use afterglow_core::http::HttpRetryClient;
use afterglow_core::matcher::{search_local_library, LyricsSearchQuery};
use afterglow_core::models::{LyricDocument, PlayerChoice};
use afterglow_core::normalizer;
use afterglow_core::providers::cider::ReqwestCiderTransport;
use afterglow_core::providers::engine::{ProviderStackConfig, UniversalLyricsEngine};
use afterglow_core::providers::{ProviderQueryAttempt, RetrievalTrack, UniversalLyricsDiagnostics};
use afterglow_core::sidecar::read_lyrics_folder;
use afterglow_platform_win::{
    GsmtcEvent, GsmtcPlaybackSnapshot, GsmtcPlayerFilter, GsmtcPlayerKind, GsmtcSessionSummary,
    GsmtcTimelineTracker, TimelineSyncDecision,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::watch;

use crate::manual_lyrics::{self, ManualTrackKey};
use crate::state::AppState;

pub const EVENT_PLAYBACK_CHANGED: &str = "afterglow://playback-changed";
pub const EVENT_PLAYBACK_TICK: &str = "afterglow://playback-tick";
pub const EVENT_LYRICS_CHANGED: &str = "afterglow://lyrics-changed";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LivePlaybackStateDto {
    pub seq: u64,
    /// Sequence of the most recent complete metadata snapshot.
    pub metadata_seq: u64,
    pub monitoring_enabled: bool,
    pub has_session: bool,
    pub snapshot: Option<GsmtcPlaybackSnapshot>,
    pub available_sessions: Vec<GsmtcSessionSummary>,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub is_playing: bool,
    pub active_identity: Option<String>,
    pub offset_secs: f64,
    pub error: Option<String>,
}

impl Default for LivePlaybackStateDto {
    fn default() -> Self {
        Self {
            seq: 0,
            metadata_seq: 0,
            monitoring_enabled: false,
            has_session: false,
            snapshot: None,
            available_sessions: Vec::new(),
            position_secs: 0.0,
            duration_secs: 0.0,
            is_playing: false,
            active_identity: None,
            offset_secs: 0.0,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackTickDto {
    pub seq: u64,
    pub metadata_seq: u64,
    pub position_secs: f64,
    pub duration_secs: f64,
}

impl LivePlaybackStateDto {
    /// All complete state changes advance the metadata generation. A clock
    /// packet only updates a frontend which has received that exact generation.
    pub fn advance_metadata(&mut self) {
        self.seq = self.seq.wrapping_add(1);
        self.metadata_seq = self.seq;
    }

    fn advance_clock(&mut self, position_secs: f64, duration_secs: f64) -> PlaybackTickDto {
        self.seq = self.seq.wrapping_add(1);
        self.position_secs = position_secs;
        self.duration_secs = duration_secs;
        PlaybackTickDto {
            seq: self.seq,
            metadata_seq: self.metadata_seq,
            position_secs,
            duration_secs,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsDiagnosticsDto {
    pub attempted_providers: Vec<String>,
    pub winning_provider: Option<String>,
    #[serde(rename = "resolvedISRC")]
    pub resolved_isrc: Option<String>,
    pub isrc_source: String,
    pub from_cache: bool,
    pub cache_status: String,
    pub confidence: Option<f64>,
    pub confidence_summary: Option<String>,
    pub attempts: Vec<ProviderQueryAttempt>,
    pub failure_reason: Option<String>,
    pub notes: Vec<String>,
}

impl From<UniversalLyricsDiagnostics> for LyricsDiagnosticsDto {
    fn from(d: UniversalLyricsDiagnostics) -> Self {
        Self {
            attempted_providers: d.attempted_providers,
            winning_provider: d.winning_provider,
            resolved_isrc: d.resolved_isrc,
            isrc_source: d.isrc_source,
            from_cache: d.from_cache,
            cache_status: d.cache_status,
            confidence: d.confidence,
            confidence_summary: d.confidence_summary,
            attempts: d.attempts,
            failure_reason: d.failure_reason,
            notes: d.notes,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsStateDto {
    /// One of: "idle" | "loading" | "found" | "instrumental" | "not_found" | "error"
    pub status: String,
    pub track_identity: Option<String>,
    pub document: Option<LyricDocument>,
    pub instrumental: bool,
    pub diagnostics: Option<LyricsDiagnosticsDto>,
    pub error: Option<String>,
}

impl Default for LyricsStateDto {
    fn default() -> Self {
        Self {
            status: "idle".to_string(),
            track_identity: None,
            document: None,
            instrumental: false,
            diagnostics: None,
            error: None,
        }
    }
}

pub struct PlaybackCoordinator {
    app: Mutex<Option<AppHandle>>,
    pub live: Mutex<LivePlaybackStateDto>,
    pub lyrics: Mutex<LyricsStateDto>,
    timeline_tracker: Mutex<GsmtcTimelineTracker>,
    cancel_tx: Mutex<Option<watch::Sender<bool>>>,
    lookup_seq: Mutex<u64>,
    ticker_started: Mutex<bool>,
}

impl Default for PlaybackCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl PlaybackCoordinator {
    pub fn new() -> Self {
        Self {
            app: Mutex::new(None),
            live: Mutex::new(LivePlaybackStateDto::default()),
            lyrics: Mutex::new(LyricsStateDto::default()),
            timeline_tracker: Mutex::new(GsmtcTimelineTracker::new()),
            cancel_tx: Mutex::new(None),
            lookup_seq: Mutex::new(0),
            ticker_started: Mutex::new(false),
        }
    }

    pub fn attach_app(&self, app: AppHandle) {
        if let Ok(mut g) = self.app.lock() {
            *g = Some(app.clone());
        }
        let mut started = self
            .ticker_started
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if !*started {
            *started = true;
            thread::Builder::new()
                .name("afterglow-clock-ticker".to_string())
                .spawn(move || clock_ticker_main(app))
                .ok();
        }
    }

    pub fn snapshot_live(&self) -> LivePlaybackStateDto {
        self.live.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn snapshot_lyrics(&self) -> LyricsStateDto {
        self.lyrics
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn player_filter_from_choice(choice: PlayerChoice) -> GsmtcPlayerFilter {
        match choice {
            PlayerChoice::Automatic => GsmtcPlayerFilter::Automatic,
            PlayerChoice::Spotify => GsmtcPlayerFilter::Spotify,
            PlayerChoice::Music => GsmtcPlayerFilter::Music,
        }
    }

    pub fn handle_gsmtc_event(&self, app: Option<&AppHandle>, event: GsmtcEvent) {
        let Some(handle) = app
            .cloned()
            .or_else(|| self.app.lock().ok().and_then(|g| g.clone()))
        else {
            return;
        };
        let Some(state) = handle.try_state::<AppState>() else {
            return;
        };

        if state.is_offline_window_qa() {
            return;
        }
        match event {
            GsmtcEvent::MonitoringChanged { enabled } => {
                let dto = {
                    let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
                    live.monitoring_enabled = enabled;
                    if enabled {
                        live.error = None;
                    }
                    live.advance_metadata();
                    live.clone()
                };
                state.log_info(
                    "gsmtc",
                    if enabled {
                        "GSMTC monitoring enabled"
                    } else {
                        "GSMTC monitoring disabled"
                    },
                );
                let _ = handle.emit(EVENT_PLAYBACK_CHANGED, dto);
            }
            GsmtcEvent::Error { message: _ } => {
                let dto = {
                    let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
                    live.error = Some("Windows media session error".into());
                    live.advance_metadata();
                    live.clone()
                };
                state.log_warn("gsmtc", "Windows media session error");
                let _ = handle.emit(EVENT_PLAYBACK_CHANGED, dto);
            }
            GsmtcEvent::Snapshot {
                snapshot,
                available_sessions,
            } => {
                let uptime = state.uptime_secs();
                let now_unix_secs = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs_f64())
                    .unwrap_or(0.0);
                let mut sync_log: Option<String> = None;
                let (track_changed, new_identity, dto) = {
                    let mut live_guard = self.live.lock().unwrap_or_else(|e| e.into_inner());
                    let prev_identity = live_guard.active_identity.clone();
                    let monitoring_enabled = live_guard.monitoring_enabled;
                    let next_seq = live_guard.seq.wrapping_add(1);

                    let mut clock = state
                        .playback_clock
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    let mut tracker = self
                        .timeline_tracker
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    let next_dto = if let Some(snap) = snapshot {
                        let track_id = snap.session_identity.clone();
                        let offset = {
                            let settings = state.settings.lock().unwrap_or_else(|e| e.into_inner());
                            let norm_key = track_norm_key(&snap);
                            settings
                                .per_track_offsets
                                .get(&norm_key)
                                .copied()
                                .unwrap_or(0.0)
                        };
                        let clock_before = clock.position(uptime, 0.0, 0.0);
                        let decision = tracker.evaluate(&snap, now_unix_secs);
                        let (action_label, reconciled_pos) = match decision {
                            TimelineSyncDecision::Apply {
                                position_secs,
                                extrapolated,
                            } => {
                                clock.sync(
                                    position_secs,
                                    snap.duration_secs,
                                    snap.is_playing,
                                    uptime,
                                    &track_id,
                                );
                                (
                                    if extrapolated {
                                        "apply_extrap"
                                    } else {
                                        "apply"
                                    },
                                    position_secs,
                                )
                            }
                            TimelineSyncDecision::IgnoreStale { reason } => (reason, f64::NAN),
                        };
                        let clock_after = clock.position(uptime, 0.0, 0.0);
                        let drift = if reconciled_pos.is_finite() {
                            reconciled_pos - clock_before
                        } else {
                            0.0
                        };
                        let updated_label = snap
                            .timeline_last_updated_unix_secs
                            .map(|t| format!("{t:.3}"))
                            .unwrap_or_else(|| "none".to_string());
                        let rec_label = if reconciled_pos.is_finite() {
                            format!("{reconciled_pos:.3}")
                        } else {
                            "skip".to_string()
                        };
                        sync_log = Some(format!(
                            "seq={next_seq} up={uptime:.3} raw={:.3} upd={updated_label} rec={rec_label} clk={clock_before:.3}->{clock_after:.3} drift={drift:+.3} play={} act={action_label}",
                            snap.position_secs, snap.is_playing
                        ));
                        let pos = clock.position(uptime, offset, 0.0);
                        let dur = clock.duration();
                        let playing = clock.is_playing();
                        LivePlaybackStateDto {
                            seq: next_seq,
                            metadata_seq: next_seq,
                            monitoring_enabled,
                            has_session: true,
                            snapshot: Some(snap),
                            available_sessions,
                            position_secs: pos,
                            duration_secs: dur,
                            is_playing: playing,
                            active_identity: Some(track_id),
                            offset_secs: offset,
                            error: None,
                        }
                    } else {
                        tracker.clear();
                        clock.reset(None, 0.0, 0.0, false, uptime);
                        LivePlaybackStateDto {
                            seq: next_seq,
                            metadata_seq: next_seq,
                            monitoring_enabled,
                            has_session: false,
                            snapshot: None,
                            available_sessions,
                            position_secs: 0.0,
                            duration_secs: 0.0,
                            is_playing: false,
                            active_identity: None,
                            offset_secs: 0.0,
                            error: None,
                        }
                    };

                    let changed = prev_identity != next_dto.active_identity;
                    let next_id = next_dto.active_identity.clone();
                    *live_guard = next_dto.clone();
                    (changed, next_id, next_dto)
                };

                if let Some(msg) = sync_log {
                    state.log_info("sync", msg);
                }
                let _ = handle.emit(EVENT_PLAYBACK_CHANGED, dto.clone());

                if track_changed {
                    if let Some(snap) = dto.snapshot {
                        state.log_info(
                            "gsmtc",
                            format!("Detected a new media track (playing: {})", snap.is_playing),
                        );
                        self.trigger_lyrics_lookup(&handle, snap, false);
                    } else if new_identity.is_none() {
                        // A new track may already have arrived while the idle event was queued.
                        let live = self.live.lock().unwrap_or_else(|e| e.into_inner());
                        if live.active_identity.is_none() {
                            let mut generation =
                                self.lookup_seq.lock().unwrap_or_else(|e| e.into_inner());
                            self.cancel_in_flight();
                            *generation = generation.wrapping_add(1);
                            let idle = LyricsStateDto::default();
                            *self.lyrics.lock().unwrap_or_else(|e| e.into_inner()) = idle.clone();
                            let _ = handle.emit(EVENT_LYRICS_CHANGED, idle);
                        }
                    }
                }
            }
        }
    }

    pub fn cancel_in_flight(&self) {
        if let Some(tx) = self
            .cancel_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = tx.send(true);
        }
    }

    /// Parse and commit user-entered lyrics for the exact track captured by the editor.
    /// Parsing is done before taking the playback lock; check the track again before
    /// durable persistence so a slow edit cannot replace a different playing song.
    pub fn save_edited_lyrics(
        &self,
        handle: &AppHandle,
        state: &AppState,
        track_identity: Option<String>,
        title: String,
        artist: String,
        text: String,
    ) -> Result<LyricsStateDto, String> {
        let identity = track_identity
            .ok_or_else(|| "Connect a live track before saving edited lyrics.".to_string())?;
        let initial = self.snapshot_live();
        if initial.active_identity.as_deref() != Some(identity.as_str()) {
            return Err(
                "The playing track changed. Reopen the editor for the current track.".into(),
            );
        }
        let snap = initial
            .snapshot
            .ok_or_else(|| "Connect a live track before saving edited lyrics.".to_string())?;
        let title = if title.trim().is_empty() {
            snap.title.as_str()
        } else {
            title.trim()
        };
        let artist = if artist.trim().is_empty() {
            snap.artist.as_str()
        } else {
            artist.trim()
        };
        if title.len() > 1024 || artist.len() > 1024 {
            return Err("Title or artist is too long.".into());
        }
        let metadata = afterglow_core::parsers::ParseMetadata {
            title,
            artist,
            source_name: "Edited LRC",
            album: Some(snap.album.as_str()),
            duration: Some(snap.duration_secs),
            track_identifier: Some(identity.as_str()),
            isrc: None,
        };
        let document = manual_lyrics::parse_edited(&text, &metadata)?;
        let key = ManualTrackKey::from_snapshot(&snap);

        let live = self.live.lock().unwrap_or_else(|e| e.into_inner());
        if live.active_identity.as_deref() != Some(identity.as_str())
            || live.snapshot.as_ref().map(ManualTrackKey::from_snapshot) != Some(key.clone())
        {
            return Err(
                "The playing track changed. Reopen the editor for the current track.".into(),
            );
        }
        let mut generation = self.lookup_seq.lock().unwrap_or_else(|e| e.into_inner());
        // No state or cache is altered if durable storage fails.
        manual_lyrics::persist(&state.data_dir, key, &text, &document)?;
        self.cancel_in_flight();
        *generation = generation.wrapping_add(1);
        let dto = manual_lyrics_dto(identity, document);
        *self.lyrics.lock().unwrap_or_else(|e| e.into_inner()) = dto.clone();
        let _ = handle.emit(EVENT_LYRICS_CHANGED, dto.clone());
        Ok(dto)
    }

    pub fn trigger_lyrics_lookup(
        &self,
        handle: &AppHandle,
        snap: GsmtcPlaybackSnapshot,
        bypass_cache: bool,
    ) {
        let Some(state) = handle.try_state::<AppState>() else {
            return;
        };
        if state.is_offline_window_qa() {
            return;
        }

        // The active track and lookup generation are one commit boundary.
        // A stale lookup must never overwrite a saved edit or a newer song.
        let track_identity = snap.session_identity.clone();
        let key = ManualTrackKey::from_snapshot(&snap);
        let seq = {
            let live = self.live.lock().unwrap_or_else(|e| e.into_inner());
            if live.active_identity.as_deref() != Some(track_identity.as_str()) {
                return;
            }
            let mut generation = self.lookup_seq.lock().unwrap_or_else(|e| e.into_inner());
            self.cancel_in_flight();
            *generation = generation.wrapping_add(1);
            *generation
        };

        // No playback/generation locks during filesystem reads. A per-track
        // hashed directory limits the scan to this song's manual revisions.
        let manual = manual_lyrics::lookup(&state.data_dir, &key);
        let live = self.live.lock().unwrap_or_else(|e| e.into_inner());
        let generation = self.lookup_seq.lock().unwrap_or_else(|e| e.into_inner());
        if *generation != seq
            || live.active_identity.as_deref() != Some(track_identity.as_str())
            || live.snapshot.as_ref().map(ManualTrackKey::from_snapshot) != Some(key)
        {
            return;
        }

        // Manual edits are independent of the provider cache and take priority
        // even on Retry/bypass-cache, matching the native local-library behavior.
        if let Some(doc) = manual {
            let dto = manual_lyrics_dto(track_identity, doc);
            *self.lyrics.lock().unwrap_or_else(|e| e.into_inner()) = dto.clone();
            let _ = handle.emit(EVENT_LYRICS_CHANGED, dto);
            return;
        }

        let (cancel_tx, cancel_rx) = watch::channel(false);
        *self.cancel_tx.lock().unwrap_or_else(|e| e.into_inner()) = Some(cancel_tx);
        let loading = LyricsStateDto {
            status: "loading".to_string(),
            track_identity: Some(track_identity.clone()),
            document: None,
            instrumental: false,
            diagnostics: None,
            error: None,
        };
        *self.lyrics.lock().unwrap_or_else(|e| e.into_inner()) = loading.clone();
        let _ = handle.emit(EVENT_LYRICS_CHANGED, loading);
        drop(generation);
        drop(live);

        let settings = state
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let cache = Arc::clone(&state.cache);
        let health = Arc::clone(&state.health);
        let rate_limiter = Arc::clone(&state.rate_limiter);
        let runtime = Arc::clone(&state.runtime);
        let handle_clone = handle.clone();

        runtime.spawn(async move {
            let retrieval_track = RetrievalTrack {
                player: match snap.player_kind {
                    GsmtcPlayerKind::Spotify => PlayerChoice::Spotify,
                    GsmtcPlayerKind::AppleMusic => PlayerChoice::Music,
                    GsmtcPlayerKind::Other => PlayerChoice::Automatic,
                },
                title: snap.title.clone(),
                artist: snap.artist.clone(),
                album: snap.album.clone(),
                duration: snap.duration_secs,
                track_identifier: Some(snap.session_identity.clone()),
                isrc: None,
                track_genre: snap.genres.first().cloned(),
            };

            // Local folder / sidecar discovery (blocking I/O runs cleanly on spawn_blocking).
            // Persisted preferences may predate folder validation or have been
            // manually edited. Apply the same device-namespace and absolute
            // path checks before touching the filesystem. Do not rewrite them.
            let local_candidate = if let Some(folder) = settings
                .lyric_folder_path
                .as_deref()
                .and_then(checked_local_lyrics_folder)
                .map(Path::to_path_buf)
            {
                let title = snap.title.clone();
                let artist = snap.artist.clone();
                let album = snap.album.clone();
                let dur = snap.duration_secs;
                tokio::task::spawn_blocking(move || {
                    let docs = read_lyrics_folder(&folder);
                    if docs.is_empty() {
                        return None;
                    }
                    let q = LyricsSearchQuery {
                        title,
                        artist,
                        album,
                        duration: if dur > 0.0 { Some(dur) } else { None },
                        isrc: None,
                    };
                    search_local_library(&q, &docs)
                        .into_iter()
                        .next()
                        .map(|m| m.document)
                })
                .await
                .ok()
                .flatten()
            } else {
                None
            };

            let (http_res, cider_res) = (HttpRetryClient::new(), ReqwestCiderTransport::new());
            let (http_client, cider_transport) = match (http_res, cider_res) {
                (Ok(h), Ok(c)) => (Arc::new(h), Arc::new(c)),
                (Err(_), _) | (_, Err(_)) => {
                    emit_lyrics_if_current(
                        &handle_clone,
                        seq,
                        LyricsStateDto {
                            status: "error".to_string(),
                            track_identity: Some(track_identity),
                            document: None,
                            instrumental: false,
                            diagnostics: None,
                            error: Some("HTTP client initialization failed".into()),
                        },
                    );
                    return;
                }
            };

            let config = ProviderStackConfig {
                lrclib_enabled: settings.lrclib_enabled,
                lyrics_ovh_enabled: settings.lyrics_ovh_enabled,
                musixmatch_api_key: afterglow_platform_win::read_credential(
                    afterglow_platform_win::CredentialAccount::MusixmatchApiKey,
                )
                .unwrap_or_default(),
                cider_app_token: afterglow_platform_win::read_credential(
                    afterglow_platform_win::CredentialAccount::CiderAppToken,
                )
                .unwrap_or_default(),
                enrich_isrc: settings.isrc_enrichment_enabled,
                offline_only: settings.offline_only_mode,
                bypass_cache,
            };

            let engine = UniversalLyricsEngine::with_standard_providers(
                &config,
                cache,
                health,
                http_client,
                cider_transport,
                rate_limiter,
            );

            let result = engine
                .resolve(&retrieval_track, local_candidate, Some(&cancel_rx))
                .await;

            if *cancel_rx.borrow() {
                return;
            }

            let status = if result.document.is_some() {
                "found"
            } else if result.instrumental {
                "instrumental"
            } else {
                "not_found"
            };

            let next_dto = LyricsStateDto {
                status: status.to_string(),
                track_identity: Some(track_identity),
                document: result.document,
                instrumental: result.instrumental,
                diagnostics: Some(LyricsDiagnosticsDto::from(result.diagnostics)),
                error: None,
            };

            if let Some(st) = handle_clone.try_state::<AppState>() {
                st.log_info(
                    "lyrics",
                    format!("Lyrics lookup finished — status: {}", next_dto.status),
                );
            }
            emit_lyrics_if_current(&handle_clone, seq, next_dto);
        });
    }
}

fn checked_local_lyrics_folder(folder: &str) -> Option<&Path> {
    let folder = folder.trim().trim_matches('"').trim();
    if folder.is_empty() || folder.len() > 4096 || crate::commands::is_device_namespace_path(folder)
    {
        return None;
    }
    let path = Path::new(folder);
    path.is_absolute().then_some(path)
}

fn manual_lyrics_dto(identity: String, mut document: LyricDocument) -> LyricsStateDto {
    document.track_identifier = Some(identity.clone());
    LyricsStateDto {
        status: "found".into(),
        track_identity: Some(identity),
        document: Some(document),
        instrumental: false,
        diagnostics: None,
        error: None,
    }
}

fn emit_lyrics_if_current(handle: &AppHandle, seq: u64, dto: LyricsStateDto) {
    let Some(st) = handle.try_state::<AppState>() else {
        return;
    };
    let live = st.playback.live.lock().unwrap_or_else(|e| e.into_inner());
    let generation = st
        .playback
        .lookup_seq
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if *generation != seq || live.active_identity != dto.track_identity {
        return;
    }
    *st.playback.lyrics.lock().unwrap_or_else(|e| e.into_inner()) = dto.clone();
    let _ = handle.emit(EVENT_LYRICS_CHANGED, dto);
}

pub fn track_norm_key(snap: &GsmtcPlaybackSnapshot) -> String {
    normalizer::identity_key(&snap.artist, &snap.title)
}

/// Lightweight monotonic position broadcaster:
/// sleeps quietly when paused / idle, ticks at ~30 Hz ONLY while a real GSMTC session is playing.
fn clock_ticker_main(handle: AppHandle) {
    loop {
        let Some(state) = handle.try_state::<AppState>() else {
            break;
        };
        let should_tick = {
            let live = state
                .playback
                .live
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            live.has_session && live.is_playing
        };
        if !should_tick {
            thread::sleep(Duration::from_millis(120));
            continue;
        }
        let uptime = state.uptime_secs();
        let dto = {
            let mut live = state
                .playback
                .live
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let clock = state
                .playback_clock
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if live.has_session && live.is_playing {
                let position_secs = clock.position(uptime, live.offset_secs, 0.0);
                Some(live.advance_clock(position_secs, clock.duration()))
            } else {
                None
            }
        };
        if let Some(payload) = dto {
            let _ = handle.emit(EVENT_PLAYBACK_TICK, payload);
        }
        thread::sleep(Duration::from_millis(33));
    }
}

#[cfg(test)]
mod clock_tick_tests {
    use super::*;

    #[test]
    fn clock_packets_are_small_and_keep_metadata_generation() {
        let mut live = LivePlaybackStateDto::default();
        live.advance_metadata();
        let metadata_seq = live.metadata_seq;
        let tick = live.advance_clock(12.25, 90.0);
        assert_eq!(tick.metadata_seq, metadata_seq);
        assert_eq!(tick.seq, live.seq);
        assert_eq!(live.position_secs, 12.25);
        assert_eq!(live.duration_secs, 90.0);
        let json = serde_json::to_value(tick).expect("serialize tick");
        assert_eq!(
            json,
            serde_json::json!({
                "seq": tick.seq,
                "metadataSeq": metadata_seq,
                "positionSecs": 12.25,
                "durationSecs": 90.0
            })
        );
        assert!(serde_json::to_string(&tick).unwrap().len() < 128);
        // Full snapshots after metadata or track changes get a new generation.
        live.advance_metadata();
        assert!(live.metadata_seq > metadata_seq);
        let next = live.advance_clock(0.5, 30.0);
        assert_eq!(next.metadata_seq, live.metadata_seq);
        assert!(next.seq > live.metadata_seq);
    }
}

#[cfg(test)]
mod lyrics_folder_security_tests {
    use super::*;

    #[test]
    fn rejects_legacy_unsafe_folder_paths_without_io() {
        for unsafe_path in [
            "",
            "relative/lyrics",
            r"\\.\PhysicalDrive0",
            r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy1",
            r#"  "  //?/GLOBALROOT/Device/HarddiskVolumeShadowCopy1" "#,
        ] {
            assert!(checked_local_lyrics_folder(unsafe_path).is_none());
        }
        assert!(checked_local_lyrics_folder(&"x".repeat(4097)).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn preserves_ordinary_absolute_local_and_unc_folders() {
        assert_eq!(
            checked_local_lyrics_folder(r"C:\Lyrics"),
            Some(Path::new(r"C:\Lyrics"))
        );
        assert_eq!(
            checked_local_lyrics_folder(r"\\server\share\Lyrics"),
            Some(Path::new(r"\\server\share\Lyrics"))
        );
    }
}
