//! Centralized window coordinator for Afterglow Desktop.
//!
//! Manages lifecycle, placement, Win32 overlay styles, duplicate prevention,
//! and cross-window state synchronization for:
//! - `studio` (main 1240x825 window)
//! - `settings` (540x600 Preferences window)
//! - `overlay-*` (one borderless click-through always-on-top panel per selected monitor)
//! - `floating` (460x176 min 300x112 draggable borderless always-on-top mini-player)
//! - `cinema` (black-canvas fullscreen visualizer with local keyboard controls)

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

use afterglow_core::models::OverlayPlacement;
use afterglow_core::settings::ResolvedSettings;
use afterglow_platform_win::{
    apply_overlay_ex_styles, foreground_window_hwnd, is_window_visible, mouse_capture_for_window,
    read_window_ex_style, root_window_at_point, root_window_hwnd, show_overlay_noactivate,
    window_at_point, window_dpi,
};
use serde::Serialize;
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Monitor, PhysicalPosition,
    PhysicalSize, WebviewUrl, WebviewWindowBuilder, WindowEvent,
};

pub const STUDIO_LABEL: &str = "studio";
pub const SETTINGS_LABEL: &str = "settings";
pub const FLOATING_LABEL: &str = "floating";
pub const CINEMA_LABEL: &str = "cinema";
pub const EVENT_WINDOWS_CHANGED: &str = "afterglow://windows-changed";
pub const EVENT_DISPLAY_CHANGED: &str = "afterglow://display-changed";
pub const EVENT_CINEMA_CLOSE_ERROR: &str = "afterglow://cinema-close-error";

const FULLSCREEN_QA_INIT_SCRIPT: &str = r#"
window.__agNativeFullscreenQaTrace = (stage, details) => {
    try {
        return window.__TAURI_INTERNALS__
            .invoke('fullscreen_qa_trace', { stage, details }).catch(() => {});
    } catch (_) { return Promise.resolve(); }
};
"#;

const WS_EX_LAYERED: u32 = 0x0008_0000;
const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
const WS_EX_TOPMOST: u32 = 0x0000_0008;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_APPWINDOW: u32 = 0x0004_0000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayWindowVerification {
    pub label: String,
    pub display_id: String,
    pub ex_style_hex: String,
    pub has_layered: bool,
    pub has_transparent_click_through: bool,
    pub has_topmost: bool,
    pub has_noactivate: bool,
    pub has_toolwindow: bool,
    pub appwindow_cleared: bool,
    pub physical_x: i32,
    pub physical_y: i32,
    pub physical_width: u32,
    pub physical_height: u32,
    pub scale_factor: f64,
    pub window_dpi: u32,
    pub overlay_hwnd: String,
    pub window_from_point_hwnd: String,
    pub click_through_passed: bool,
    pub sampled_points_passed: bool,
    pub visible: bool,
    pub no_mouse_capture: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowStateDto {
    pub settings_open: bool,
    pub floating_open: bool,
    pub cinema_open: bool,
    pub studio_fullscreen: bool,
    pub overlay_enabled: bool,
    pub overlay_count: usize,
    pub overlay_labels: Vec<String>,
    pub overlay_display_ids: Vec<String>,
    pub last_overlay_stole_focus: bool,
}

#[derive(Default)]
struct InnerCoordinator {
    /// Maps sanitized monitor device name -> window label (`overlay-<n>`).
    overlays: HashMap<String, String>,
    next_overlay_seq: usize,
    last_overlay_stole_focus: bool,
}

pub struct WindowCoordinator {
    inner: Mutex<InnerCoordinator>,
    shutting_down: AtomicBool,
    /// Serializes native Cinema transitions from Studio, tray and QA workers.
    /// Never acquire this lock from the Windows WebView/UI thread.
    settings_transition: Mutex<()>,
    settings_closing: AtomicBool,
    settings_generation: AtomicU64,
    cinema_transition: Mutex<()>,
    cinema_closing: AtomicBool,
    studio_fullscreen: AtomicBool,
    floating_transition: Mutex<()>,
    floating_closing: AtomicBool,
    overlay_transition: Mutex<()>,
}

impl Default for WindowCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowCoordinator {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(InnerCoordinator::default()),
            shutting_down: AtomicBool::new(false),
            settings_transition: Mutex::new(()),
            settings_closing: AtomicBool::new(false),
            settings_generation: AtomicU64::new(0),
            cinema_transition: Mutex::new(()),
            cinema_closing: AtomicBool::new(false),
            studio_fullscreen: AtomicBool::new(false),
            floating_transition: Mutex::new(()),
            floating_closing: AtomicBool::new(false),
            overlay_transition: Mutex::new(()),
        }
    }

    pub fn snapshot(&self, app: &AppHandle, overlay_enabled: bool) -> WindowStateDto {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut overlay_labels: Vec<String> = guard.overlays.values().cloned().collect();
        overlay_labels.sort();
        let mut overlay_display_ids: Vec<String> = guard.overlays.keys().cloned().collect();
        overlay_display_ids.sort();
        WindowStateDto {
            settings_open: app.get_webview_window(SETTINGS_LABEL).is_some(),
            floating_open: app.get_webview_window(FLOATING_LABEL).is_some(),
            cinema_open: app.get_webview_window(CINEMA_LABEL).is_some(),
            studio_fullscreen: self.studio_fullscreen.load(Ordering::Acquire),
            overlay_enabled,
            overlay_count: overlay_labels.len(),
            overlay_labels,
            overlay_display_ids,
            last_overlay_stole_focus: guard.last_overlay_stole_focus,
        }
    }

    pub fn emit_state(&self, app: &AppHandle, overlay_enabled: bool) {
        let state = self.snapshot(app, overlay_enabled);
        let _ = app.emit(EVENT_WINDOWS_CHANGED, state);
    }

    /// Settings uses the same worker/true native close discipline as Cinema
    /// and Floating; no WebView controller is destroyed in its own IPC.
    pub fn toggle_settings(&self, app: &AppHandle, overlay_enabled: bool) -> Result<(), String> {
        let _transition = self
            .settings_transition
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if self.shutting_down.load(Ordering::Acquire) {
            return Err("Afterglow is shutting down".into());
        }
        if self.settings_closing.load(Ordering::Acquire) {
            return Err("Preferences are already closing".into());
        }
        if app.get_webview_window(SETTINGS_LABEL).is_some() {
            self.settings_closing.store(true, Ordering::Release);
            let result = self.close_settings_inner(app, overlay_enabled);
            self.settings_closing.store(false, Ordering::Release);
            result
        } else {
            self.open_settings_inner(app, overlay_enabled)
        }
    }

    pub fn open_settings(&self, app: &AppHandle, overlay_enabled: bool) -> Result<(), String> {
        let _transition = self
            .settings_transition
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if self.settings_closing.load(Ordering::Acquire) {
            return Err("Preferences are already closing".into());
        }
        self.open_settings_inner(app, overlay_enabled)
    }

    fn open_settings_inner(&self, app: &AppHandle, overlay_enabled: bool) -> Result<(), String> {
        if self.shutting_down.load(Ordering::Acquire) {
            return Err("Afterglow is shutting down".into());
        }
        if let Some(existing) = app.get_webview_window(SETTINGS_LABEL) {
            let _ = existing.show();
            let _ = existing.set_focus();
            return Ok(());
        }

        let mut builder = WebviewWindowBuilder::new(
            app,
            SETTINGS_LABEL,
            WebviewUrl::App("index.html?view=settings".into()),
        )
        .title("Afterglow Preferences")
        .inner_size(540.0, 600.0)
        .min_inner_size(460.0, 440.0)
        .resizable(true)
        .center();
        if crate::fullscreen_qa_enabled(app) {
            builder = builder.initialization_script(FULLSCREEN_QA_INIT_SCRIPT);
        }
        let win = builder
            .build()
            .map_err(|e| format!("Failed to create settings window: {e}"))?;
        if self.shutting_down.load(Ordering::Acquire) {
            let _ = win.hide();
            let _ = win.close();
            return Err("Afterglow is shutting down".into());
        }
        let generation = self
            .settings_generation
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1);

        let app_clone = app.clone();
        win.on_window_event(move |ev| match ev {
            WindowEvent::Destroyed => {
                let worker = app_clone.clone();
                std::thread::spawn(move || {
                    if let Some(state) = worker.try_state::<crate::state::AppState>() {
                        if state.windows.shutting_down.load(Ordering::Acquire)
                            || state.windows.settings_closing.load(Ordering::Acquire)
                        {
                            return;
                        }
                        let _transition = state
                            .windows
                            .settings_transition
                            .lock()
                            .unwrap_or_else(|e| e.into_inner());
                        // An OS close of an old Preferences instance must not
                        // publish stale state for a newly opened one.
                        if state.windows.shutting_down.load(Ordering::Acquire)
                            || state.windows.settings_closing.load(Ordering::Acquire)
                            || state.windows.settings_generation.load(Ordering::Acquire)
                                != generation
                        {
                            return;
                        }
                        if let Err(error) = state.windows.wait_settings_teardown(&worker) {
                            state.log_warn("windows", error);
                            return;
                        }
                        let oe = state
                            .settings
                            .lock()
                            .map(|s| s.overlay_enabled)
                            .unwrap_or(false);
                        state.windows.emit_state(&worker, oe);
                    }
                });
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                let _ = app_clone.emit(EVENT_DISPLAY_CHANGED, scale_factor);
            }
            _ => {}
        });

        self.emit_state(app, overlay_enabled);
        Ok(())
    }

    pub fn request_settings_close(&self, app: &AppHandle) -> Result<(), String> {
        let _transition = self
            .settings_transition
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if app.get_webview_window(SETTINGS_LABEL).is_none()
            || self.settings_closing.swap(true, Ordering::AcqRel)
        {
            return Ok(());
        }
        let worker_app = app.clone();
        let spawned = std::thread::Builder::new()
            .name("afterglow-settings-close".into())
            .spawn(move || {
                // Let the originating Preferences IPC return before closing.
                std::thread::sleep(std::time::Duration::from_millis(150));
                if let Some(state) = worker_app.try_state::<crate::state::AppState>() {
                    let _transition = state
                        .windows
                        .settings_transition
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    let oe = state
                        .settings
                        .lock()
                        .map(|s| s.overlay_enabled)
                        .unwrap_or(false);
                    if let Err(error) = state.windows.close_settings_inner(&worker_app, oe) {
                        state.log_warn("windows", error);
                    }
                    state
                        .windows
                        .settings_closing
                        .store(false, Ordering::Release);
                }
            });
        if let Err(error) = spawned {
            self.settings_closing.store(false, Ordering::Release);
            return Err(format!("Start Preferences close worker: {error}"));
        }
        Ok(())
    }

    // Worker-only close for Studio toggles and legacy screenshot QA.
    pub fn close_settings(&self, app: &AppHandle, overlay_enabled: bool) -> Result<(), String> {
        let _transition = self
            .settings_transition
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if self.settings_closing.swap(true, Ordering::AcqRel) {
            return Err("Preferences are already closing".into());
        }
        let result = self.close_settings_inner(app, overlay_enabled);
        self.settings_closing.store(false, Ordering::Release);
        result
    }

    fn close_settings_inner(&self, app: &AppHandle, overlay_enabled: bool) -> Result<(), String> {
        if let Some(win) = app.get_webview_window(SETTINGS_LABEL) {
            win.close().map_err(|e| format!("Close Preferences: {e}"))?;
            drop(win);
            self.wait_settings_teardown(app)?;
        }
        self.emit_state(app, overlay_enabled);
        Ok(())
    }

    fn wait_settings_teardown(&self, app: &AppHandle) -> Result<(), String> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while app.get_webview_window(SETTINGS_LABEL).is_some()
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        if app.get_webview_window(SETTINGS_LABEL).is_some() {
            return Err("Preferences are still closing; try again shortly".into());
        }
        // Avoid dispatching a new WebView operation reentrantly while Wry
        // releases native controller resources for the removed label.
        let (tx, rx) = std::sync::mpsc::channel();
        app.run_on_main_thread(move || {
            let _ = tx.send(());
        })
        .map_err(|error| format!("Schedule Preferences teardown check: {error}"))?;
        rx.recv_timeout(std::time::Duration::from_secs(8))
            .map_err(|error| format!("Wait for Preferences teardown: {error}"))?;
        Ok(())
    }

    /// Like Cinema, create or destroy WebView2 children only off the native UI thread.
    pub fn toggle_floating(&self, app: &AppHandle, overlay_enabled: bool) -> Result<(), String> {
        let _transition = self
            .floating_transition
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if self.floating_closing.load(Ordering::Acquire) {
            return Err("Floating lyrics are already closing".into());
        }
        if app.get_webview_window(FLOATING_LABEL).is_some() {
            self.floating_closing.store(true, Ordering::Release);
            let result = self.close_floating_verified(app, overlay_enabled);
            self.floating_closing.store(false, Ordering::Release);
            result
        } else {
            self.open_floating(app, overlay_enabled)
        }
    }

    pub fn request_floating_close(&self, app: &AppHandle) -> Result<(), String> {
        let _transition = self
            .floating_transition
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if app.get_webview_window(FLOATING_LABEL).is_none()
            || self.floating_closing.swap(true, Ordering::AcqRel)
        {
            return Ok(());
        }
        let worker_app = app.clone();
        let spawned = std::thread::Builder::new()
            .name("afterglow-floating-close".into())
            .spawn(move || {
                // Let the close button's WebView IPC return before destruction.
                std::thread::sleep(std::time::Duration::from_millis(150));
                if let Some(state) = worker_app.try_state::<crate::state::AppState>() {
                    let _transition = state
                        .windows
                        .floating_transition
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    let oe = state
                        .settings
                        .lock()
                        .map(|s| s.overlay_enabled)
                        .unwrap_or(false);
                    if let Err(error) = state.windows.close_floating_verified(&worker_app, oe) {
                        state.log_warn("windows", error);
                    }
                    state
                        .windows
                        .floating_closing
                        .store(false, Ordering::Release);
                    crate::tray::rebuild_tray_menu(&worker_app);
                }
            });
        if let Err(error) = spawned {
            self.floating_closing.store(false, Ordering::Release);
            return Err(format!("Start floating close worker: {error}"));
        }
        Ok(())
    }

    pub fn open_floating(&self, app: &AppHandle, overlay_enabled: bool) -> Result<(), String> {
        if self.shutting_down.load(Ordering::Acquire) {
            return Err("Afterglow is shutting down".into());
        }
        if let Some(existing) = app.get_webview_window(FLOATING_LABEL) {
            let _ = existing.show();
            return Ok(());
        }

        let width = 460.0_f64;
        let height = 176.0_f64;
        let (x, y) = primary_floating_origin(app, width, height);

        let mut builder = WebviewWindowBuilder::new(
            app,
            FLOATING_LABEL,
            WebviewUrl::App("index.html?view=floating".into()),
        )
        .title("Afterglow Floating Lyrics")
        .inner_size(width, height)
        .min_inner_size(300.0, 112.0)
        .max_inner_size(700.0, 260.0)
        .position(x, y)
        .transparent(true)
        .decorations(false)
        .always_on_top(true)
        .resizable(true)
        .shadow(false)
        .skip_taskbar(true)
        .focused(false);
        if crate::fullscreen_qa_enabled(app) {
            builder = builder.initialization_script(FULLSCREEN_QA_INIT_SCRIPT);
        }
        let win = builder
            .build()
            .map_err(|e| format!("Failed to create floating mini-player: {e}"))?;
        if self.shutting_down.load(Ordering::Acquire) {
            let _ = win.hide();
            let _ = win.close();
            return Err("Afterglow is shutting down".into());
        }

        // The interactive mini-player may own input only inside its bounded
        // rectangle; never leave a suspicious native window floating above the desktop.
        let verify = (|| -> Result<(), String> {
            let raw = win.hwnd().map_err(|e| e.to_string())?.0 as isize;
            let size = win.outer_size().map_err(|e| e.to_string())?;
            let scale = win.scale_factor().map_err(|e| e.to_string())?;
            if !scale.is_finite()
                || scale <= 0.0
                || size.width == 0
                || size.height == 0
                || f64::from(size.width) > 480.0 * scale
                || f64::from(size.height) > 200.0 * scale
                || !window_owns_no_capture(raw)
            {
                return Err("Floating lyrics initial geometry or mouse capture was unsafe".into());
            }
            Ok(())
        })();
        if let Err(error) = verify {
            let _ = win.hide();
            let _ = win.close();
            return Err(error);
        }

        let app_clone = app.clone();
        win.on_window_event(move |ev| match ev {
            WindowEvent::Destroyed => {
                let worker = app_clone.clone();
                std::thread::spawn(move || {
                    if let Some(state) = worker.try_state::<crate::state::AppState>() {
                        if state.windows.shutting_down.load(Ordering::Acquire) {
                            return;
                        }
                        let oe = state
                            .settings
                            .lock()
                            .map(|s| s.overlay_enabled)
                            .unwrap_or(false);
                        state.windows.emit_state(&worker, oe);
                    }
                });
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                let _ = app_clone.emit(EVENT_DISPLAY_CHANGED, scale_factor);
            }
            _ => {}
        });

        self.emit_state(app, overlay_enabled);
        Ok(())
    }

    pub fn close_floating(&self, app: &AppHandle, overlay_enabled: bool) {
        if let Some(win) = app.get_webview_window(FLOATING_LABEL) {
            let _ = win.hide();
            let _ = win.close();
        }
        self.emit_state(app, overlay_enabled);
    }

    // Runtime callers execute on a worker. Hide immediately, then confirm
    // destruction before publishing a successful floating close transition.
    fn close_floating_verified(
        &self,
        app: &AppHandle,
        overlay_enabled: bool,
    ) -> Result<(), String> {
        if let Some(win) = app.get_webview_window(FLOATING_LABEL) {
            // Even if hiding fails, continue with native close.
            let _ = win.hide();
            win.close()
                .map_err(|e| format!("Close floating lyrics: {e}"))?;
            drop(win);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
            while app.get_webview_window(FLOATING_LABEL).is_some()
                && std::time::Instant::now() < deadline
            {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if app.get_webview_window(FLOATING_LABEL).is_some() {
                return Err(
                    "Floating lyrics are hidden but still closing; try again shortly".into(),
                );
            }
        }
        self.emit_state(app, overlay_enabled);
        Ok(())
    }

    /// Make the existing Studio window fullscreen without changing its
    /// Listening Room/Cinema DOM. Never call this from the GUI event loop:
    /// set_fullscreen and the native result are dispatched through Tauri.
    pub fn set_studio_fullscreen(
        &self,
        app: &AppHandle,
        fullscreen: bool,
        overlay_enabled: bool,
    ) -> Result<(), String> {
        let _transition = self
            .cinema_transition
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if self.shutting_down.load(Ordering::Acquire) {
            return Err("Afterglow is shutting down".into());
        }
        if fullscreen
            && (self.cinema_closing.load(Ordering::Acquire)
                || app.get_webview_window(CINEMA_LABEL).is_some())
        {
            return Err("Close Cinema before making Studio fullscreen".into());
        }
        let studio = app
            .get_webview_window(STUDIO_LABEL)
            .ok_or("Studio window is unavailable")?;
        let current = studio
            .is_fullscreen()
            .map_err(|e| format!("Read Studio fullscreen: {e}"))?;
        self.studio_fullscreen.store(current, Ordering::Release);
        if current != fullscreen {
            studio
                .set_fullscreen(fullscreen)
                .map_err(|e| format!("Set Studio fullscreen: {e}"))?;
        }
        // Windows fullscreen is asynchronous. Only publish what Tauri
        // actually reports, not an optimistic renderer-side boolean.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let actual = studio
                .is_fullscreen()
                .map_err(|e| format!("Confirm Studio fullscreen: {e}"))?;
            self.studio_fullscreen.store(actual, Ordering::Release);
            if actual == fullscreen {
                self.emit_state(app, overlay_enabled);
                return Ok(());
            }
            if std::time::Instant::now() >= deadline {
                self.emit_state(app, overlay_enabled);
                return Err("Studio fullscreen transition did not complete".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    }

    /// The caller must be on a worker thread: WebView2 window creation from a
    /// synchronous Tauri command or native event handler can deadlock on Windows.
    pub fn toggle_cinema(
        &self,
        app: &AppHandle,
        target_display_id: Option<&str>,
        overlay_enabled: bool,
    ) -> Result<(), String> {
        let _transition = self
            .cinema_transition
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if self.cinema_closing.load(Ordering::Acquire) {
            return Err("Cinema window is already closing".into());
        }
        if app.get_webview_window(CINEMA_LABEL).is_some() {
            self.cinema_closing.store(true, Ordering::Release);
            let result = self.close_cinema_inner(app, overlay_enabled);
            self.cinema_closing.store(false, Ordering::Release);
            result
        } else {
            self.open_cinema_inner(app, target_display_id, overlay_enabled)
        }
    }

    pub fn open_cinema(
        &self,
        app: &AppHandle,
        target_display_id: Option<&str>,
        overlay_enabled: bool,
    ) -> Result<(), String> {
        let _transition = self
            .cinema_transition
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if self.cinema_closing.load(Ordering::Acquire) {
            return Err("Cinema window is already closing".into());
        }
        self.open_cinema_inner(app, target_display_id, overlay_enabled)
    }

    fn open_cinema_inner(
        &self,
        app: &AppHandle,
        target_display_id: Option<&str>,
        overlay_enabled: bool,
    ) -> Result<(), String> {
        if self.shutting_down.load(Ordering::Acquire) {
            return Err("Afterglow is shutting down".into());
        }
        if self.studio_fullscreen.load(Ordering::Acquire) {
            return Err("Exit Studio fullscreen before opening separate Cinema".into());
        }
        if let Some(existing) = app.get_webview_window(CINEMA_LABEL) {
            existing.show().map_err(|e| format!("Show Cinema: {e}"))?;
            existing
                .set_fullscreen(true)
                .map_err(|e| format!("Enter fullscreen: {e}"))?;
            existing
                .set_focus()
                .map_err(|e| format!("Focus Cinema: {e}"))?;
            self.emit_state(app, overlay_enabled);
            return Ok(());
        }

        // With no explicit display, use the Studio's current monitor like the
        // native Mac visualizer. Fall back to the primary monitor.
        let monitor = if target_display_id.is_some() {
            select_monitor(app, target_display_id)
        } else {
            app.get_webview_window(STUDIO_LABEL)
                .and_then(|studio| studio.current_monitor().ok().flatten())
                .or_else(|| select_monitor(app, None))
        };
        let (init_x, init_y, init_w, init_h) = monitor
            .as_ref()
            .map(|m| {
                let sf = m.scale_factor();
                let lw = m.size().width as f64 / sf;
                let lh = m.size().height as f64 / sf;
                let w = (lw * 0.86).min(1120.0);
                let h = (lh * 0.86).min(700.0);
                let x = m.position().x as f64 / sf + (lw - w) / 2.0;
                let y = m.position().y as f64 / sf + (lh - h) / 2.0;
                (x, y, w, h)
            })
            .unwrap_or((120.0, 80.0, 1120.0, 700.0));

        // Start with a visible, focused WebView2 host as native Swift does.
        // Created-hidden/unfocused WebView2 windows can silently lose page
        // evaluation/events after show (upstream Tauri issue #15652). Position
        // again using physical coordinates before entering native fullscreen.
        let builder = WebviewWindowBuilder::new(
            app,
            CINEMA_LABEL,
            WebviewUrl::App("index.html?view=cinema".into()),
        )
        .title("Afterglow Fullscreen")
        .inner_size(init_w, init_h)
        .position(init_x, init_y)
        .resizable(true)
        .decorations(false)
        .visible(true)
        .focused(true);
        // On the isolated native smoke run, the document-start reporter gives
        // independent boot evidence even if the eval channel is not yet ready.
        let builder = if crate::fullscreen_qa_enabled(app) {
            builder.initialization_script(FULLSCREEN_QA_INIT_SCRIPT)
        } else {
            builder
        };
        let win = builder
            .build()
            .map_err(|e| format!("Failed to create fullscreen cinema window: {e}"))?;
        if self.shutting_down.load(Ordering::Acquire) {
            let _ = win.hide();
            let _ = win.close();
            return Err("Afterglow is shutting down".into());
        }

        let app_clone = app.clone();
        win.on_window_event(move |ev| {
            if matches!(ev, WindowEvent::Destroyed) {
                // Tauri unregisters a destroyed window through its runtime
                // callback. Never focus another WebView or emit UI state
                // reentrantly while the WebView2 host is being torn down.
                let worker_app = app_clone.clone();
                std::thread::spawn(move || {
                    crate::trace_fullscreen_qa_native(
                        &worker_app,
                        "cinema-destroyed-event",
                        serde_json::json!({}),
                    );
                    if let Some(state) = worker_app.try_state::<crate::state::AppState>() {
                        if state.windows.shutting_down.load(Ordering::Acquire)
                            || state.windows.cinema_closing.load(Ordering::Acquire)
                        {
                            // A close transaction owns restoration already.
                            return;
                        }
                        let _transition = state
                            .windows
                            .cinema_transition
                            .lock()
                            .unwrap_or_else(|e| e.into_inner());
                        if state.windows.shutting_down.load(Ordering::Acquire)
                            || state.windows.cinema_closing.load(Ordering::Acquire)
                            || worker_app.get_webview_window(CINEMA_LABEL).is_some()
                        {
                            return;
                        }
                        let oe = state
                            .settings
                            .lock()
                            .map(|s| s.overlay_enabled)
                            .unwrap_or(false);
                        if let Err(error) =
                            state.windows.restore_studio_after_cinema(&worker_app, oe)
                        {
                            state.log_warn("windows", error);
                        }
                        crate::tray::rebuild_tray_menu(&worker_app);
                    }
                });
            }
        });

        let enter = || -> Result<(), String> {
            if let Some(m) = &monitor {
                let sf = m.scale_factor();
                let w = (init_w * sf).round() as u32;
                let h = (init_h * sf).round() as u32;
                let x = m.position().x + m.size().width.saturating_sub(w) as i32 / 2;
                let y = m.position().y + m.size().height.saturating_sub(h) as i32 / 2;
                win.set_position(PhysicalPosition::new(x, y))
                    .map_err(|e| format!("Place Cinema on display: {e}"))?;
            }
            win.show().map_err(|e| format!("Show Cinema: {e}"))?;
            win.set_fullscreen(true)
                .map_err(|e| format!("Enter fullscreen: {e}"))?;
            win.set_focus().map_err(|e| format!("Focus Cinema: {e}"))?;
            Ok(())
        };
        if let Err(error) = enter() {
            let _ = win.destroy();
            self.emit_state(app, overlay_enabled);
            return Err(error);
        }
        self.emit_state(app, overlay_enabled);
        Ok(())
    }

    /// A Cinema keyboard/Exit invocation originates in the very WebView2
    /// controller that must be closed. Acknowledge it before queuing the
    /// native close so that its outstanding IPC response cannot block teardown.
    pub fn request_cinema_close(&self, app: &AppHandle) -> Result<(), String> {
        let _transition = self
            .cinema_transition
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if app.get_webview_window(CINEMA_LABEL).is_none()
            || self.cinema_closing.swap(true, Ordering::AcqRel)
        {
            return Ok(());
        }
        let worker_app = app.clone();
        let spawned = std::thread::Builder::new()
            .name("afterglow-cinema-close".into())
            .spawn(move || {
                // Give the invoking WebView its IPC response before closing it.
                std::thread::sleep(std::time::Duration::from_millis(150));
                if let Some(state) = worker_app.try_state::<crate::state::AppState>() {
                    let result = {
                        let _transition = state
                            .windows
                            .cinema_transition
                            .lock()
                            .unwrap_or_else(|e| e.into_inner());
                        let oe = state
                            .settings
                            .lock()
                            .map(|s| s.overlay_enabled)
                            .unwrap_or(false);
                        let result = state.windows.close_cinema_inner(&worker_app, oe);
                        state.windows.cinema_closing.store(false, Ordering::Release);
                        result
                    };
                    match result {
                        Ok(()) => {
                            crate::trace_fullscreen_qa_native(
                                &worker_app,
                                "close-complete",
                                serde_json::json!({
                                    "cinemaOpen": worker_app.get_webview_window(CINEMA_LABEL).is_some()
                                }),
                            );
                            crate::tray::rebuild_tray_menu(&worker_app);
                        }
                        Err(error) => {
                            crate::trace_fullscreen_qa_native(
                                &worker_app,
                                "close-error",
                                serde_json::json!({"error": error}),
                            );
                            let _ = worker_app.emit_to(
                                CINEMA_LABEL,
                                EVENT_CINEMA_CLOSE_ERROR,
                                error.clone(),
                            );
                            state.log_warn("windows", error);
                        }
                    }
                }
            });
        if let Err(error) = spawned {
            self.cinema_closing.store(false, Ordering::Release);
            return Err(format!("Start Cinema close worker: {error}"));
        }
        Ok(())
    }

    pub fn close_cinema(&self, app: &AppHandle, overlay_enabled: bool) -> Result<(), String> {
        let _transition = self
            .cinema_transition
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if self.cinema_closing.swap(true, Ordering::AcqRel) {
            return Err("Cinema window is already closing".into());
        }
        let result = self.close_cinema_inner(app, overlay_enabled);
        self.cinema_closing.store(false, Ordering::Release);
        result
    }

    fn close_cinema_inner(&self, app: &AppHandle, overlay_enabled: bool) -> Result<(), String> {
        if let Some(win) = app.get_webview_window(CINEMA_LABEL) {
            // Cinema is an independent borderless fullscreen window. Native
            // close destroys it and restores the desktop without a redundant
            // set_fullscreen(false) resize/focus transition before destruction.
            win.close().map_err(|e| format!("Close Cinema: {e}"))?;
            drop(win);
            crate::trace_fullscreen_qa_native(app, "close-native-requested", serde_json::json!({}));
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(6);
            while app.get_webview_window(CINEMA_LABEL).is_some()
                && std::time::Instant::now() < deadline
            {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if app.get_webview_window(CINEMA_LABEL).is_some() {
                return Err("Cinema window is still closing; try again shortly".into());
            }
        }
        crate::trace_fullscreen_qa_native(app, "close-unregistered", serde_json::json!({}));
        self.restore_studio_after_cinema(app, overlay_enabled)
    }

    /// Queue an empty GUI-loop handoff before issuing Studio operations, so
    /// unregistering a label is not confused with completing Wry native teardown.
    fn restore_studio_after_cinema(
        &self,
        app: &AppHandle,
        overlay_enabled: bool,
    ) -> Result<(), String> {
        if self.shutting_down.load(Ordering::Acquire) {
            return Ok(());
        }
        let (tx, rx) = std::sync::mpsc::channel();
        app.run_on_main_thread(move || {
            let _ = tx.send(());
        })
        .map_err(|error| format!("Schedule Studio restore: {error}"))?;
        rx.recv_timeout(std::time::Duration::from_secs(2))
            .map_err(|error| format!("Wait for Cinema teardown: {error}"))?;
        if self.shutting_down.load(Ordering::Acquire) {
            return Ok(());
        }
        if let Some(studio) = app.get_webview_window(STUDIO_LABEL) {
            let _ = studio.unminimize();
            let _ = studio.show();
            let _ = studio.set_focus();
        }
        self.emit_state(app, overlay_enabled);
        Ok(())
    }

    /// Reconciles per-monitor click-through overlay windows against `ResolvedSettings`.
    /// Mirrors Swift `OverlayCoordinator.sync(model:)`.
    pub fn sync_overlays(
        &self,
        app: &AppHandle,
        settings: &ResolvedSettings,
    ) -> Result<(), String> {
        let _transition = self
            .overlay_transition
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if self.shutting_down.load(Ordering::Acquire) {
            return Err("Afterglow is shutting down".into());
        }
        crate::trace_fullscreen_qa_native(
            app,
            "overlay-sync-enter",
            serde_json::json!({"enabled": settings.overlay_enabled}),
        );
        let result = self.sync_overlays_inner(app, settings);
        if let Err(ref error) = result {
            crate::trace_fullscreen_qa_native(
                app,
                "overlay-sync-error",
                serde_json::json!({"error": error}),
            );
            // Fail closed: an overlay with unverified hit-testing must never
            // remain above the desktop or be restored at the next startup.
            self.close_all_overlays(app);
            // Normal app exit must not turn off a user's saved overlay choice.
            if self.shutting_down.load(Ordering::Acquire) {
                return result;
            }
            if let Some(state) = app.try_state::<crate::state::AppState>() {
                let mut guard = state.settings.lock().unwrap_or_else(|e| e.into_inner());
                guard.overlay_enabled = false;
                let _ = state.persist_settings(&guard);
                let persisted = guard.to_persisted();
                drop(guard);
                let _ = app.emit(crate::commands::EVENT_SETTINGS_CHANGED, persisted);
                state.log_warn("windows", error.clone());
            }
            self.emit_state(app, false);
        }
        result
    }

    fn sync_overlays_inner(
        &self,
        app: &AppHandle,
        settings: &ResolvedSettings,
    ) -> Result<(), String> {
        if !settings.overlay_enabled {
            self.close_all_overlays(app);
            self.emit_state(app, false);
            return Ok(());
        }

        let monitors = app.available_monitors().unwrap_or_default();
        if monitors.is_empty() {
            return Ok(());
        }

        let selected: Vec<Monitor> = if settings.display_ids.is_empty() {
            app.primary_monitor()
                .ok()
                .flatten()
                .into_iter()
                .chain(monitors.iter().take(1).cloned())
                .take(1)
                .collect()
        } else {
            let wanted: HashSet<&str> = settings.display_ids.iter().map(|s| s.as_str()).collect();
            let filtered: Vec<Monitor> = monitors
                .iter()
                .filter(|m| {
                    m.name()
                        .map(|n| wanted.contains(n.as_str()))
                        .unwrap_or(false)
                })
                .cloned()
                .collect();
            if filtered.is_empty() {
                monitors.iter().take(1).cloned().collect()
            } else {
                filtered
            }
        };

        let active_ids: HashSet<String> = selected
            .iter()
            .enumerate()
            .map(|(i, m)| monitor_id(m, i))
            .collect();

        // Remove overlays for deselected / disconnected monitors.
        let to_remove: Vec<(String, String)> = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let stale: Vec<String> = guard
                .overlays
                .keys()
                .filter(|k| !active_ids.contains(*k))
                .cloned()
                .collect();
            stale
                .into_iter()
                .filter_map(|k| guard.overlays.remove(&k).map(|v| (k, v)))
                .collect()
        };
        for (_, label) in to_remove {
            if let Some(win) = app.get_webview_window(&label) {
                let _ = win.hide();
                let _ = win.close();
            }
        }

        let mut stole_any_focus = false;

        for (idx, monitor) in selected.iter().enumerate() {
            let disp_id = monitor_id(monitor, idx);
            let (pos_x, pos_y, width, height) =
                compute_overlay_rect(monitor, settings.overlay_placement);

            let existing_label = {
                let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                guard.overlays.get(&disp_id).cloned()
            };

            let label = if let Some(lbl) = existing_label {
                lbl
            } else {
                let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                guard.next_overlay_seq += 1;
                let lbl = format!("overlay-{}", guard.next_overlay_seq);
                lbl
            };

            let mut created = false;
            let win = if let Some(existing) = app.get_webview_window(&label) {
                existing
            } else {
                let encoded_id = encode_query_param(&disp_id);
                let url = format!("index.html?view=overlay&monitor={encoded_id}");
                let mut builder =
                    WebviewWindowBuilder::new(app, &label, WebviewUrl::App(url.into()))
                        .title("Afterglow Overlay")
                        .inner_size(width, height)
                        .position(pos_x, pos_y)
                        .transparent(true)
                        .decorations(false)
                        .always_on_top(settings.overlay_always_on_top)
                        .skip_taskbar(true)
                        .shadow(false)
                        .resizable(false)
                        .focusable(false)
                        .focused(false)
                        .visible(false);
                if crate::fullscreen_qa_enabled(app) {
                    builder = builder.initialization_script(FULLSCREEN_QA_INIT_SCRIPT);
                }
                crate::trace_fullscreen_qa_native(
                    app,
                    "overlay-before-build",
                    serde_json::json!({"label": label}),
                );
                let w = builder
                    .build()
                    .map_err(|e| format!("Failed to create overlay window {label}: {e}"))?;
                crate::trace_fullscreen_qa_native(
                    app,
                    "overlay-after-build",
                    serde_json::json!({"label": label}),
                );
                created = true;
                w
            };

            // Register promptly so error cleanup can always destroy this window.
            self.inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .overlays
                .insert(disp_id.clone(), label.clone());

            let configure = (|| -> Result<(), String> {
                if self.shutting_down.load(Ordering::Acquire) {
                    return Err("Afterglow is shutting down".into());
                }
                // Newly created overlays are hidden until native click-through
                // and non-activation flags are applied and checked.
                win.set_focusable(false)
                    .map_err(|e| format!("Make overlay non-activating: {e}"))?;
                win.set_ignore_cursor_events(true)
                    .map_err(|e| format!("Enable overlay click-through: {e}"))?;
                win.set_size(LogicalSize::new(width, height))
                    .map_err(|e| format!("Resize overlay: {e}"))?;
                win.set_position(LogicalPosition::new(pos_x, pos_y))
                    .map_err(|e| format!("Position overlay: {e}"))?;
                win.set_always_on_top(settings.overlay_always_on_top)
                    .map_err(|e| format!("Set overlay z-order: {e}"))?;
                let raw = win.hwnd().map_err(|e| format!("Get overlay HWND: {e}"))?.0 as isize;
                let required = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE;
                let ex = apply_overlay_ex_styles(raw, true, settings.overlay_always_on_top);
                crate::trace_fullscreen_qa_native(
                    app,
                    "overlay-native-style",
                    serde_json::json!({"style": format!("0x{ex:08X}")}),
                );
                if !window_owns_no_capture(raw) {
                    return Err("Overlay owns mouse capture or capture cannot be verified".into());
                }
                if ex & required != required {
                    return Err(format!(
                        "Overlay hit-testing styles are unsafe (0x{ex:08X})"
                    ));
                }
                let fg_before_show = current_foreground_hwnd();
                if !is_window_visible(raw) && !show_overlay_noactivate(raw) {
                    return Err("Show overlay without activation failed".into());
                }
                // Show via Win32 SWP_NOACTIVATE rather than Tauri's activating
                // show operation. Verify the real native visibility and styles.
                let ex_after = apply_overlay_ex_styles(raw, true, settings.overlay_always_on_top);
                let fg_after_show = current_foreground_hwnd();
                crate::trace_fullscreen_qa_native(
                    app,
                    "overlay-show-focus",
                    serde_json::json!({
                        "activatedBeforeShow": fg_before_show == raw,
                        "activatedAfterShow": fg_after_show == raw,
                        "visible": is_window_visible(raw)
                    }),
                );
                if !is_window_visible(raw) {
                    return Err("Overlay was not made visible".into());
                }
                let pos = win.outer_position().map_err(|e| e.to_string())?;
                let size = win.outer_size().map_err(|e| e.to_string())?;
                let hit_pass = overlay_points_pass(raw, pos, size);
                crate::trace_fullscreen_qa_native(
                    app,
                    "overlay-hit-test",
                    serde_json::json!({"style": format!("0x{ex_after:08X}"), "hitPass": hit_pass}),
                );
                if ex_after & required != required || !hit_pass || !window_owns_no_capture(raw) {
                    return Err("Overlay would intercept Windows input; disabled for safety".into());
                }
                let fg_after = current_foreground_hwnd();
                if raw != 0 && fg_after == raw {
                    stole_any_focus = true;
                    return Err("Overlay unexpectedly activated; disabled for safety".into());
                }
                Ok(())
            })();
            if let Err(error) = configure {
                let _ = win.hide();
                let _ = win.close();
                return Err(error);
            }

            // Install the handler only once per newly created window. Never
            // recursively create WebView2 windows on the Windows event loop.
            if created {
                let app_clone = app.clone();
                win.on_window_event(move |ev| {
                    if let WindowEvent::ScaleFactorChanged { scale_factor, .. } = ev {
                        let _ = app_clone.emit(EVENT_DISPLAY_CHANGED, scale_factor);
                        let worker = app_clone.clone();
                        std::thread::spawn(move || {
                            if let Some(state) = worker.try_state::<crate::state::AppState>() {
                                let resolved = state
                                    .settings
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .clone();
                                if resolved.overlay_enabled
                                    && !state.windows.shutting_down.load(Ordering::Acquire)
                                {
                                    let _ = state.windows.sync_overlays(&worker, &resolved);
                                }
                            }
                        });
                    }
                });
            }
        }

        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.last_overlay_stole_focus = stole_any_focus;
        }

        self.emit_state(app, true);
        Ok(())
    }

    pub fn close_all_overlays(&self, app: &AppHandle) {
        let mut labels: HashSet<String> = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.overlays.drain().map(|(_, v)| v).collect()
        };
        // Include any previous deferred close still registered with Tauri.
        labels.extend(
            app.webview_windows()
                .keys()
                .filter(|label| label.starts_with("overlay-"))
                .cloned(),
        );
        for label in labels {
            if let Some(win) = app.get_webview_window(&label) {
                let _ = win.hide();
                let _ = win.close();
            }
        }
    }

    pub fn verify_overlays(&self, app: &AppHandle) -> Vec<OverlayWindowVerification> {
        let pairs: Vec<(String, String)> = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let mut items: Vec<(String, String)> = guard
                .overlays
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            items.sort_by(|a, b| a.1.cmp(&b.1));
            items
        };

        pairs
            .into_iter()
            .filter_map(|(display_id, label)| {
                let win = app.get_webview_window(&label)?;
                let hwnd = win.hwnd().ok()?.0 as isize;
                let ex = read_window_ex_style(hwnd);
                let pos = win.outer_position().unwrap_or(PhysicalPosition::new(0, 0));
                let size = win.outer_size().unwrap_or(PhysicalSize::new(0, 0));
                let sf = win.scale_factor().unwrap_or(1.0);
                let dpi = window_dpi(hwnd);
                let cx = pos.x + (size.width as i32) / 2;
                let cy = pos.y + (size.height as i32) / 2;
                let hit_hwnd = window_at_point(cx, cy);
                Some(OverlayWindowVerification {
                    label,
                    display_id,
                    ex_style_hex: format!("0x{ex:08X}"),
                    has_layered: (ex & WS_EX_LAYERED) != 0,
                    has_transparent_click_through: (ex & WS_EX_TRANSPARENT) != 0,
                    has_topmost: (ex & WS_EX_TOPMOST) != 0,
                    has_noactivate: (ex & WS_EX_NOACTIVATE) != 0,
                    has_toolwindow: (ex & WS_EX_TOOLWINDOW) != 0,
                    appwindow_cleared: (ex & WS_EX_APPWINDOW) == 0,
                    physical_x: pos.x,
                    physical_y: pos.y,
                    physical_width: size.width,
                    physical_height: size.height,
                    scale_factor: sf,
                    window_dpi: dpi,
                    overlay_hwnd: format!("0x{hwnd:X}"),
                    window_from_point_hwnd: format!("0x{hit_hwnd:X}"),
                    click_through_passed: overlay_points_pass(hwnd, pos, size)
                        && (ex & WS_EX_TRANSPARENT) != 0,
                    sampled_points_passed: overlay_points_pass(hwnd, pos, size),
                    no_mouse_capture: mouse_capture_for_window(hwnd) == Some(0),
                    visible: is_window_visible(hwnd),
                })
            })
            .collect()
    }

    pub fn close_all_child_windows(&self, app: &AppHandle) {
        if self.shutting_down.swap(true, Ordering::AcqRel) {
            return;
        }
        self.close_all_overlays(app);
        for label in [SETTINGS_LABEL, FLOATING_LABEL, CINEMA_LABEL] {
            let already_closing = match label {
                SETTINGS_LABEL => self.settings_closing.load(Ordering::Acquire),
                FLOATING_LABEL => self.floating_closing.load(Ordering::Acquire),
                CINEMA_LABEL => self.cinema_closing.load(Ordering::Acquire),
                _ => false,
            };
            if already_closing {
                continue;
            }
            if let Some(win) = app.get_webview_window(label) {
                // Shutdown already owns the process exit. Hide promptly and
                // request normal close rather than forcibly destroying live
                // WebView2 controllers; no restore callbacks should run.
                let _ = win.hide();
                let _ = win.close();
            }
        }
    }
}

/// GetGUIThreadInfo may report another window's legitimate capture on the
/// same GUI thread. Reject unknown capture state or this window/its children.
fn window_owns_no_capture(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    match mouse_capture_for_window(hwnd) {
        Some(0) => true,
        Some(captured) => {
            let root = root_window_hwnd(captured);
            root != 0 && root != hwnd
        }
        None => false,
    }
}

/// Probe center and four inset corners using the root HWND, not merely the
/// WebView2 child hit by WindowFromPoint. No synthesized input is sent.
fn overlay_points_pass(hwnd: isize, pos: PhysicalPosition<i32>, size: PhysicalSize<u32>) -> bool {
    if hwnd == 0 || size.width < 4 || size.height < 4 {
        return false;
    }
    let w = size.width as i32;
    let h = size.height as i32;
    [
        (w / 2, h / 2),
        (2, 2),
        (w - 3, 2),
        (2, h - 3),
        (w - 3, h - 3),
    ]
    .into_iter()
    .all(|(x, y)| root_window_at_point(pos.x + x, pos.y + y) != hwnd)
}

fn monitor_id(m: &Monitor, fallback_idx: usize) -> String {
    m.name()
        .map(|n| n.to_string())
        .unwrap_or_else(|| format!("display-{fallback_idx}"))
}

fn select_monitor(app: &AppHandle, display_id: Option<&str>) -> Option<Monitor> {
    if let Some(id) = display_id {
        if let Ok(monitors) = app.available_monitors() {
            if let Some(found) = monitors
                .into_iter()
                .find(|m| m.name().map(|n| n.as_str() == id).unwrap_or(false))
            {
                return Some(found);
            }
        }
    }
    app.primary_monitor()
        .ok()
        .flatten()
        .or_else(|| app.available_monitors().ok()?.into_iter().next())
}

fn primary_floating_origin(app: &AppHandle, width: f64, height: f64) -> (f64, f64) {
    if let Some(m) = select_monitor(app, None) {
        let sf = m.scale_factor();
        let lw = m.size().width as f64 / sf;
        let lh = m.size().height as f64 / sf;
        let ox = m.position().x as f64 / sf;
        let oy = m.position().y as f64 / sf;
        (ox + (lw - width) * 0.5, oy + lh - height - 46.0)
    } else {
        (200.0, 120.0)
    }
}

/// Computes logical `(x, y, width, height)` for an overlay window matching
/// `Overlay.swift`'s `maxWidth: 860`, top/bottom `68` logical px padding.
fn compute_overlay_rect(monitor: &Monitor, placement: OverlayPlacement) -> (f64, f64, f64, f64) {
    let sf = monitor.scale_factor();
    let lw = monitor.size().width as f64 / sf;
    let lh = monitor.size().height as f64 / sf;
    let ox = monitor.position().x as f64 / sf;
    let oy = monitor.position().y as f64 / sf;
    let width = 860.0_f64.min((lw - 40.0).max(320.0));
    let height = 260.0_f64.min((lh - 136.0).max(160.0));
    let x = ox + (lw - width) * 0.5;
    let y = match placement {
        OverlayPlacement::Top => oy + 68.0,
        OverlayPlacement::Center => oy + (lh - height) * 0.5,
        OverlayPlacement::Bottom => oy + lh - height - 68.0,
    };
    (x, y, width, height)
}

fn encode_query_param(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn current_foreground_hwnd() -> isize {
    foreground_window_hwnd()
}
