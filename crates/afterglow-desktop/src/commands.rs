use afterglow_core::animation::PreviewLyricsEngine;
use afterglow_core::audio_fft::AudioAnalysisFrame;
use afterglow_core::models::{
    AnimationEngineKind, AnimationPresetID, AppThemeID, ArtDirectionProfile, BackgroundMotionMode,
    BackgroundPosition, BackgroundSourceMode, CompositionMode, KineticFontWeightChoice,
    KineticTypographyPresetID, LyricDocument, LyricExperienceMode, MotionCameraMode,
    MotionMaterialID, MotionSystemID, NotificationBackgroundStyle, OverlayPlacement, PlayerChoice,
    StyleGroup, StyleID,
};
use afterglow_core::settings::{PersistedState, ResolvedSettings};
use afterglow_platform_win::{
    delete_credential, enumerate_displays, platform_capabilities, read_credential,
    set_keep_display_awake, write_credential, CredentialAccount, DisplayInfo, PlatformCapabilities,
};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::audio::{AudioCaptureStatusDto, AudioStreamPacket};
use crate::playback::{
    track_norm_key, LivePlaybackStateDto, LyricsStateDto, EVENT_LYRICS_CHANGED,
    EVENT_PLAYBACK_CHANGED,
};
use crate::state::{AppState, LogEntry, PreviewPlaybackState};
use crate::windows::{OverlayWindowVerification, WindowStateDto};
use afterglow_platform_win::AudioDeviceInfo;

pub const EVENT_SETTINGS_CHANGED: &str = "afterglow://settings-changed";
pub const EVENT_PREVIEW_CHANGED: &str = "afterglow://preview-changed";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleDescriptorDto {
    pub id: String,
    pub group: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetDescriptorDto {
    pub id: String,
    pub category: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MotionSystemDescriptorDto {
    pub id: String,
    pub category: String,
    pub uses_gpu_shader: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeDescriptorDto {
    pub id: String,
    pub is_dark: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogDto {
    pub style_groups: Vec<String>,
    pub styles: Vec<StyleDescriptorDto>,
    pub engines: Vec<String>,
    pub experiences: Vec<String>,
    pub presets: Vec<PresetDescriptorDto>,
    pub motion_systems: Vec<MotionSystemDescriptorDto>,
    pub kinetic_presets: Vec<String>,
    pub kinetic_weights: Vec<String>,
    pub themes: Vec<ThemeDescriptorDto>,
    pub players: Vec<String>,
    pub overlay_placements: Vec<String>,
    pub composition_modes: Vec<String>,
    pub art_direction_profiles: Vec<String>,
    pub motion_materials: Vec<String>,
    pub motion_camera_modes: Vec<String>,
    pub notification_backgrounds: Vec<String>,
    pub background_sources: Vec<String>,
    pub background_motions: Vec<String>,
    pub background_positions: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackClockSnapshotDto {
    pub position_secs: f64,
    pub duration_secs: f64,
    pub is_playing: bool,
    pub active_identity: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioFrameDto {
    pub rms: f64,
    pub peak: f64,
    pub bass: f64,
    pub mid: f64,
    pub high: f64,
    pub spectral_flux: f64,
    pub transient: f64,
    pub beat_intensity: f64,
    pub vocal_presence: f64,
    pub is_silent: bool,
    pub is_live_signal: bool,
    pub spectrum: Vec<f64>,
}

impl From<&AudioAnalysisFrame> for AudioFrameDto {
    fn from(frame: &AudioAnalysisFrame) -> Self {
        Self {
            rms: frame.rms,
            peak: frame.peak,
            bass: frame.bass,
            mid: frame.mid,
            high: frame.high,
            spectral_flux: frame.spectral_flux,
            transient: frame.transient,
            beat_intensity: frame.beat_intensity,
            vocal_presence: frame.vocal_presence,
            is_silent: frame.is_silent,
            is_live_signal: frame.is_live_signal,
            spectrum: frame.spectrum.to_vec(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStreamPacket {
    pub event: String,
    pub uptime_secs: f64,
    pub playback: PlaybackClockSnapshotDto,
    pub audio: AudioFrameDto,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsReportDto {
    pub app_version: String,
    pub uptime_secs: f64,
    pub data_dir: String,
    pub settings_path: String,
    pub settings_loaded_from_disk: bool,
    pub settings_load_error: Option<String>,
    pub cache_path: String,
    pub cache_entries: usize,
    pub cache_isrc_mappings: usize,
    pub providers_ready: bool,
    pub provider_error: Option<String>,
    pub provider_ids: Vec<String>,
    pub capabilities: PlatformCapabilities,
    pub displays: Vec<DisplayInfo>,
    pub logs: Vec<LogEntry>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialStatusDto {
    pub musixmatch_configured: bool,
    pub cider_configured: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapStateDto {
    pub settings: PersistedState,
    pub catalog: CatalogDto,
    pub sample_lyrics: LyricDocument,
    pub sample_loop_duration_secs: f64,
    pub preview: PreviewPlaybackState,
    pub playback: PlaybackClockSnapshotDto,
    pub live_playback: LivePlaybackStateDto,
    pub live_lyrics: LyricsStateDto,
    pub audio_status: AudioCaptureStatusDto,
    pub audio: AudioFrameDto,
    pub displays: Vec<DisplayInfo>,
    pub capabilities: PlatformCapabilities,
    pub windows: WindowStateDto,
    pub status_message: String,
}

fn style_note(style: StyleID) -> &'static str {
    match style {
        StyleID::Ship => "A drifting field of lyric fragments.",
        StyleID::Fisheye => "A compact stack with a lens-like center.",
        StyleID::Visual => "A centered phrase with a small visual pulse.",
        StyleID::FisheyeVisual => "Lens-shaped type with a quiet signal mark.",
        StyleID::Wall => "A rising wall of lines and letters.",
        StyleID::Butter => "Soft phrases crossing a pool of light.",
        StyleID::SlotMachine => "Three measured reels reveal each phrase.",
        StyleID::Silk => "Words gather into focus at the center.",
        StyleID::Codestyle => "A phrase arrives on an editor-like baseline.",
        StyleID::CodestyleVisual => "Typed words with a compact waveform glyph.",
        StyleID::Branches => "Nodes and paths track the changing phrase.",
        StyleID::Web => "A radial mesh opens around the active line.",
        StyleID::Constellation => "Points connect into a moving sentence.",
        StyleID::Record => "A rotating disc carries the lyric around its edge.",
        StyleID::MagneticRose => "Petal-like points gather around the current word.",
        StyleID::NativeDesign => "A conversation card gives each line a place.",
        StyleID::Money => "A transaction slip turns the line into a receipt.",
        StyleID::Map => "A route line traces the phrase through open space.",
        StyleID::Notifications => "Layered cards surface the current line.",
    }
}

fn build_catalog() -> CatalogDto {
    CatalogDto {
        style_groups: StyleGroup::ALL
            .iter()
            .map(|g| g.raw_value().to_string())
            .collect(),
        styles: StyleID::ALL
            .iter()
            .copied()
            .map(|s| StyleDescriptorDto {
                id: s.raw_value().to_string(),
                group: s.group().raw_value().to_string(),
                note: style_note(s).to_string(),
            })
            .collect(),
        engines: AnimationEngineKind::ALL
            .iter()
            .map(|e| e.raw_value().to_string())
            .collect(),
        experiences: LyricExperienceMode::ALL
            .iter()
            .map(|e| e.raw_value().to_string())
            .collect(),
        presets: AnimationPresetID::ALL
            .iter()
            .copied()
            .map(|p| PresetDescriptorDto {
                id: p.raw_value().to_string(),
                category: p.category().raw_value().to_string(),
            })
            .collect(),
        motion_systems: MotionSystemID::ALL
            .iter()
            .copied()
            .map(|m| MotionSystemDescriptorDto {
                id: m.raw_value().to_string(),
                category: m.category().raw_value().to_string(),
                uses_gpu_shader: m.uses_metal_shader(),
            })
            .collect(),
        kinetic_presets: KineticTypographyPresetID::ALL
            .iter()
            .map(|p| p.raw_value().to_string())
            .collect(),
        kinetic_weights: KineticFontWeightChoice::ALL
            .iter()
            .map(|w| w.raw_value().to_string())
            .collect(),
        themes: AppThemeID::ALL
            .iter()
            .copied()
            .map(|t| ThemeDescriptorDto {
                id: t.raw_value().to_string(),
                is_dark: t.is_dark(),
            })
            .collect(),
        players: PlayerChoice::ALL
            .iter()
            .map(|p| p.raw_value().to_string())
            .collect(),
        overlay_placements: OverlayPlacement::ALL
            .iter()
            .map(|p| p.raw_value().to_string())
            .collect(),
        composition_modes: CompositionMode::ALL
            .iter()
            .map(|c| c.raw_value().to_string())
            .collect(),
        art_direction_profiles: ArtDirectionProfile::ALL
            .iter()
            .map(|a| a.raw_value().to_string())
            .collect(),
        motion_materials: MotionMaterialID::ALL
            .iter()
            .map(|m| m.raw_value().to_string())
            .collect(),
        motion_camera_modes: MotionCameraMode::ALL
            .iter()
            .map(|m| m.raw_value().to_string())
            .collect(),
        notification_backgrounds: NotificationBackgroundStyle::ALL
            .iter()
            .map(|n| n.raw_value().to_string())
            .collect(),
        background_sources: BackgroundSourceMode::ALL
            .iter()
            .map(|b| b.raw_value().to_string())
            .collect(),
        background_motions: BackgroundMotionMode::ALL
            .iter()
            .map(|b| b.raw_value().to_string())
            .collect(),
        background_positions: BackgroundPosition::ALL
            .iter()
            .map(|b| b.raw_value().to_string())
            .collect(),
    }
}

fn enrich_displays_with_tauri(app: &AppHandle) -> Vec<DisplayInfo> {
    let mut win_displays = enumerate_displays();
    if let Ok(monitors) = app.available_monitors() {
        for m in monitors {
            let name = m.name().map(|n| n.to_string()).unwrap_or_default();
            let sf = m.scale_factor();
            if let Some(d) = win_displays.iter_mut().find(|d| d.name == name) {
                d.scale_factor = sf;
                d.logical_width = d.physical_width as f64 / sf;
                d.logical_height = d.physical_height as f64 / sf;
            }
        }
    }
    win_displays
}

fn snapshot_playback(state: &AppState) -> PlaybackClockSnapshotDto {
    let uptime = state.uptime_secs();
    let clock = state
        .playback_clock
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    PlaybackClockSnapshotDto {
        position_secs: clock.position(uptime, 0.0, 0.0),
        duration_secs: clock.duration(),
        is_playing: clock.is_playing(),
        active_identity: clock.active_identity().map(|s| s.to_string()),
        source: "idle".to_string(),
    }
}

fn snapshot_audio(state: &AppState) -> AudioFrameDto {
    let frame = state.audio_frame.lock().unwrap_or_else(|e| e.into_inner());
    AudioFrameDto::from(&*frame)
}

#[tauri::command]
pub fn get_bootstrap_state(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
) -> BootstrapStateDto {
    crate::trace_fullscreen_qa_native(
        &app,
        "bootstrap-enter",
        serde_json::json!({"window": window.label()}),
    );
    let (settings, overlay_enabled) = {
        let guard = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        (guard.to_persisted(), guard.overlay_enabled)
    };
    let (playing, position_secs) = state
        .preview_state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .snapshot(state.uptime_secs());
    let preview = PreviewPlaybackState {
        playing,
        position_secs,
    };
    state.log_info("ipc", "Bootstrap state requested by window");
    let result = BootstrapStateDto {
        settings,
        catalog: build_catalog(),
        sample_lyrics: state.sample_document.clone(),
        sample_loop_duration_secs: PreviewLyricsEngine::LOOP_DURATION,
        preview,
        playback: snapshot_playback(&state),
        live_playback: state.playback.snapshot_live(),
        live_lyrics: state.playback.snapshot_lyrics(),
        audio_status: state.audio.status_snapshot(),
        audio: state.audio.latest_frame_dto(),
        displays: enrich_displays_with_tauri(&app),
        capabilities: platform_capabilities(),
        windows: state.windows.snapshot(&app, overlay_enabled),
        status_message: "GSMTC ready · connect player".to_string(),
    };
    crate::trace_fullscreen_qa_native(
        &app,
        "bootstrap-complete",
        serde_json::json!({"window": window.label()}),
    );
    result
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> PersistedState {
    state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .to_persisted()
}

/// Applies settings through `afterglow-core`'s `ResolvedSettings::from_persisted`
/// clamping & deduplication pipeline, persists atomically to `settings.json`,
/// syncs overlay windows, and broadcasts updates to all open windows.
#[tauri::command]
pub async fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    incoming: PersistedState,
) -> Result<PersistedState, String> {
    if incoming
        .lyric_folder_path
        .as_deref()
        .is_some_and(is_device_namespace_path)
    {
        return Err("Device namespace paths are not supported for lyrics folders.".into());
    }
    let resolved = ResolvedSettings::from_persisted(incoming);
    crate::trace_fullscreen_qa_native(
        &app,
        "save-settings-enter",
        serde_json::json!({"overlayEnabled": resolved.overlay_enabled}),
    );
    let update_policy = state.updater.lock_install_policy();
    state.persist_settings(&resolved)?;
    let (
        overlay_dirty,
        player_changed,
        next_player,
        keep_awake_changed,
        providers_changed,
        offline_changed,
    ) = {
        let prev = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        (
            prev.overlay_enabled != resolved.overlay_enabled
                || prev.overlay_always_on_top != resolved.overlay_always_on_top
                || prev.overlay_placement != resolved.overlay_placement
                || prev.display_ids != resolved.display_ids,
            prev.selected_player != resolved.selected_player,
            resolved.selected_player,
            prev.keep_awake != resolved.keep_awake,
            prev.lrclib_enabled != resolved.lrclib_enabled
                || prev.lyrics_ovh_enabled != resolved.lyrics_ovh_enabled
                || prev.isrc_enrichment_enabled != resolved.isrc_enrichment_enabled
                || prev.offline_only_mode != resolved.offline_only_mode,
            prev.offline_only_mode != resolved.offline_only_mode,
        )
    };
    let persisted = resolved.to_persisted();
    {
        let mut guard = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        *guard = resolved.clone();
    }
    drop(update_policy);
    if offline_changed {
        state.updater.status(&app);
    }
    if keep_awake_changed {
        let ok = set_keep_display_awake(resolved.keep_awake);
        state.log_info(
            "power",
            format!(
                "Keep display awake set to {} (success: {ok})",
                resolved.keep_awake
            ),
        );
    }
    if providers_changed {
        state.rebuild_lyrics_engine(&resolved);
    }
    if player_changed {
        state.gsmtc.set_filter(
            crate::playback::PlaybackCoordinator::player_filter_from_choice(next_player),
        );
    }
    if overlay_dirty {
        crate::trace_fullscreen_qa_native(
            &app,
            "save-overlay-dirty",
            serde_json::json!({"enabled": resolved.overlay_enabled}),
        );
        state.windows.sync_overlays(&app, &resolved)?;
    }
    crate::tray::rebuild_tray_menu(&app);
    let _ = app.emit(EVENT_SETTINGS_CHANGED, persisted.clone());
    Ok(persisted)
}

#[tauri::command]
pub async fn reset_settings(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PersistedState, String> {
    let defaults = ResolvedSettings::default();
    let update_policy = state.updater.lock_install_policy();
    state.persist_settings(&defaults)?;
    let persisted = defaults.to_persisted();
    {
        let mut guard = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        *guard = defaults.clone();
    }
    drop(update_policy);
    state.updater.status(&app);
    set_keep_display_awake(defaults.keep_awake);
    state.rebuild_lyrics_engine(&defaults);
    state.windows.sync_overlays(&app, &defaults)?;
    crate::tray::rebuild_tray_menu(&app);
    let _ = app.emit(EVENT_SETTINGS_CHANGED, persisted.clone());
    state.log_info("settings", "Settings reset to Swift-compatible defaults");
    Ok(persisted)
}

#[tauri::command]
pub fn get_window_state(app: AppHandle, state: State<'_, AppState>) -> WindowStateDto {
    let oe = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .overlay_enabled;
    state.windows.snapshot(&app, oe)
}

#[tauri::command]
pub async fn toggle_settings_window(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<WindowStateDto, String> {
    let oe = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .overlay_enabled;
    state.windows.toggle_settings(&app, oe)?;
    Ok(state.windows.snapshot(&app, oe))
}

#[tauri::command]
pub async fn close_settings_window(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<WindowStateDto, String> {
    let oe = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .overlay_enabled;
    state.windows.request_settings_close(&app)?;
    Ok(state.windows.snapshot(&app, oe))
}

#[tauri::command]
pub async fn toggle_floating_window(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<WindowStateDto, String> {
    let oe = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .overlay_enabled;
    state.windows.toggle_floating(&app, oe)?;
    crate::tray::rebuild_tray_menu(&app);
    Ok(state.windows.snapshot(&app, oe))
}

#[tauri::command]
pub async fn close_floating_window(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<WindowStateDto, String> {
    let oe = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .overlay_enabled;
    state.windows.request_floating_close(&app)?;
    Ok(state.windows.snapshot(&app, oe))
}

/// Use Tauri's native fullscreen on the existing Studio; no renderer swap,
/// separate WebView, settings write, or automatic Cinema selection.
#[tauri::command]
pub async fn set_studio_fullscreen(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    fullscreen: bool,
) -> Result<WindowStateDto, String> {
    if window.label() != crate::windows::STUDIO_LABEL {
        return Err("Studio fullscreen command requires Studio".into());
    }
    let oe = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .overlay_enabled;
    crate::trace_fullscreen_qa_native(
        &app,
        "studio-fullscreen-enter",
        serde_json::json!({"fullscreen": fullscreen}),
    );
    if let Err(error) = state.windows.set_studio_fullscreen(&app, fullscreen, oe) {
        crate::trace_fullscreen_qa_native(
            &app,
            "studio-fullscreen-error",
            serde_json::json!({"error": error}),
        );
        return Err(error);
    }
    let result = state.windows.snapshot(&app, oe);
    crate::trace_fullscreen_qa_native(
        &app,
        "studio-fullscreen-complete",
        serde_json::json!({"studioFullscreen": result.studio_fullscreen}),
    );
    Ok(result)
}

/// Runtime WebView2 creation must not block the event-loop thread on Windows.
#[tauri::command]
pub async fn toggle_cinema_window(
    app: AppHandle,
    state: State<'_, AppState>,
    display_id: Option<String>,
) -> Result<WindowStateDto, String> {
    let oe = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .overlay_enabled;
    crate::trace_fullscreen_qa_native(&app, "toggle-enter", serde_json::json!({}));
    if let Err(error) = state.windows.toggle_cinema(&app, display_id.as_deref(), oe) {
        crate::trace_fullscreen_qa_native(
            &app,
            "toggle-error",
            serde_json::json!({"error": error}),
        );
        return Err(error);
    }
    crate::trace_fullscreen_qa_native(&app, "toggle-window-ok", serde_json::json!({}));
    crate::tray::rebuild_tray_menu(&app);
    let result = state.windows.snapshot(&app, oe);
    crate::trace_fullscreen_qa_native(
        &app,
        "toggle-complete",
        serde_json::json!({"cinemaOpen": result.cinema_open}),
    );
    Ok(result)
}

#[tauri::command]
pub async fn close_cinema_window(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<WindowStateDto, String> {
    let oe = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .overlay_enabled;
    crate::trace_fullscreen_qa_native(&app, "close-enter", serde_json::json!({}));
    if let Err(error) = state.windows.request_cinema_close(&app) {
        crate::trace_fullscreen_qa_native(&app, "close-error", serde_json::json!({"error": error}));
        return Err(error);
    }
    // This is only acknowledgement. The worker reports completion and emits
    // windows-changed after the actual native label is removed.
    let result = state.windows.snapshot(&app, oe);
    crate::trace_fullscreen_qa_native(
        &app,
        "close-accepted",
        serde_json::json!({"cinemaOpen": result.cinema_open}),
    );
    Ok(result)
}

#[tauri::command]
pub async fn sync_overlay_windows(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<WindowStateDto, String> {
    let resolved = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    state.windows.sync_overlays(&app, &resolved)?;
    crate::tray::rebuild_tray_menu(&app);
    Ok(state.windows.snapshot(&app, resolved.overlay_enabled))
}

#[tauri::command]
pub fn get_overlay_verification(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Vec<OverlayWindowVerification> {
    state.windows.verify_overlays(&app)
}

#[tauri::command]
pub fn update_preview_state(
    app: AppHandle,
    state: State<'_, AppState>,
    preview: PreviewPlaybackState,
) -> PreviewPlaybackState {
    let now = state.uptime_secs();
    let (playing, position_secs) = {
        let mut guard = state
            .preview_state
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        guard.set(preview.playing, preview.position_secs, now);
        guard.snapshot(now)
    };
    let clamped = PreviewPlaybackState {
        playing,
        position_secs,
    };
    let _ = app.emit(EVENT_PREVIEW_CHANGED, clamped.clone());
    clamped
}

#[tauri::command]
pub fn cycle_active_visual(
    app: AppHandle,
    state: State<'_, AppState>,
    delta: i32,
) -> Result<PersistedState, String> {
    let mut resolved = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    match resolved.active_experience {
        LyricExperienceMode::KineticTypography => {
            let all = KineticTypographyPresetID::ALL;
            let idx = all
                .iter()
                .position(|&x| x == resolved.kinetic_typography.active_preset)
                .unwrap_or(0) as i32;
            let next = (idx + delta).rem_euclid(all.len() as i32) as usize;
            resolved.kinetic_typography.active_preset = all[next];
        }
        LyricExperienceMode::Standard => match resolved.selected_engine {
            AnimationEngineKind::Studio => {
                let all = MotionSystemID::ALL;
                let idx = all
                    .iter()
                    .position(|&x| x == resolved.selected_motion_system)
                    .unwrap_or(0) as i32;
                let next = (idx + delta).rem_euclid(all.len() as i32) as usize;
                resolved.selected_motion_system = all[next];
                resolved.auto_motion_director = false;
            }
            AnimationEngineKind::Presets => {
                let all = AnimationPresetID::ALL;
                let idx = all
                    .iter()
                    .position(|&x| x == resolved.selected_preset)
                    .unwrap_or(0) as i32;
                let next = (idx + delta).rem_euclid(all.len() as i32) as usize;
                resolved.selected_preset = all[next];
                resolved.auto_director_enabled = false;
            }
            _ => {
                let all = StyleID::ALL;
                let idx = all
                    .iter()
                    .position(|&x| x == resolved.selected_style)
                    .unwrap_or(0) as i32;
                let next = (idx + delta).rem_euclid(all.len() as i32) as usize;
                resolved.selected_style = all[next];
            }
        },
        LyricExperienceMode::NotificationFlow => {}
    }
    state.persist_settings(&resolved)?;
    let persisted = resolved.to_persisted();
    {
        let mut guard = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        *guard = resolved;
    }
    let _ = app.emit(EVENT_SETTINGS_CHANGED, persisted.clone());
    Ok(persisted)
}

#[tauri::command]
pub fn get_live_playback_state(state: State<'_, AppState>) -> LivePlaybackStateDto {
    state.playback.snapshot_live()
}

#[tauri::command]
pub fn get_live_lyrics_state(state: State<'_, AppState>) -> LyricsStateDto {
    state.playback.snapshot_lyrics()
}

#[tauri::command]
pub fn toggle_player_monitoring(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let next = state.toggle_player_monitoring()?;
    crate::tray::rebuild_tray_menu(&app);
    Ok(next)
}

#[tauri::command]
pub fn get_credential_status(state: State<'_, AppState>) -> CredentialStatusDto {
    if state.is_offline_window_qa() {
        return CredentialStatusDto {
            musixmatch_configured: false,
            cider_configured: false,
        };
    }
    credential_status()
}

fn credential_status() -> CredentialStatusDto {
    CredentialStatusDto {
        musixmatch_configured: read_credential(CredentialAccount::MusixmatchApiKey).is_some(),
        cider_configured: read_credential(CredentialAccount::CiderAppToken).is_some(),
    }
}

#[tauri::command]
pub fn set_provider_credential(
    state: State<'_, AppState>,
    qa: State<'_, crate::qa_io::QaLaunch>,
    account: String,
    value: String,
) -> Result<CredentialStatusDto, String> {
    if qa.any_qa || state.is_offline_window_qa() {
        return Err("Credential changes are disabled during verification".into());
    }
    let acct = CredentialAccount::from_raw(&account)
        .ok_or_else(|| "Unsupported credential account".to_string())?;
    write_credential(acct, &value)?;
    let resolved = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    state.rebuild_lyrics_engine(&resolved);
    state.log_info(
        "credentials",
        format!(
            "Updated credential slot '{}' in Windows Credential Manager (configured: {})",
            acct.raw_value(),
            !value.trim().is_empty()
        ),
    );
    Ok(credential_status())
}

#[tauri::command]
pub fn delete_provider_credential(
    state: State<'_, AppState>,
    qa: State<'_, crate::qa_io::QaLaunch>,
    account: String,
) -> Result<CredentialStatusDto, String> {
    if qa.any_qa || state.is_offline_window_qa() {
        return Err("Credential changes are disabled during verification".into());
    }
    let acct = CredentialAccount::from_raw(&account)
        .ok_or_else(|| "Unsupported credential account".to_string())?;
    delete_credential(acct)?;
    let resolved = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    state.rebuild_lyrics_engine(&resolved);
    state.log_info(
        "credentials",
        format!(
            "Deleted credential slot '{}' from Windows Credential Manager",
            acct.raw_value()
        ),
    );
    Ok(credential_status())
}

#[tauri::command]
pub fn get_tray_menu_snapshot(app: AppHandle) -> Vec<crate::tray::TrayMenuItemDto> {
    crate::tray::describe_tray_menu(&app)
}

#[tauri::command]
pub fn refresh_player(state: State<'_, AppState>) {
    state.gsmtc.refresh();
}

#[tauri::command]
pub fn player_play_pause(state: State<'_, AppState>) {
    state.gsmtc.play_pause();
}

#[tauri::command]
pub fn player_next(state: State<'_, AppState>) {
    state.gsmtc.next_track();
}

#[tauri::command]
pub fn player_previous(state: State<'_, AppState>) {
    state.gsmtc.previous_track();
}

#[tauri::command]
pub fn player_seek(state: State<'_, AppState>, position_secs: f64) {
    state.gsmtc.seek(position_secs);
}

#[tauri::command]
pub async fn save_edited_lyrics(
    app: AppHandle,
    track_identity: Option<String>,
    title: String,
    artist: String,
    text: String,
) -> Result<LyricsStateDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app
            .try_state::<AppState>()
            .ok_or_else(|| "Afterglow is not ready.".to_string())?;
        state
            .playback
            .save_edited_lyrics(&app, &state, track_identity, title, artist, text)
    })
    .await
    .map_err(|e| format!("Could not save edited lyrics: {e}"))?
}

pub(crate) fn is_device_namespace_path(path: &str) -> bool {
    let normalized = path.trim().trim_matches('"').replace('/', "\\");
    normalized.starts_with("\\\\.\\") || normalized.starts_with("\\\\?\\")
}

/// Validate an explicitly chosen local lyrics directory without enumerating it.
/// Filesystem access stays off the UI thread (including slow removable drives).
fn validate_lyric_folder_impl(path: &str) -> Result<String, String> {
    let folder = path.trim().trim_matches('"').trim();
    if folder.is_empty() {
        return Ok(String::new());
    }
    if folder.len() > 4096 || !std::path::Path::new(folder).is_absolute() {
        return Err("Enter an absolute folder path.".into());
    }
    if is_device_namespace_path(folder) {
        return Err("Device namespace paths are not supported for lyrics folders.".into());
    }
    match std::fs::metadata(folder) {
        Ok(metadata) if metadata.is_dir() => Ok(folder.to_string()),
        Ok(_) => Err("The selected path is not a folder.".into()),
        Err(_) => Err("Lyrics folder could not be found or accessed.".into()),
    }
}

#[tauri::command]
pub async fn validate_lyric_folder(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || validate_lyric_folder_impl(&path))
        .await
        .map_err(|error| format!("Could not check lyrics folder: {error}"))?
}

#[cfg(test)]
mod lyric_folder_tests {
    use super::{is_device_namespace_path, validate_lyric_folder_impl};

    #[test]
    fn device_namespaces_are_rejected_but_normal_network_shares_are_supported() {
        assert!(is_device_namespace_path(r"\\.\PhysicalDrive0"));
        assert!(is_device_namespace_path(
            r"\\?\GLOBALROOT\Device\HarddiskVolume1"
        ));
        assert!(!is_device_namespace_path(r"\\server\share\lyrics"));
        assert!(!is_device_namespace_path(r"C:\Lyrics"));
    }

    #[test]
    fn lyric_folder_validation_is_read_only() {
        let path = std::env::temp_dir();
        assert!(validate_lyric_folder_impl(path.to_string_lossy().as_ref()).is_ok());
        assert!(validate_lyric_folder_impl("relative-folder").is_err());
        assert!(validate_lyric_folder_impl("").unwrap().is_empty());
        let missing = path.join(format!("afterglow-missing-{}", std::process::id()));
        if !missing.exists() {
            assert!(validate_lyric_folder_impl(missing.to_string_lossy().as_ref()).is_err());
        }
    }
}

#[tauri::command]
pub fn retry_lyrics_lookup(app: AppHandle, state: State<'_, AppState>, bypass_cache: bool) {
    if let Some(snap) = state.playback.snapshot_live().snapshot {
        state
            .playback
            .trigger_lyrics_lookup(&app, snap, bypass_cache);
    }
}

#[tauri::command]
pub fn update_track_offset(
    app: AppHandle,
    state: State<'_, AppState>,
    offset_secs: f64,
) -> Result<f64, String> {
    let clamped = offset_secs.clamp(-5.0, 5.0);
    let snap = state
        .playback
        .snapshot_live()
        .snapshot
        .ok_or_else(|| "No active playback session".to_string())?;
    let key = track_norm_key(&snap);
    let persisted = {
        let mut settings = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        settings.per_track_offsets.insert(key, clamped);
        state.persist_settings(&settings)?;
        settings.to_persisted()
    };
    let uptime = state.uptime_secs();
    let updated_live = {
        let mut live = state
            .playback
            .live
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let clock = state
            .playback_clock
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        live.advance_metadata();
        live.offset_secs = clamped;
        live.position_secs = clock.position(uptime, clamped, 0.0);
        live.clone()
    };
    let _ = app.emit(EVENT_SETTINGS_CHANGED, persisted);
    let _ = app.emit(EVENT_PLAYBACK_CHANGED, updated_live);
    let _ = app.emit(EVENT_LYRICS_CHANGED, state.playback.snapshot_lyrics());
    Ok(clamped)
}

#[tauri::command]
pub fn get_catalog() -> CatalogDto {
    build_catalog()
}

#[tauri::command]
pub fn get_sample_lyrics(state: State<'_, AppState>) -> LyricDocument {
    state.sample_document.clone()
}

#[tauri::command]
pub fn get_displays(app: AppHandle) -> Vec<DisplayInfo> {
    enrich_displays_with_tauri(&app)
}

#[tauri::command]
pub fn get_diagnostics(app: AppHandle, state: State<'_, AppState>) -> DiagnosticsReportDto {
    let cache_stats = state.cache.stats();
    let (providers_ready, provider_ids) = match state.lyrics_engine.lock() {
        Ok(guard) => match &*guard {
            Some(engine) => (
                true,
                engine
                    .providers
                    .iter()
                    .map(|p| p.provider_id().to_string())
                    .collect::<Vec<_>>(),
            ),
            None => (false, Vec::new()),
        },
        Err(_) => (false, Vec::new()),
    };
    // Diagnostics are safe to share: keep timestamps/categories/status, but
    // never return raw freeform native/provider error strings to the renderer.
    let logs = state
        .log
        .lock()
        .map(|l| {
            l.entries()
                .into_iter()
                .map(|mut entry| {
                    if entry.level != "info" {
                        entry.message = "Operation reported a warning or error".into();
                    }
                    entry
                })
                .collect()
        })
        .unwrap_or_default();

    DiagnosticsReportDto {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        uptime_secs: state.uptime_secs(),
        data_dir: "Afterglow app data".into(),
        settings_path: "settings.json".into(),
        settings_loaded_from_disk: state.settings_loaded_from_disk,
        settings_load_error: state
            .settings_load_error
            .as_ref()
            .map(|_| "Settings could not be loaded".into()),
        cache_path: "universal_lyrics_cache_v3.json".into(),
        cache_entries: cache_stats.entry_count,
        cache_isrc_mappings: cache_stats.isrc_count,
        providers_ready,
        provider_error: state
            .lyrics_engine_error
            .as_ref()
            .map(|_| "Provider engine unavailable".into()),
        provider_ids,
        capabilities: platform_capabilities(),
        displays: enrich_displays_with_tauri(&app)
            .into_iter()
            .enumerate()
            .map(|(index, mut display)| {
                display.id = format!("display-{}", index + 1);
                display.name = if display.is_primary {
                    "Primary display".into()
                } else {
                    format!("Display {}", index + 1)
                };
                display
            })
            .collect(),
        logs,
    }
}

#[tauri::command]
pub fn clear_diagnostics_log(state: State<'_, AppState>) {
    if let Ok(mut log) = state.log.lock() {
        log.clear();
        log.record("info", "diagnostics", "Diagnostics log cleared");
    }
}

/// Establishes the typed Tauri IPC Channel foundation for future GSMTC playback
/// and WASAPI audio frame streaming.
///
/// Stage 3 emits a single initial honest `snapshot` packet (idle playback, silent
/// audio frame) and does NOT spawn any polling timer or fake data stream.
#[tauri::command]
pub fn get_audio_status(state: State<'_, AppState>) -> AudioCaptureStatusDto {
    state.audio.status_snapshot()
}

#[tauri::command]
pub fn get_audio_devices(state: State<'_, AppState>) -> Vec<AudioDeviceInfo> {
    state.audio.refresh_devices()
}

#[tauri::command]
pub fn start_audio_capture(
    state: State<'_, AppState>,
    device_id: Option<String>,
) -> AudioCaptureStatusDto {
    state.audio.start_capture(device_id);
    state.audio.status_snapshot()
}

#[tauri::command]
pub fn stop_audio_capture(state: State<'_, AppState>) -> AudioCaptureStatusDto {
    state.audio.stop_capture();
    state.audio.status_snapshot()
}

#[tauri::command]
pub fn subscribe_audio_stream(state: State<'_, AppState>, on_frame: Channel<AudioStreamPacket>) {
    state.audio.subscribe_channel(on_frame);
}

/// Shader verification output is authorized by the native CLI only.
#[tauri::command]
pub fn save_stage7_artifact(
    window: tauri::WebviewWindow,
    qa: State<'_, crate::qa_io::QaLaunch>,
    out_dir: String,
    filename: String,
    base64_content: String,
) -> Result<(), String> {
    qa.validate_request(window.label(), &out_dir)?;
    if base64_content.len() > crate::qa_io::MAX_PNG_BASE64 || base64_content.len() % 4 != 0 {
        return Err("Invalid shader verification PNG encoding".into());
    }
    let bytes = decode_base64(&base64_content)?;
    qa.save_png(window.label(), &out_dir, &filename, &bytes)
}

#[tauri::command]
pub fn finish_stage7_bench(
    app: AppHandle,
    window: tauri::WebviewWindow,
    qa: State<'_, crate::qa_io::QaLaunch>,
    out_dir: String,
    report_json: String,
    report_name: Option<String>,
) -> Result<(), String> {
    qa.finish(
        window.label(),
        &out_dir,
        &report_json,
        report_name.as_deref(),
    )?;
    app.exit(0);
    Ok(())
}

#[tauri::command]
pub fn write_stage71_phase(
    window: tauri::WebviewWindow,
    qa: State<'_, crate::qa_io::QaLaunch>,
    out_dir: String,
    phase: String,
) -> Result<(), String> {
    qa.write_phase(window.label(), &out_dir, &phase)
}

#[tauri::command]
pub fn read_stage71_signal(
    window: tauri::WebviewWindow,
    qa: State<'_, crate::qa_io::QaLaunch>,
    out_dir: String,
) -> Result<String, String> {
    qa.read_signal(window.label(), &out_dir)
}

fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    fn val(b: u8) -> Result<u8, String> {
        match b {
            b'A'..=b'Z' => Ok(b - b'A'),
            b'a'..=b'z' => Ok(b - b'a' + 26),
            b'0'..=b'9' => Ok(b - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err(format!("Invalid base64 byte: {b}")),
        }
    }
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    let mut i = 0;
    while i + 3 < clean.len() {
        let a = val(clean[i])?;
        let b = val(clean[i + 1])?;
        let c_pad = clean[i + 2] == b'=';
        let d_pad = clean[i + 3] == b'=';
        let c = if c_pad { 0 } else { val(clean[i + 2])? };
        let d = if d_pad { 0 } else { val(clean[i + 3])? };
        out.push((a << 2) | (b >> 4));
        if !c_pad {
            out.push((b << 4) | (c >> 2));
        }
        if !d_pad {
            out.push((c << 6) | d);
        }
        i += 4;
    }
    Ok(out)
}

#[tauri::command]
pub fn subscribe_runtime_stream(
    state: State<'_, AppState>,
    on_packet: Channel<RuntimeStreamPacket>,
) -> Result<(), String> {
    let packet = RuntimeStreamPacket {
        event: "snapshot".to_string(),
        uptime_secs: state.uptime_secs(),
        playback: snapshot_playback(&state),
        audio: snapshot_audio(&state),
    };
    on_packet
        .send(packet)
        .map_err(|e| format!("Failed to send runtime stream snapshot: {e}"))?;
    state.log_info(
        "ipc",
        "Runtime stream channel subscribed (Stage 3 idle snapshot emitted; no active polling)",
    );
    Ok(())
}

fn require_update_ui(window: &tauri::WebviewWindow, read_only: bool) -> Result<(), String> {
    if window.label() == crate::windows::SETTINGS_LABEL
        || (read_only && window.label() == crate::windows::STUDIO_LABEL)
    {
        Ok(())
    } else {
        Err("Updater actions require Afterglow Preferences".into())
    }
}

#[tauri::command]
pub async fn get_update_status(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
) -> Result<crate::updater::UpdateStatus, String> {
    require_update_ui(&window, true)?;
    Ok(state.updater.status(&app))
}

#[tauri::command]
pub async fn check_for_updates(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
) -> Result<crate::updater::UpdateStatus, String> {
    require_update_ui(&window, false)?;
    Ok(state.updater.check(&app).await)
}

#[tauri::command]
pub async fn set_periodic_update_checks(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<crate::updater::UpdateStatus, String> {
    require_update_ui(&window, false)?;
    Ok(state.updater.set_periodic(&app, enabled))
}

#[tauri::command]
pub async fn download_available_update(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
) -> Result<crate::updater::UpdateStatus, String> {
    require_update_ui(&window, false)?;
    Ok(state.updater.download(&app).await)
}

#[tauri::command]
pub async fn install_verified_update(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
) -> Result<crate::updater::UpdateStatus, String> {
    require_update_ui(&window, false)?;
    Ok(state.updater.install(&app, &window).await)
}

#[tauri::command]
pub async fn discard_update(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
) -> Result<crate::updater::UpdateStatus, String> {
    require_update_ui(&window, false)?;
    Ok(state.updater.discard(&app))
}
