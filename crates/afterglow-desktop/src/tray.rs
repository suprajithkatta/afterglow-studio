//! Native Windows system tray mirroring macOS `NSStatusBar` in `AfterglowApp.swift:912-977`.

use afterglow_core::models::{AnimationEngineKind, LyricExperienceMode, StyleID};
use afterglow_core::settings::ResolvedSettings;
use serde::Serialize;
use std::sync::Mutex;
use std::time::Duration;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};

use crate::commands::EVENT_SETTINGS_CHANGED;
use crate::state::AppState;
use crate::windows::STUDIO_LABEL;

pub const TRAY_ID: &str = "afterglow-tray";

fn flow_is_active(settings: &ResolvedSettings) -> bool {
    settings.active_experience == LyricExperienceMode::Standard
        && (settings.flow_lyrics_enabled || settings.selected_engine == AnimationEngineKind::Flow)
}

fn pinned_style_is_active(settings: &ResolvedSettings, style: StyleID) -> bool {
    settings.active_experience == LyricExperienceMode::Standard
        && settings.selected_engine == AnimationEngineKind::Kinetic
        && !settings.flow_lyrics_enabled
        && settings.selected_style == style
}

fn select_pinned_style(settings: &mut ResolvedSettings, style: StyleID) {
    settings.selected_style = style;
    settings.selected_engine = AnimationEngineKind::Kinetic;
    settings.active_experience = LyricExperienceMode::Standard;
    settings.flow_lyrics_enabled = false;
}

fn toggle_flow_selection(settings: &mut ResolvedSettings) {
    if flow_is_active(settings) {
        settings.flow_lyrics_enabled = false;
        if settings.selected_engine == AnimationEngineKind::Flow {
            settings.selected_engine = AnimationEngineKind::Kinetic;
        }
    } else {
        settings.active_experience = LyricExperienceMode::Standard;
        settings.flow_lyrics_enabled = true;
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayMenuItemDto {
    pub id: String,
    pub label: String,
    pub enabled: bool,
    pub checked: bool,
}

/// Builds the exact menu item descriptors matching `AfterglowApp.menuNeedsUpdate`.
pub fn describe_tray_menu(app: &AppHandle) -> Vec<TrayMenuItemDto> {
    let Some(state) = app.try_state::<AppState>() else {
        return Vec::new();
    };
    let s = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let windows = state.windows.snapshot(app, s.overlay_enabled);
    let monitoring = state.player_monitoring_requested();

    let mut items = vec![
        TrayMenuItemDto {
            id: "open_studio".to_string(),
            label: "Open Afterglow Studio".to_string(),
            enabled: true,
            checked: false,
        },
        TrayMenuItemDto {
            id: "toggle_overlay".to_string(),
            label: if s.overlay_enabled {
                "Hide Unlocked Overlay".to_string()
            } else {
                "Show Unlocked Overlay".to_string()
            },
            enabled: true,
            checked: s.overlay_enabled,
        },
        TrayMenuItemDto {
            id: "toggle_flow".to_string(),
            label: if flow_is_active(&s) {
                "Show Style Preview".to_string()
            } else {
                "Show Flow Lyrics".to_string()
            },
            enabled: true,
            checked: flow_is_active(&s),
        },
        TrayMenuItemDto {
            id: "open_cinema".to_string(),
            label: "Open Cinema Mode".to_string(),
            enabled: true,
            checked: windows.cinema_open,
        },
        TrayMenuItemDto {
            id: "toggle_floating".to_string(),
            label: if windows.floating_open {
                "Hide Floating Lyrics".to_string()
            } else {
                "Show Floating Lyrics".to_string()
            },
            enabled: true,
            checked: windows.floating_open,
        },
        TrayMenuItemDto {
            id: "toggle_keep_awake".to_string(),
            label: if s.keep_awake {
                "Allow Display Sleep".to_string()
            } else {
                "Keep Display Awake".to_string()
            },
            enabled: true,
            checked: s.keep_awake,
        },
        TrayMenuItemDto {
            id: "toggle_player".to_string(),
            label: if monitoring {
                "Disconnect Player".to_string()
            } else {
                "Connect to Player".to_string()
            },
            enabled: true,
            checked: monitoring,
        },
    ];

    if s.pinned_styles.is_empty() {
        items.push(TrayMenuItemDto {
            id: "pinned_empty".to_string(),
            label: "Pinned Styles: Pin a style in the studio".to_string(),
            enabled: false,
            checked: false,
        });
    } else {
        for style in StyleID::ALL
            .iter()
            .copied()
            .filter(|st| s.pinned_styles.contains(st))
        {
            items.push(TrayMenuItemDto {
                id: format!("style:{}", style.raw_value()),
                label: format!("Pinned Styles / {}", style.raw_value()),
                enabled: true,
                checked: pinned_style_is_active(&s, style),
            });
        }
    }

    items.push(TrayMenuItemDto {
        id: "quit".to_string(),
        label: "Quit Afterglow".to_string(),
        enabled: true,
        checked: false,
    });
    items
}

/// A descriptor is a value-only snapshot; queue at most one refresh and
/// coalesce intermediate requests. Comparing it avoids replacing HMENU trees
/// on unrelated style, timing or visual slider changes.
enum TrayRefreshPlan {
    Stale,
    Unchanged,
    Replace(Vec<TrayMenuItemDto>),
}

struct TrayMenuRefresh {
    applied: Option<Vec<TrayMenuItemDto>>,
    desired: Vec<TrayMenuItemDto>,
    queued: bool,
    stopped: bool,
    requests: u64,
    replacements: u64,
}

impl TrayMenuRefresh {
    fn new(initial: Vec<TrayMenuItemDto>) -> Self {
        Self {
            applied: Some(initial.clone()),
            desired: initial,
            queued: false,
            stopped: false,
            requests: 0,
            replacements: 0,
        }
    }

    fn request(&mut self, desired: Vec<TrayMenuItemDto>) -> bool {
        if self.stopped {
            return false;
        }
        self.requests = self.requests.saturating_add(1);
        self.desired = desired;
        if self.queued || self.applied.as_ref() == Some(&self.desired) {
            return false;
        }
        self.queued = true;
        true
    }

    fn next(&mut self) -> Option<Vec<TrayMenuItemDto>> {
        if self.applied.as_ref() == Some(&self.desired) {
            self.queued = false;
            return None;
        }
        Some(self.desired.clone())
    }

    fn plan(&mut self, generation: u64, authoritative: Vec<TrayMenuItemDto>) -> TrayRefreshPlan {
        if self.stopped {
            self.queued = false;
            return TrayRefreshPlan::Unchanged;
        }
        if generation != self.requests {
            return TrayRefreshPlan::Stale;
        }
        self.desired = authoritative;
        match self.next() {
            Some(next) => TrayRefreshPlan::Replace(next),
            None => TrayRefreshPlan::Unchanged,
        }
    }

    /// If a newer request arrived while changing the menu, keep one queued
    /// refresh. Do not retry an unchanged failed request in a tight loop.
    fn complete(&mut self, attempted: Vec<TrayMenuItemDto>, success: bool) -> bool {
        if self.stopped {
            self.queued = false;
            return false;
        }
        let newer = self.desired != attempted;
        if success {
            self.applied = Some(attempted);
            self.replacements = self.replacements.saturating_add(1);
        }
        self.queued = (success || newer) && self.applied.as_ref() != Some(&self.desired);
        self.queued
    }
}

struct TrayMenuCache(Mutex<TrayMenuRefresh>);

/// Called once before native shutdown. Previously queued workers/GUI tasks
/// must not replace a tray menu while the Windows event loop tears down.
pub fn stop_menu_refresh(app: &AppHandle) {
    if let Some(cache) = app.try_state::<TrayMenuCache>() {
        let mut state = cache.0.lock().unwrap_or_else(|e| e.into_inner());
        state.stopped = true;
        state.queued = false;
    }
}

/// Isolated native QA uses these counters to prove identical descriptors do
/// not allocate/replace a Windows tray menu on every settings save.
pub fn refresh_counts(app: &AppHandle) -> Option<(u64, u64, bool)> {
    let cache = app.try_state::<TrayMenuCache>()?;
    let state = cache.0.lock().unwrap_or_else(|e| e.into_inner());
    Some((state.requests, state.replacements, state.queued))
}

fn build_native_menu(
    app: &AppHandle,
    items: &[TrayMenuItemDto],
) -> Result<Menu<tauri::Wry>, tauri::Error> {
    let menu = Menu::new(app)?;
    // Render exactly the descriptor that will be recorded as applied, rather
    // than re-reading mutable settings halfway through native menu creation.
    for item in items.iter().filter(|item| {
        item.id != "quit" && item.id != "pinned_empty" && !item.id.starts_with("style:")
    }) {
        menu.append(&MenuItem::with_id(
            app,
            item.id.as_str(),
            item.label.as_str(),
            item.enabled,
            None::<&str>,
        )?)?;
        if item.id == "open_studio" {
            menu.append(&PredefinedMenuItem::separator(app)?)?;
        }
    }
    let pinned_sub = Submenu::new(app, "Pinned Styles", true)?;
    for item in items {
        if item.id == "pinned_empty" {
            pinned_sub.append(&MenuItem::with_id(
                app,
                "pinned_empty",
                "Pin a style in the studio",
                false,
                None::<&str>,
            )?)?;
        } else if let Some(raw_style) = item.id.strip_prefix("style:") {
            pinned_sub.append(&CheckMenuItem::with_id(
                app,
                item.id.as_str(),
                raw_style,
                item.enabled,
                item.checked,
                None::<&str>,
            )?)?;
        }
    }
    menu.append(&pinned_sub)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    if let Some(item) = items.iter().find(|item| item.id == "quit") {
        menu.append(&MenuItem::with_id(
            app,
            item.id.as_str(),
            item.label.as_str(),
            item.enabled,
            Some("Ctrl+Q"),
        )?)?;
    }
    Ok(menu)
}

fn clear_queued_refresh(app: &AppHandle, error: String) {
    if let Some(cache) = app.try_state::<TrayMenuCache>() {
        cache.0.lock().unwrap_or_else(|e| e.into_inner()).queued = false;
    }
    if let Some(state) = app.try_state::<AppState>() {
        state.log_warn("tray", error);
    }
}

fn apply_tray_refresh(app: &AppHandle, generation: u64, authoritative: Vec<TrayMenuItemDto>) {
    let Some(cache) = app.try_state::<TrayMenuCache>() else {
        return;
    };
    let plan = cache
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .plan(generation, authoritative);
    let next = match plan {
        TrayRefreshPlan::Stale => {
            schedule_tray_refresh(app);
            return;
        }
        TrayRefreshPlan::Unchanged => return,
        TrayRefreshPlan::Replace(next) => next,
    };
    // This function runs entirely on the Windows GUI thread. Never hold our
    // cache mutex while constructing, attaching or dropping native menu handles.
    let result = if let Some(tray) = app.tray_by_id(TRAY_ID) {
        build_native_menu(app, &next).and_then(|menu| tray.set_menu(Some(menu)))
    } else {
        cache.0.lock().unwrap_or_else(|e| e.into_inner()).queued = false;
        return;
    };
    if let Err(ref error) = result {
        if let Some(state) = app.try_state::<AppState>() {
            state.log_warn("tray", format!("Refresh tray menu: {error}"));
        }
    }
    let again = {
        let mut state = cache.0.lock().unwrap_or_else(|e| e.into_inner());
        let again = state.complete(next, result.is_ok());
        if !state.stopped && state.requests != generation {
            state.queued = true;
            true
        } else {
            again
        }
    };
    if again {
        schedule_tray_refresh(app);
    }
}

fn schedule_tray_refresh(app: &AppHandle) {
    let handle = app.clone();
    let spawned = std::thread::Builder::new()
        .name("afterglow-tray-refresh".into())
        .spawn(move || {
            // Leave the current tray-menu callback and combine bursts of
            // settings saves before replacing a native menu tree.
            std::thread::sleep(Duration::from_millis(40));
            let Some(cache) = handle.try_state::<TrayMenuCache>() else {
                return;
            };
            let generation = {
                let state = cache.0.lock().unwrap_or_else(|e| e.into_inner());
                if state.stopped {
                    return;
                }
                state.requests
            };
            // Resolve the current state on the worker, not while the GUI
            // callback holds any runtime or menu resource.
            let authoritative = describe_tray_menu(&handle);
            let gui_app = handle.clone();
            if let Err(error) = handle
                .run_on_main_thread(move || apply_tray_refresh(&gui_app, generation, authoritative))
            {
                clear_queued_refresh(&handle, format!("Schedule tray refresh: {error}"));
            }
        });
    if let Err(error) = spawned {
        clear_queued_refresh(app, format!("Start tray refresh worker: {error}"));
    }
}

pub fn install_tray(app: &AppHandle) -> Result<(), String> {
    let initial = describe_tray_menu(app);
    let menu =
        build_native_menu(app, &initial).map_err(|e| format!("Failed to build tray menu: {e}"))?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("Afterglow lyric studio")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_studio(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| {
            handle_menu_event(app, event.id().as_ref());
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder
        .build(app)
        .map_err(|e| format!("Failed to install Windows system tray icon: {e}"))?;
    app.manage(TrayMenuCache(Mutex::new(TrayMenuRefresh::new(initial))));

    if let Some(state) = app.try_state::<AppState>() {
        state.set_tray_active(true);
        state.log_info("tray", "Windows system tray installed");
    }
    Ok(())
}

pub fn rebuild_tray_menu(app: &AppHandle) {
    let Some(cache) = app.try_state::<TrayMenuCache>() else {
        return;
    };
    let desired = describe_tray_menu(app);
    let queue = cache
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .request(desired);
    if queue {
        schedule_tray_refresh(app);
    }
}

pub fn show_studio(app: &AppHandle) {
    if let Some(studio) = app.get_webview_window(STUDIO_LABEL) {
        let _ = studio.unminimize();
        let _ = studio.show();
        let _ = studio.set_focus();
    }
}

fn handle_menu_event(app: &AppHandle, id: &str) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };

    if let Some(raw_style) = id.strip_prefix("style:") {
        if let Some(style) = StyleID::from_raw(raw_style) {
            let persisted = {
                let mut guard = state.settings.lock().unwrap_or_else(|e| e.into_inner());
                select_pinned_style(&mut guard, style);
                let _ = state.persist_settings(&guard);
                guard.to_persisted()
            };
            let _ = app.emit(EVENT_SETTINGS_CHANGED, persisted);
            rebuild_tray_menu(app);
        }
        return;
    }

    match id {
        "open_studio" => show_studio(app),
        "toggle_overlay" => {
            let worker = app.clone();
            std::thread::spawn(move || {
                if let Some(state) = worker.try_state::<AppState>() {
                    let resolved = {
                        let mut guard = state.settings.lock().unwrap_or_else(|e| e.into_inner());
                        guard.overlay_enabled = !guard.overlay_enabled;
                        let _ = state.persist_settings(&guard);
                        guard.clone()
                    };
                    if state.windows.sync_overlays(&worker, &resolved).is_ok() {
                        let _ = worker.emit(EVENT_SETTINGS_CHANGED, resolved.to_persisted());
                    }
                }
                rebuild_tray_menu(&worker);
            });
        }
        "toggle_flow" => {
            let persisted = {
                let mut guard = state.settings.lock().unwrap_or_else(|e| e.into_inner());
                toggle_flow_selection(&mut guard);
                let _ = state.persist_settings(&guard);
                guard.to_persisted()
            };
            let _ = app.emit(EVENT_SETTINGS_CHANGED, persisted);
            rebuild_tray_menu(app);
        }
        "open_cinema" => {
            // The tray handler runs on the native event loop. Opening a
            // WebView2 child here synchronously can deadlock on Windows.
            let worker_app = app.clone();
            std::thread::spawn(move || {
                if let Some(state) = worker_app.try_state::<AppState>() {
                    let oe = state
                        .settings
                        .lock()
                        .map(|s| s.overlay_enabled)
                        .unwrap_or(false);
                    if let Err(error) = state.windows.toggle_cinema(&worker_app, None, oe) {
                        state.log_warn("windows", error);
                    }
                }
                rebuild_tray_menu(&worker_app);
            });
        }
        "toggle_floating" => {
            let worker = app.clone();
            std::thread::spawn(move || {
                if let Some(state) = worker.try_state::<AppState>() {
                    let oe = state
                        .settings
                        .lock()
                        .map(|s| s.overlay_enabled)
                        .unwrap_or(false);
                    if let Err(error) = state.windows.toggle_floating(&worker, oe) {
                        state.log_warn("windows", error);
                    }
                }
                rebuild_tray_menu(&worker);
            });
        }
        "toggle_keep_awake" => {
            let (persisted, enabled) = {
                let mut guard = state.settings.lock().unwrap_or_else(|e| e.into_inner());
                guard.keep_awake = !guard.keep_awake;
                let _ = state.persist_settings(&guard);
                (guard.to_persisted(), guard.keep_awake)
            };
            afterglow_platform_win::set_keep_display_awake(enabled);
            let _ = app.emit(EVENT_SETTINGS_CHANGED, persisted);
            rebuild_tray_menu(app);
        }
        "toggle_player" => {
            if let Err(error) = state.toggle_player_monitoring() {
                state.log_warn("gsmtc", error);
            }
            let _ = app.emit(
                crate::playback::EVENT_PLAYBACK_CHANGED,
                state.playback.snapshot_live(),
            );
            rebuild_tray_menu(app);
        }
        "quit" => {
            // RunEvent::ExitRequested owns the single shutdown transaction.
            // Do not tear down native windows twice while WebView2 is closing.
            if let Some(tray) = app.tray_by_id(TRAY_ID) {
                let _ = tray.set_visible(false);
            }
            state.log_info("lifecycle", "Quit Afterglow selected from tray");
            app.exit(0);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn descriptor(label: &str) -> Vec<TrayMenuItemDto> {
        vec![TrayMenuItemDto {
            id: "toggle_player".into(),
            label: label.into(),
            enabled: true,
            checked: false,
        }]
    }

    #[test]
    fn equivalent_menu_requests_do_not_rebuild_native_handles() {
        let original = descriptor("Connect");
        let mut cache = TrayMenuRefresh::new(original.clone());
        for _ in 0..500 {
            assert!(!cache.request(original.clone()));
        }
        assert!(cache.next().is_none());
        assert_eq!(cache.requests, 500);
        assert_eq!(cache.replacements, 0);
    }

    #[test]
    fn burst_and_inflight_refresh_apply_latest_descriptor_only() {
        let original = descriptor("Connect");
        let mut cache = TrayMenuRefresh::new(original.clone());
        assert!(cache.request(descriptor("Disconnect")));
        for i in 0..500 {
            assert!(!cache.request(descriptor(&format!("Changed {i}"))));
        }
        let attempted = cache.next().unwrap();
        assert_eq!(attempted, descriptor("Changed 499"));
        assert!(!cache.request(original.clone()));
        assert!(cache.complete(attempted, true));
        let next = cache.next().unwrap();
        assert_eq!(next, original);
        assert!(!cache.complete(next.clone(), true));
        assert!(!cache.request(next));
        assert_eq!(cache.replacements, 2);
    }

    #[test]
    fn stale_snapshots_never_replace_current_authoritative_menu() {
        let mut cache = TrayMenuRefresh::new(descriptor("Connect"));
        assert!(cache.request(descriptor("Disconnect")));
        let generation = cache.requests;
        assert!(!cache.request(descriptor("stale caller")));
        assert!(matches!(
            cache.plan(generation, descriptor("Disconnect")),
            TrayRefreshPlan::Stale
        ));
        let generation = cache.requests;
        let authoritative = descriptor("Connect");
        assert!(matches!(
            cache.plan(generation, authoritative),
            TrayRefreshPlan::Unchanged
        ));
        assert_eq!(cache.replacements, 0);
        assert!(!cache.queued);
    }

    #[test]
    fn shutdown_discards_queued_refresh_and_new_requests() {
        let mut cache = TrayMenuRefresh::new(descriptor("Connect"));
        assert!(cache.request(descriptor("Disconnect")));
        let generation = cache.requests;
        cache.stopped = true;
        assert!(matches!(
            cache.plan(generation, descriptor("Disconnect")),
            TrayRefreshPlan::Unchanged
        ));
        assert!(!cache.request(descriptor("Connect")));
        assert!(!cache.queued);
        assert_eq!(cache.replacements, 0);
    }

    #[test]
    fn failed_refresh_retries_only_on_a_new_request() {
        let mut cache = TrayMenuRefresh::new(descriptor("Connect"));
        assert!(cache.request(descriptor("Disconnect")));
        let attempted = cache.next().unwrap();
        assert!(!cache.complete(attempted.clone(), false));
        assert!(cache.request(attempted));
    }

    #[test]
    fn tray_visual_transitions_match_studio() {
        let mut settings = ResolvedSettings {
            selected_engine: AnimationEngineKind::Presets,
            active_experience: LyricExperienceMode::NotificationFlow,
            flow_lyrics_enabled: true,
            ..ResolvedSettings::default()
        };
        let style = StyleID::ALL[0];
        select_pinned_style(&mut settings, style);
        assert!(pinned_style_is_active(&settings, style));
        settings.selected_engine = AnimationEngineKind::Presets;
        toggle_flow_selection(&mut settings);
        assert!(flow_is_active(&settings));
        toggle_flow_selection(&mut settings);
        assert!(!flow_is_active(&settings));
        assert_eq!(settings.selected_engine, AnimationEngineKind::Presets);
        settings.selected_engine = AnimationEngineKind::Flow;
        toggle_flow_selection(&mut settings);
        assert!(!flow_is_active(&settings));
        assert_eq!(settings.selected_engine, AnimationEngineKind::Kinetic);
        settings.active_experience = LyricExperienceMode::KineticTypography;
        toggle_flow_selection(&mut settings);
        assert!(flow_is_active(&settings));
        assert_eq!(settings.active_experience, LyricExperienceMode::Standard);
    }
}
