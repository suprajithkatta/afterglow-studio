use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use afterglow_core::animation::{PreviewClock, PreviewLyricsEngine};
use afterglow_core::audio_fft::AudioAnalysisFrame;
use afterglow_core::cache::UniversalLyricsCache;
use afterglow_core::circuit_breaker::ProviderHealthTracker;
use afterglow_core::http::HttpRetryClient;
use afterglow_core::models::LyricDocument;
use afterglow_core::playback_clock::PlaybackClock;
use afterglow_core::providers::cider::ReqwestCiderTransport;
use afterglow_core::providers::engine::{
    open_shared_cache_with_migration, ProviderStackConfig, UniversalLyricsEngine,
};
use afterglow_core::rate_limiter::ProviderRateLimiter;
use afterglow_core::settings::{PersistedState, ResolvedSettings};
use afterglow_platform_win::{
    app_data_dir, legacy_lrclib_cache_path, lyrics_cache_file_path, read_credential,
    set_keep_display_awake, settings_file_path, write_file_atomic, CredentialAccount, GsmtcMonitor,
};
use serde::{Deserialize, Serialize};
use tokio::runtime::Runtime;

use crate::audio::AudioCoordinator;
use crate::playback::PlaybackCoordinator;
use crate::windows::WindowCoordinator;

const MAX_LOG_ENTRIES: usize = 250;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewPlaybackState {
    pub playing: bool,
    pub position_secs: f64,
}

impl Default for PreviewPlaybackState {
    fn default() -> Self {
        Self {
            playing: false,
            position_secs: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub timestamp_ms: u64,
    pub level: String,
    pub target: String,
    pub message: String,
}

#[derive(Default)]
pub struct DiagnosticsLog {
    entries: Vec<LogEntry>,
}

impl DiagnosticsLog {
    pub fn record(&mut self, level: &str, target: &str, message: impl Into<String>) {
        let timestamp_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        if self.entries.len() >= MAX_LOG_ENTRIES {
            self.entries.remove(0);
        }
        self.entries.push(LogEntry {
            timestamp_ms,
            level: level.to_string(),
            target: target.to_string(),
            message: message.into(),
        });
    }

    pub fn entries(&self) -> Vec<LogEntry> {
        self.entries.clone()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

pub struct AppState {
    pub start_instant: Instant,
    offline_window_qa: bool,
    pub data_dir: PathBuf,
    pub updater: Arc<crate::updater::UpdateCoordinator>,
    shutdown_started: std::sync::atomic::AtomicBool,
    pub settings_path: PathBuf,
    pub cache_path: PathBuf,
    pub settings: Mutex<ResolvedSettings>,
    pub settings_loaded_from_disk: bool,
    pub settings_load_error: Option<String>,
    pub cache: Arc<UniversalLyricsCache>,
    pub health: Arc<ProviderHealthTracker>,
    pub rate_limiter: Arc<ProviderRateLimiter>,
    pub runtime: Arc<Runtime>,
    pub lyrics_engine: Mutex<Option<UniversalLyricsEngine>>,
    pub lyrics_engine_error: Option<String>,
    pub playback_clock: Mutex<PlaybackClock>,
    pub preview_state: Mutex<PreviewClock>,
    pub sample_document: LyricDocument,
    pub audio_frame: Mutex<AudioAnalysisFrame>,
    pub windows: WindowCoordinator,
    pub playback: Arc<PlaybackCoordinator>,
    pub audio: Arc<AudioCoordinator>,
    pub gsmtc: GsmtcMonitor,
    player_monitoring_requested: Mutex<bool>,
    player_monitoring_preference_path: Option<PathBuf>,
    pub tray_active: Mutex<bool>,
    pub log: Mutex<DiagnosticsLog>,
}

impl AppState {
    pub fn initialize(offline_window_qa: bool) -> Self {
        let start_instant = Instant::now();
        // Explicit native window QA never reads or modifies user settings,
        // lyrics revisions, provider cache, or a legacy migration source.
        // Failure to reserve an isolated directory must fail QA closed.
        let (data_dir, settings_path, cache_path) = if offline_window_qa {
            let dir = reserve_offline_qa_data_dir().expect("could not reserve isolated QA data");
            let settings = dir.join("settings.json");
            let cache = dir.join("universal_lyrics_cache_v3.json");
            (dir, settings, cache)
        } else {
            (
                app_data_dir(),
                settings_file_path(),
                lyrics_cache_file_path(),
            )
        };
        // Independent from visual settings: an older/stale Studio save cannot
        // accidentally re-enable monitoring after an explicit disconnect.
        let player_monitoring_preference_path =
            (!offline_window_qa).then(|| data_dir.join("player-monitoring-enabled"));
        let player_monitoring_requested = player_monitoring_preference_path
            .as_ref()
            .map(|path| load_player_monitoring_preference(path))
            .unwrap_or(false);
        let mut log = DiagnosticsLog::default();
        log.record("info", "startup", "Initializing Afterglow Studio host");

        let (settings, loaded_from_disk, load_error) = load_settings(&settings_path);
        match (&loaded_from_disk, &load_error) {
            (true, None) => log.record("info", "settings", "Loaded persisted settings"),
            (false, None) => log.record(
                "info",
                "settings",
                "No persisted settings file found; starting in Match Artwork theme",
            ),
            (_, Some(_)) => log.record(
                "warn",
                "settings",
                "Failed to load settings; using defaults",
            ),
        }

        let cache = if offline_window_qa {
            Arc::new(UniversalLyricsCache::new(&cache_path))
        } else {
            open_shared_cache_with_migration(&cache_path, legacy_lrclib_cache_path())
        };
        let cache_stats = cache.stats();
        log.record(
            "info",
            "cache",
            format!(
                "UniversalLyricsCache v3 ready ({} entries, {} ISRC mappings)",
                cache_stats.entry_count, cache_stats.isrc_count
            ),
        );

        let health = Arc::new(ProviderHealthTracker::new());
        let rate_limiter = Arc::new(ProviderRateLimiter::new());
        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .thread_name("afterglow-async")
                .build()
                .expect("failed to initialize async runtime"),
        );

        // Native fullscreen QA exercises sample lyrics only. It must not read
        // real provider credentials or initialize external provider transports.
        let transports =
            (!offline_window_qa).then(|| (HttpRetryClient::new(), ReqwestCiderTransport::new()));
        let (lyrics_engine, engine_error) = match transports {
            Some((Ok(http_client), Ok(cider_transport))) => {
                let musixmatch_api_key =
                    read_credential(CredentialAccount::MusixmatchApiKey).unwrap_or_default();
                let cider_app_token =
                    read_credential(CredentialAccount::CiderAppToken).unwrap_or_default();
                log.record(
                    "info",
                    "credentials",
                    format!(
                        "Windows Credential Manager loaded (musixmatch configured: {}, cider configured: {})",
                        !musixmatch_api_key.is_empty(),
                        !cider_app_token.is_empty()
                    ),
                );
                let config = ProviderStackConfig {
                    lrclib_enabled: settings.lrclib_enabled,
                    lyrics_ovh_enabled: settings.lyrics_ovh_enabled,
                    musixmatch_api_key,
                    cider_app_token,
                    enrich_isrc: settings.isrc_enrichment_enabled,
                    offline_only: settings.offline_only_mode,
                    bypass_cache: false,
                };
                let engine = UniversalLyricsEngine::with_standard_providers(
                    &config,
                    Arc::clone(&cache),
                    Arc::clone(&health),
                    Arc::new(http_client),
                    Arc::new(cider_transport),
                    Arc::clone(&rate_limiter),
                );
                log.record(
                        "info",
                        "providers",
                        "UniversalLyricsEngine wired (cider, lrclib, musixmatch, lyrics.ovh + musicbrainz ISRC enricher)",
                    );
                (Some(engine), None)
            }
            Some((Err(_), _)) | Some((_, Err(_))) => {
                let msg = "HTTP client initialization failed".to_string();
                log.record("error", "providers", msg.clone());
                (None, Some(msg))
            }
            None => {
                log.record(
                    "info",
                    "providers",
                    "Offline fullscreen QA: providers disabled",
                );
                (None, None)
            }
        };

        let sample_document = PreviewLyricsEngine::sample_document();
        let mut clock = PlaybackClock::new_at(0.0);
        clock.reset(None, 0.0, 0.0, false, 0.0);

        let playback = Arc::new(PlaybackCoordinator::new());
        let playback_cb = Arc::clone(&playback);
        let initial_filter =
            PlaybackCoordinator::player_filter_from_choice(settings.selected_player);
        let gsmtc = GsmtcMonitor::start(initial_filter, move |ev| {
            playback_cb.handle_gsmtc_event(None, ev);
        });
        let audio = Arc::new(AudioCoordinator::new());
        if settings.keep_awake {
            let ok = set_keep_display_awake(true);
            log.record(
                "info",
                "power",
                format!("Applied persisted keep-awake state (success: {ok})"),
            );
        }

        log.record(
            "info",
            "shell",
            "Stage 9 host initialized (GSMTC + WASAPI + Credential Manager + Keep-Awake + Tray ready)",
        );

        let updater = crate::updater::UpdateCoordinator::new(&data_dir, offline_window_qa);
        Self {
            start_instant,
            offline_window_qa,
            data_dir,
            updater,
            shutdown_started: std::sync::atomic::AtomicBool::new(false),
            settings_path,
            cache_path,
            settings: Mutex::new(settings),
            settings_loaded_from_disk: loaded_from_disk,
            settings_load_error: load_error,
            cache,
            health,
            rate_limiter,
            runtime,
            lyrics_engine: Mutex::new(lyrics_engine),
            lyrics_engine_error: engine_error,
            playback_clock: Mutex::new(clock),
            preview_state: Mutex::new(PreviewClock::default()),
            sample_document,
            audio_frame: Mutex::new(AudioAnalysisFrame::silent()),
            windows: WindowCoordinator::new(),
            playback,
            audio,
            gsmtc,
            player_monitoring_requested: Mutex::new(player_monitoring_requested),
            player_monitoring_preference_path,
            tray_active: Mutex::new(false),
            log: Mutex::new(log),
        }
    }

    /// Shared, idempotent cleanup for normal exit and the verified NSIS
    /// updater's on_before_exit hook (which otherwise bypasses RunEvent).
    pub(crate) fn shutdown_for_exit(&self, handle: &tauri::AppHandle) {
        if self
            .shutdown_started
            .swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            return;
        }
        self.updater.stop();
        crate::tray::stop_menu_refresh(handle);
        set_keep_display_awake(false);
        self.audio.shutdown();
        self.playback.cancel_in_flight();
        self.gsmtc.disconnect();
        self.windows.close_all_child_windows(handle);
        self.log_info("lifecycle", "Afterglow Studio shutting down cleanly");
    }

    /// Invoke after PlaybackCoordinator is attached to the AppHandle. The
    /// worker's first snapshot can then be applied even during Studio boot.
    pub fn start_player_monitoring(&self) {
        if self.is_offline_window_qa() {
            return;
        }
        let requested = self
            .player_monitoring_requested
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if *requested {
            self.gsmtc.connect();
        }
    }

    pub fn is_offline_window_qa(&self) -> bool {
        self.offline_window_qa
    }

    pub fn player_monitoring_requested(&self) -> bool {
        *self
            .player_monitoring_requested
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    /// The tray and frontend share a single persisted intent, not a lagging
    /// GSMTC snapshot. Queue changes under this lock to preserve their order.
    pub fn toggle_player_monitoring(&self) -> Result<bool, String> {
        if self.is_offline_window_qa() {
            return Err("Player monitoring is disabled in offline window QA.".into());
        }
        let mut requested = self
            .player_monitoring_requested
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let next = !*requested;
        if let Some(path) = &self.player_monitoring_preference_path {
            write_file_atomic(path, if next { "true" } else { "false" })
                .map_err(|err| format!("Could not save player monitoring preference: {err}"))?;
        }
        *requested = next;
        if next {
            self.gsmtc.connect();
        } else {
            self.gsmtc.disconnect();
        }
        Ok(next)
    }

    pub fn set_tray_active(&self, active: bool) {
        *self.tray_active.lock().unwrap_or_else(|e| e.into_inner()) = active;
    }

    pub fn is_tray_active(&self) -> bool {
        *self.tray_active.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn rebuild_lyrics_engine(&self, resolved: &ResolvedSettings) {
        if self.is_offline_window_qa() {
            return;
        }
        if let (Ok(http_client), Ok(cider_transport)) =
            (HttpRetryClient::new(), ReqwestCiderTransport::new())
        {
            let musixmatch_api_key =
                read_credential(CredentialAccount::MusixmatchApiKey).unwrap_or_default();
            let cider_app_token =
                read_credential(CredentialAccount::CiderAppToken).unwrap_or_default();
            let config = ProviderStackConfig {
                lrclib_enabled: resolved.lrclib_enabled,
                lyrics_ovh_enabled: resolved.lyrics_ovh_enabled,
                musixmatch_api_key,
                cider_app_token,
                enrich_isrc: resolved.isrc_enrichment_enabled,
                offline_only: resolved.offline_only_mode,
                bypass_cache: false,
            };
            let engine = UniversalLyricsEngine::with_standard_providers(
                &config,
                Arc::clone(&self.cache),
                Arc::clone(&self.health),
                Arc::new(http_client),
                Arc::new(cider_transport),
                Arc::clone(&self.rate_limiter),
            );
            if let Ok(mut guard) = self.lyrics_engine.lock() {
                *guard = Some(engine);
            }
        }
    }

    pub fn uptime_secs(&self) -> f64 {
        self.start_instant.elapsed().as_secs_f64()
    }

    pub fn persist_settings(&self, resolved: &ResolvedSettings) -> Result<(), String> {
        let persisted = resolved.to_persisted();
        let json = serde_json::to_string_pretty(&persisted)
            .map_err(|e| format!("Failed to serialize settings: {e}"))?;
        write_file_atomic(&self.settings_path, &json)
            .map_err(|e| format!("Failed to write settings ({:?})", e.kind()))?;
        Ok(())
    }

    pub fn log_info(&self, target: &str, message: impl Into<String>) {
        if let Ok(mut log) = self.log.lock() {
            log.record("info", target, message);
        }
    }

    pub fn log_warn(&self, target: &str, message: impl Into<String>) {
        if let Ok(mut log) = self.log.lock() {
            log.record("warn", target, message);
        }
    }
}

fn reserve_offline_qa_data_dir() -> std::io::Result<PathBuf> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    for attempt in 0..32 {
        let dir = std::env::temp_dir().join(format!(
            "afterglow-offline-qa-{}-{timestamp}-{attempt}",
            std::process::id()
        ));
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "Could not reserve isolated QA directory",
    ))
}

fn load_player_monitoring_preference(path: &std::path::Path) -> bool {
    match std::fs::read_to_string(path) {
        // Older installations have no preference yet; automatic discovery is
        // the normal first-run behavior.
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => true,
        Ok(raw) => raw.trim() == "true",
        // An unreadable or malformed explicit preference fails closed.
        Err(_) => false,
    }
}

fn load_settings(path: &PathBuf) -> (ResolvedSettings, bool, Option<String>) {
    if !path.exists() {
        let mut defaults = ResolvedSettings::default();
        defaults.app_theme = afterglow_core::models::AppThemeID::Artwork;
        defaults.match_artwork = true;
        return (defaults, false, None);
    }
    let raw = match std::fs::read_to_string(path) {
        Ok(content) => content,
        Err(err) => {
            return (
                ResolvedSettings::default(),
                false,
                Some(format!("Could not read settings ({:?})", err.kind())),
            )
        }
    };
    match serde_json::from_str::<PersistedState>(&raw) {
        Ok(persisted) => (ResolvedSettings::from_persisted(persisted), true, None),
        Err(err) => (
            ResolvedSettings::default(),
            false,
            Some(format!(
                "Invalid settings at line {}, column {}",
                err.line(),
                err.column()
            )),
        ),
    }
}

#[cfg(test)]
mod player_monitoring_preference_tests {
    use super::*;

    #[test]
    fn first_run_defaults_on_but_explicit_disconnect_survives_restart() {
        let directory = std::env::temp_dir().join(format!(
            "afterglow-monitoring-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("player-monitoring-enabled");
        assert!(load_player_monitoring_preference(&path));
        write_file_atomic(&path, "false").unwrap();
        assert!(!load_player_monitoring_preference(&path));
        write_file_atomic(&path, "true").unwrap();
        assert!(load_player_monitoring_preference(&path));
        write_file_atomic(&path, "invalid").unwrap();
        assert!(!load_player_monitoring_preference(&path));
    }
}

#[cfg(test)]
mod settings_privacy_tests {
    use super::*;

    #[test]
    fn offline_qa_reserves_distinct_empty_directories() {
        let first = reserve_offline_qa_data_dir().unwrap();
        let second = reserve_offline_qa_data_dir().unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read_dir(&first).unwrap().count(), 0);
        assert_eq!(std::fs::read_dir(&second).unwrap().count(), 0);
        assert!(first.starts_with(std::env::temp_dir()));
        assert!(!first.join("settings.json").exists());
        assert!(!second.join("lrclib_cache.json").exists());
        // Remove only the empty synthetic test directories we just created.
        std::fs::remove_dir(first).unwrap();
        std::fs::remove_dir(second).unwrap();
    }

    #[test]
    fn malformed_settings_do_not_echo_values_or_paths() {
        let path = std::env::temp_dir().join(format!(
            "afterglow-settings-privacy-{}-{}.json",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(
            &path,
            r#"{"selectedStyle":"Ship","textScale":"synthetic-sensitive-text"}"#,
        )
        .unwrap();
        let (_, loaded, error) = load_settings(&path);
        assert!(!loaded);
        let error = error.unwrap();
        assert!(error.starts_with("Invalid settings at line "));
        assert!(!error.contains("synthetic-sensitive-text"));
        assert!(!error.contains(path.to_str().unwrap_or_default()));
        let _ = std::fs::remove_file(path);
    }
}
