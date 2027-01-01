#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod commands;
mod manual_lyrics;
mod physical_pointer_qa;
mod playback;
mod qa_io;
mod state;
mod tray;
mod updater;
#[cfg(test)]
mod updater_tests;
mod windows;

use state::AppState;
use tauri::{Emitter, Manager, RunEvent, WindowEvent};
use windows::STUDIO_LABEL;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let fullscreen_qa_output = args
        .iter()
        .position(|arg| arg == "--fullscreen-verify" || arg == "--input-verify")
        .map(|index| std::path::PathBuf::from(args.get(index + 1).map_or(".", String::as_str)));
    let qa_launch = qa_io::QaLaunch::new(&args);
    let app_state = AppState::initialize(qa_launch.any_qa);

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(app_state)
        .manage(qa_launch)
        .manage(FullscreenQaTrace::new(fullscreen_qa_output))
        .on_page_load(|webview, payload| {
            let app = webview.app_handle();
            if fullscreen_qa_enabled(app) && webview.label() == windows::CINEMA_LABEL {
                trace_fullscreen_qa_native(
                    app,
                    "cinema-page-load",
                    serde_json::json!({
                        "event": format!("{:?}", payload.event()),
                        "url": payload.url().as_str()
                    }),
                );
            }
        })
        .setup(|app| {
            let handle = app.handle().clone();
            if let Some(state) = app.try_state::<AppState>() {
                state.playback.attach_app(handle.clone());
                state.start_player_monitoring();
                state.audio.attach_and_start(handle.clone());
                state.updater.start_periodic(handle.clone());
            }

            if let Err(err) = tray::install_tray(&handle) {
                if let Some(state) = app.try_state::<AppState>() {
                    state.log_warn("tray", format!("Tray icon unavailable: {err}"));
                }
            }

            let args: Vec<String> = std::env::args().collect();
            let is_qa_mode = args.iter().any(|a| {
                matches!(
                    a.as_str(),
                    "--stage7-verify"
                        | "--stage71-verify"
                        | "--stage7-cinema"
                        | "--fullscreen-verify"
                        | "--input-verify"
                        | "--stage8-verify"
                        | "--stage9-verify"
                )
            });

            if let Some(studio) = app.get_webview_window(STUDIO_LABEL) {
                let h = handle.clone();
                studio.on_window_event(move |event| match event {
                    WindowEvent::CloseRequested { api, .. } => {
                        if let Some(state) = h.try_state::<AppState>() {
                            if !is_qa_mode && state.is_tray_active() {
                                api.prevent_close();
                                if let Some(s) = h.get_webview_window(STUDIO_LABEL) {
                                    let _ = s.hide();
                                }
                                state.log_info(
                                    "lifecycle",
                                    "Studio hidden to system tray (select Quit Afterglow in tray to exit)",
                                );
                                return;
                            }
                            // The exit event owns shutdown once; do not close
                            // child WebViews reentrantly inside this callback.
                            state.log_info("lifecycle", "Studio window closing");
                        }
                        h.exit(0);
                    }
                    WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                        let _ = h.emit(windows::EVENT_DISPLAY_CHANGED, scale_factor);
                    }
                    _ => {}
                });
            }

            // Reconcile persisted overlay state cleanly on startup without stealing focus.
            if let Some(state) = app.try_state::<AppState>() {
                let resolved = state
                    .settings
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                if resolved.overlay_enabled {
                    // Never create a WebView2 overlay during the setup/UI callback.
                    let worker = handle.clone();
                    std::thread::spawn(move || {
                        if let Some(state) = worker.try_state::<AppState>() {
                            let _ = state.windows.sync_overlays(&worker, &resolved);
                        }
                    });
                }
            }

            // Optional CLI QA mode (mirrors macOS AfterglowApp.swift QA flags).
            if let Some(pos) = args.iter().position(|a| a == "--stage9-verify") {
                let out_dir = args
                    .get(pos + 1)
                    .cloned()
                    .unwrap_or_else(|| ".".to_string());
                run_stage9_verify(handle.clone(), out_dir);
            }
            if let Some(pos) = args.iter().position(|a| a == "--stage8-verify") {
                let out_dir = args
                    .get(pos + 1)
                    .cloned()
                    .unwrap_or_else(|| ".".to_string());
                let encoded = url_encode(&out_dir);
                let url = format!("index.html?view=stage8-verify&out={encoded}");
                let _ = tauri::WebviewWindowBuilder::new(
                    app,
                    "shader-bench",
                    tauri::WebviewUrl::App(url.into()),
                )
                .title("Afterglow Stage 8 Verification")
                .inner_size(1240.0, 820.0)
                .center()
                .build();
            }
            if let Some(pos) = args.iter().position(|a| a == "--stage71-verify") {
                let out_dir = args
                    .get(pos + 1)
                    .cloned()
                    .unwrap_or_else(|| ".".to_string());
                let encoded = url_encode(&out_dir);
                let url = format!("index.html?view=shader-bench&mode=71&out={encoded}");
                let _ = tauri::WebviewWindowBuilder::new(
                    app,
                    "shader-bench",
                    tauri::WebviewUrl::App(url.into()),
                )
                .title("Afterglow Shader Bench 7.1")
                .inner_size(980.0, 580.0)
                .center()
                .build();
            }
            if let Some(pos) = args.iter().position(|a| a == "--stage7-verify") {
                let out_dir = args
                    .get(pos + 1)
                    .cloned()
                    .unwrap_or_else(|| ".".to_string());
                let encoded = url_encode(&out_dir);
                let url = format!("index.html?view=shader-bench&out={encoded}");
                let _ = tauri::WebviewWindowBuilder::new(
                    app,
                    "shader-bench",
                    tauri::WebviewUrl::App(url.into()),
                )
                .title("Afterglow Shader Bench")
                .inner_size(980.0, 580.0)
                .center()
                .build();
            }
            if let Some(pos) = args.iter().position(|a| a == "--fullscreen-verify") {
                let out_dir = args
                    .get(pos + 1)
                    .cloned()
                    .unwrap_or_else(|| ".".to_string());
                run_fullscreen_verify(handle.clone(), out_dir);
            }
            if let Some(pos) = args.iter().position(|a| a == "--input-verify") {
                let out_dir = args.get(pos + 1).cloned().unwrap_or_else(|| ".".to_string());
                run_input_verify(handle.clone(), out_dir);
            }
            if args.iter().any(|a| a == "--stage7-cinema") {
                let h = handle.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(1800));
                    if let Some(st) = h.try_state::<AppState>() {
                        let _ = st.windows.open_cinema(&h, None, false);
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap_state,
            commands::get_settings,
            commands::save_settings,
            commands::reset_settings,
            commands::get_window_state,
            commands::toggle_settings_window,
            commands::close_settings_window,
            commands::toggle_floating_window,
            commands::close_floating_window,
            commands::set_studio_fullscreen,
            commands::toggle_cinema_window,
            commands::close_cinema_window,
            fullscreen_qa_trace,
            commands::sync_overlay_windows,
            commands::get_overlay_verification,
            commands::update_preview_state,
            commands::cycle_active_visual,
            commands::get_live_playback_state,
            commands::get_live_lyrics_state,
            commands::toggle_player_monitoring,
            commands::refresh_player,
            commands::player_play_pause,
            commands::player_next,
            commands::player_previous,
            commands::player_seek,
            commands::retry_lyrics_lookup,
            commands::save_edited_lyrics,
            commands::validate_lyric_folder,
            commands::update_track_offset,
            commands::get_audio_status,
            commands::get_audio_devices,
            commands::start_audio_capture,
            commands::stop_audio_capture,
            commands::subscribe_audio_stream,
            commands::save_stage7_artifact,
            commands::finish_stage7_bench,
            commands::write_stage71_phase,
            commands::read_stage71_signal,
            commands::get_catalog,
            commands::get_sample_lyrics,
            commands::get_displays,
            commands::get_credential_status,
            commands::set_provider_credential,
            commands::delete_provider_credential,
            commands::get_tray_menu_snapshot,
            commands::get_diagnostics,
            commands::clear_diagnostics_log,
            commands::subscribe_runtime_stream,
            commands::get_update_status,
            commands::check_for_updates,
            commands::set_periodic_update_checks,
            commands::download_available_update,
            commands::install_verified_update,
            commands::discard_update,
        ])
        .build(tauri::generate_context!())
        .expect("failed to build Afterglow Desktop Tauri application");

    app.run(move |handle, event| {
        if let RunEvent::ExitRequested { .. } = event {
            if let Some(state) = handle.try_state::<AppState>() {
                state.shutdown_for_exit(handle);
            }
        }
    });
}

/// In-memory event breadcrumbs for --fullscreen-verify only. No secrets,
/// filenames, media contents or external provider data are collected.
struct FullscreenQaTrace {
    enabled: bool,
    events: std::sync::Mutex<Vec<serde_json::Value>>,
    trace_path: Option<std::path::PathBuf>,
    started_at: std::time::Instant,
}

impl FullscreenQaTrace {
    fn new(output: Option<std::path::PathBuf>) -> Self {
        let enabled = output.is_some();
        let trace_path = output.and_then(|dir| {
            std::fs::create_dir_all(&dir).ok()?;
            Some(dir.join("fullscreen_trace.jsonl"))
        });
        Self {
            enabled,
            events: std::sync::Mutex::new(Vec::new()),
            trace_path,
            started_at: std::time::Instant::now(),
        }
    }

    fn record(&self, source: &str, stage: &str, details: serde_json::Value) {
        if !self.enabled || stage.len() > 64 || details.to_string().len() > 4096 {
            return;
        }
        let mut events = self.events.lock().unwrap_or_else(|e| e.into_inner());
        if events.len() < 1024 {
            let event = serde_json::json!({
                "source": source,
                "stage": stage,
                "elapsedMs": self.started_at.elapsed().as_millis() as u64,
                "details": details
            });
            if let Some(path) = &self.trace_path {
                use std::io::Write;
                if let Ok(mut file) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
                {
                    let _ = writeln!(file, "{event}");
                }
            }
            events.push(event);
        }
    }

    fn snapshot(&self) -> Vec<serde_json::Value> {
        self.events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn count(&self, source: &str, stage: &str) -> usize {
        self.events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|entry| entry["source"] == source && entry["stage"] == stage)
            .count()
    }
}

pub(crate) fn fullscreen_qa_enabled(app: &tauri::AppHandle) -> bool {
    app.try_state::<FullscreenQaTrace>()
        .map(|trace| trace.enabled)
        .unwrap_or(false)
}

pub(crate) fn trace_fullscreen_qa_native(
    app: &tauri::AppHandle,
    stage: &str,
    details: serde_json::Value,
) {
    if let Some(trace) = app.try_state::<FullscreenQaTrace>() {
        trace.record("native", stage, details);
    }
}

#[tauri::command]
fn fullscreen_qa_trace(
    window: tauri::WebviewWindow,
    trace: tauri::State<'_, FullscreenQaTrace>,
    stage: String,
    details: serde_json::Value,
) -> Result<(), String> {
    if !trace.enabled
        || !(matches!(
            window.label(),
            STUDIO_LABEL
                | windows::CINEMA_LABEL
                | windows::FLOATING_LABEL
                | windows::SETTINGS_LABEL
        ) || window.label().starts_with("overlay-"))
    {
        return Err("Fullscreen QA trace is not enabled".into());
    }
    trace.record(window.label(), &stage, details);
    Ok(())
}

/// Exercises the real Studio button, Tauri IPC, native fullscreen geometry,
/// Escape handler and Exit button twice. No credentials or media are touched.
/// Run the portable app with --fullscreen-verify <new isolated output directory>.
fn run_fullscreen_verify(handle: tauri::AppHandle, out_dir: String) {
    use std::time::{Duration, Instant};

    fn wait_for(timeout: Duration, mut predicate: impl FnMut() -> bool) -> bool {
        let start = Instant::now();
        loop {
            if predicate() {
                return true;
            }
            if start.elapsed() >= timeout {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn mark_phase(trace: &FullscreenQaTrace, file: &std::path::Path, phase: &str) {
        let _ = std::fs::write(file, phase);
        trace.record("native", "qa-phase", serde_json::json!({"phase": phase}));
    }

    fn run_bounded<T: Send + 'static>(
        timeout: Duration,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Option<T> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(work());
        });
        rx.recv_timeout(timeout).ok()
    }

    fn bounded_eval(window: &tauri::WebviewWindow, script: &str) -> Option<Result<(), String>> {
        let window = window.clone();
        let script = script.to_string();
        run_bounded(Duration::from_secs(2), move || {
            window.eval(script).map_err(|error| error.to_string())
        })
    }

    fn trace_eval(
        trace: &FullscreenQaTrace,
        window: &tauri::WebviewWindow,
        script: &str,
        stage: &str,
    ) -> (bool, bool) {
        match bounded_eval(window, script) {
            Some(Ok(())) => (true, false),
            Some(Err(error)) => {
                trace.record("native", stage, serde_json::json!({"error": error}));
                (false, false)
            }
            None => {
                trace.record("native", stage, serde_json::json!({"status": "timeout"}));
                (false, true)
            }
        }
    }

    // An accepted eval only queues script execution on WebView2. A timeout
    // may also leave the script queued; do not enqueue the same click again.
    // Wait for the real page-side dispatch acknowledgement before starting the
    // independent native transition deadline.
    fn wait_for_action_ack(
        trace: &FullscreenQaTrace,
        window: &tauri::WebviewWindow,
        script: &str,
        source: &str,
        ack_stage: &str,
        ack_before: usize,
        error_stage: &str,
        timeout: Duration,
    ) -> (bool, bool, bool) {
        let start = Instant::now();
        let mut accepted = false;
        let mut uncertain = false;
        let mut attempts = 0;
        let mut last_attempt = Instant::now() - Duration::from_millis(250);
        let acknowledged = wait_for(timeout, || {
            if trace.count(source, ack_stage) > ack_before {
                return true;
            }
            // Retry only a definite immediate rejection. Once queued or possibly
            // queued, the document-scoped action marker and actual ack own it.
            if !accepted
                && !uncertain
                && attempts < 3
                && start.elapsed() < timeout
                && last_attempt.elapsed() >= Duration::from_millis(250)
            {
                let (sent, timed_out) = trace_eval(trace, window, script, error_stage);
                accepted = sent;
                uncertain = timed_out;
                attempts += 1;
                last_attempt = Instant::now();
            }
            false
        }) || trace.count(source, ack_stage) > ack_before;
        (accepted, uncertain, acknowledged)
    }

    // Native URL diagnostics remain bounded even if a cold/stalled WebView2
    // renderer cannot answer URL or JavaScript queries promptly.
    fn cinema_url_probe(handle: &tauri::AppHandle) -> serde_json::Value {
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = handle.clone();
        std::thread::spawn(move || {
            let result = match worker.get_webview_window(windows::CINEMA_LABEL) {
                Some(window) => match window.url() {
                    Ok(url) => serde_json::json!({"url": url.as_str()}),
                    Err(error) => serde_json::json!({"error": error.to_string()}),
                },
                None => serde_json::json!({"status": "missing-window"}),
            };
            let _ = tx.send(result);
        });
        rx.recv_timeout(Duration::from_secs(2))
            .unwrap_or_else(|_| serde_json::json!({"status": "timeout"}))
    }

    // If content never mounts, normal native window close is a diagnostic and
    // cleanup only. It is never considered successful Escape/Exit handling.
    fn close_unmounted_cinema(handle: &tauri::AppHandle) -> serde_json::Value {
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = handle.clone();
        std::thread::spawn(move || {
            let result = match worker.get_webview_window(windows::CINEMA_LABEL) {
                Some(window) => {
                    let close = window.close();
                    let destroyed = close.is_ok()
                        && wait_for(Duration::from_secs(3), || {
                            worker.get_webview_window(windows::CINEMA_LABEL).is_none()
                        });
                    serde_json::json!({
                        "closeRequested": close.is_ok(),
                        "error": close.err().map(|e| e.to_string()),
                        "windowDestroyed": destroyed
                    })
                }
                None => serde_json::json!({"status": "already-closed"}),
            };
            let _ = tx.send(result);
        });
        rx.recv_timeout(Duration::from_secs(5))
            .unwrap_or_else(|_| serde_json::json!({"status": "timeout"}))
    }

    // A direct native probe distinguishes a JavaScript/IPC startup problem
    // from a failure in the native window coordinator. It can NEVER turn a
    // failed Studio-button run into a passing end-to-end result.
    fn native_probe(handle: &tauri::AppHandle) -> serde_json::Value {
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = handle.clone();
        std::thread::spawn(move || {
            let result = if let Some(state) = worker.try_state::<AppState>() {
                match state.windows.open_cinema(&worker, None, false) {
                    Ok(()) => {
                        let fullscreen = wait_for(Duration::from_secs(4), || {
                            worker
                                .get_webview_window(windows::CINEMA_LABEL)
                                .map(|window| {
                                    window.is_visible().unwrap_or(false)
                                        && window.is_fullscreen().unwrap_or(false)
                                })
                                .unwrap_or(false)
                        });
                        let close = state.windows.close_cinema(&worker, false);
                        serde_json::json!({
                            "status": "completed",
                            "nativeOpenSucceeded": true,
                            "nativeFullscreen": fullscreen,
                            "closeSucceeded": close.is_ok(),
                            "closeError": close.err()
                        })
                    }
                    Err(error) => serde_json::json!({
                        "status": "completed",
                        "nativeOpenSucceeded": false,
                        "error": error
                    }),
                }
            } else {
                serde_json::json!({"status": "missing-app-state"})
            };
            let _ = tx.send(result);
        });
        rx.recv_timeout(Duration::from_secs(10))
            .unwrap_or_else(|_| serde_json::json!({"status": "timeout"}))
    }

    std::thread::spawn(move || {
        let dir = std::path::PathBuf::from(out_dir);
        if std::fs::create_dir_all(&dir).is_err() {
            handle.exit(1);
            return;
        }
        let phase_file = dir.join("fullscreen_phase.txt");
        let report_file = dir.join("fullscreen_verify.json");
        let label = windows::CINEMA_LABEL;
        let Some(trace) = handle.try_state::<FullscreenQaTrace>() else {
            handle.exit(1);
            return;
        };
        let Some(studio) = handle.get_webview_window(STUDIO_LABEL) else {
            let _ = std::fs::write(
                &report_file,
                "{\"passed\":false,\"failure\":\"missing Studio window\"}",
            );
            handle.exit(1);
            return;
        };
        trace.record("native", "qa-worker-start", serde_json::json!({}));
        // Per-phase timeouts diagnose slow WebView/Win32 transitions separately.
        // The total deadline leaves time to write the report and tear down.
        let qa_deadline = Instant::now() + Duration::from_secs(270);
        let budget = |duration: Duration| {
            duration.min(qa_deadline.saturating_duration_since(Instant::now()))
        };

        // Raw eval success only means a WebView script was queued. A real IPC
        // acknowledgement proves it executed inside the actual app document.
        // The boot and control probes are document-scoped, deduplicated, and
        // capture only the startup/error status of the isolated sample app.
        let page_probe = r#"
            (() => {
                const internal = window.__TAURI_INTERNALS__;
                if (!internal || typeof internal.invoke !== 'function') return;
                const send = (stage, details) => {
                    try {
                        return internal.invoke('fullscreen_qa_trace', { stage, details }).catch(() => {});
                    } catch (_) { return Promise.resolve(); }
                };
                window.__agNativeFullscreenQaTrace = send;
                const root = document.getElementById('app');
                const boot = document.documentElement.dataset.afterglowBoot || 'module-not-loaded';
                const view = document.documentElement.dataset.afterglowBootView || 'unknown';
                const hasStudioButton = !!root?.querySelector('button[data-action="toggle-cinema"]');
                const hasCinemaRoot = !!root?.querySelector('.cinema-root');
                const details = {
                    readyState: document.readyState,
                    boot, view, hasRoot: !!root, hasStudioButton, hasCinemaRoot,
                    url: window.location.href.slice(0, 200),
                    startupText: boot === 'mounted' ? '' : (root?.textContent || '').slice(0, 350)
                };
                const key = JSON.stringify(details);
                if (window.__agQaLastPageProbe !== key) {
                    window.__agQaLastPageProbe = key;
                    send('page-probe', details);
                }
                if (boot === 'mounted' && (hasStudioButton || hasCinemaRoot) && !window.__agQaPageReady) {
                    window.__agQaPageReady = true;
                    send(view === 'cinema' && hasCinemaRoot ? 'cinema-mounted' : 'page-ready', details);
                }
            })();
        "#;
        let open_button = r#"
            (() => {
                const cycle = "__QA_CYCLE__";
                const button = document.querySelector('button[data-action="toggle-cinema"]');
                if (!button || document.documentElement.dataset.afterglowBoot !== 'mounted'
                    || document.querySelector('.studio-root')?.dataset.studioView !== 'immersive'
                    || window.__agQaCinemaOpen === cycle) return;
                window.__agQaCinemaOpen = cycle;
                window.__agNativeFullscreenQaTrace?.('button-dispatched', { cycle });
                button.click();
            })();
        "#;
        let escape = r#"
            (() => {
                if (window.__agQaCinemaClose || !document.querySelector('.cinema-root')
                    || document.documentElement.dataset.afterglowBoot !== 'mounted') return;
                window.__agQaCinemaClose = true;
                window.__agNativeFullscreenQaTrace?.('close-dispatched', { method: 'Escape' });
                window.dispatchEvent(new KeyboardEvent('keydown', {
                    code: 'Escape', key: 'Escape', bubbles: true
                }));
            })();
        "#;
        let exit_button = r#"
            (() => {
                const button = document.querySelector('.cinema-root button[data-action="exit"]');
                if (!button || window.__agQaCinemaClose
                    || document.documentElement.dataset.afterglowBoot !== 'mounted') return;
                window.__agQaCinemaClose = true;
                window.__agNativeFullscreenQaTrace?.('close-dispatched', { method: 'Exit button' });
                button.click();
            })();
        "#;

        mark_phase(&trace, &phase_file, "wait_for_studio_mount");
        let mut last_eval = Instant::now() - Duration::from_millis(250);
        let mut eval_timeouts = 0;
        let studio_ready = wait_for(budget(Duration::from_secs(30)), || {
            if trace.count(STUDIO_LABEL, "page-ready") > 0 {
                return true;
            }
            if eval_timeouts < 3 && last_eval.elapsed() >= Duration::from_millis(250) {
                let (_, timed_out) = trace_eval(&trace, &studio, page_probe, "studio-eval-error");
                eval_timeouts += timed_out as usize;
                last_eval = Instant::now();
            }
            false
        });

        // First exercise fullscreen of the actual Listening Room in the
        // existing Studio HWND. The independent Cinema window must never
        // appear for this action. Verify both exit routes, monitor geometry,
        // selected view, and the same connected renderer node after resize.
        let mut listening_cycles = Vec::new();
        let mut listening_passed = studio_ready;
        for (index, exit_method) in ["Escape", "Fullscreen button"].iter().enumerate() {
            if !listening_passed || Instant::now() >= qa_deadline {
                break;
            }
            mark_phase(
                &trace,
                &phase_file,
                &format!("listening_open_{}", index + 1),
            );
            let normal_geometry = {
                let window = studio.clone();
                run_bounded(budget(Duration::from_secs(8)), move || {
                    let (Ok(position), Ok(size)) = (window.outer_position(), window.outer_size())
                    else {
                        return None;
                    };
                    Some([
                        position.x as i64,
                        position.y as i64,
                        size.width as i64,
                        size.height as i64,
                    ])
                })
                .flatten()
            };
            let open_before = trace.count(STUDIO_LABEL, "listening-open-dispatched");
            let enter_before = trace.count("native", "studio-fullscreen-enter");
            let complete_before = trace.count("native", "studio-fullscreen-complete");
            let error_before = trace.count("native", "studio-fullscreen-error");
            let cinema_before = trace.count("native", "toggle-enter");
            let listening_open = format!(
                "{page_probe}\n{}",
                r#"
                (() => {
                    const cycle = "__QA_CYCLE__";
                    if (window.__agQaListeningOpen === cycle) return;
                    const root = document.querySelector('.studio-root');
                    const button = root?.querySelector('button[data-action="toggle-cinema"]');
                    const stage = root?.querySelector('.ag-stage-host');
                    const cover = root?.querySelector('.studio-cover');
                    if (!button || !stage || !cover || root.dataset.studioView !== 'listening'
                        || document.documentElement.dataset.afterglowBoot !== 'mounted') return;
                    window.__agQaListeningOpen = cycle;
                    window.__agQaListeningStage = stage;
                    window.__agNativeFullscreenQaTrace?.('listening-open-dispatched', { cycle });
                    button.click();
                })();
            "#
                .replace("__QA_CYCLE__", &index.to_string())
            );
            let (_, _, open_dispatched) = wait_for_action_ack(
                &trace,
                &studio,
                &listening_open,
                STUDIO_LABEL,
                "listening-open-dispatched",
                open_before,
                "listening-open-eval-error",
                budget(Duration::from_secs(20)),
            );
            let native_opened = open_dispatched
                && wait_for(budget(Duration::from_secs(20)), || {
                    trace.count("native", "studio-fullscreen-complete") > complete_before
                        || trace.count("native", "studio-fullscreen-error") > error_before
                })
                && trace.count("native", "studio-fullscreen-complete") > complete_before
                && trace.count("native", "studio-fullscreen-enter") > enter_before;
            let geometry_probe = if native_opened {
                let window = studio.clone();
                run_bounded(budget(Duration::from_secs(15)), move || {
                    let mut geometry = serde_json::Value::Null;
                    let covers = wait_for(Duration::from_secs(6), || {
                        if !window.is_visible().unwrap_or(false)
                            || !window.is_fullscreen().unwrap_or(false)
                        {
                            return false;
                        }
                        let (Ok(pos), Ok(size), Ok(Some(monitor))) = (
                            window.outer_position(),
                            window.outer_size(),
                            window.current_monitor(),
                        ) else {
                            return false;
                        };
                        let near = |a: i64, b: i64| (a - b).abs() <= 2;
                        geometry = serde_json::json!({
                            "window": [pos.x as i64, pos.y as i64, size.width as i64, size.height as i64],
                            "monitor": [monitor.position().x as i64, monitor.position().y as i64,
                                monitor.size().width as i64, monitor.size().height as i64]
                        });
                        near(pos.x as i64, monitor.position().x as i64)
                            && near(pos.y as i64, monitor.position().y as i64)
                            && near(size.width as i64, monitor.size().width as i64)
                            && near(size.height as i64, monitor.size().height as i64)
                    });
                    (covers, geometry)
                })
            } else {
                None
            };
            let (covers_monitor, geometry) =
                geometry_probe.unwrap_or((false, serde_json::Value::Null));
            let full_probe = r#"
                (() => {
                    const start = performance.now();
                    const probe = () => {
                        const root = document.querySelector('.studio-root');
                        const button = root?.querySelector('button[data-action="toggle-cinema"]');
                        const stage = root?.querySelector('.ag-stage-host');
                        const cover = root?.querySelector('.studio-cover');
                        if (root?.dataset.studioView === 'listening' && button?.getAttribute('aria-pressed') === 'true'
                            && stage?.isConnected && stage === window.__agQaListeningStage
                            && cover?.getBoundingClientRect().width > 0
                            && root.querySelector('[data-action="show-listening"][aria-pressed="true"]')
                            && root.querySelector('[data-action="toggle-immersive"]')) {
                            window.__agNativeFullscreenQaTrace?.('listening-fullscreen-view', { stageRetained: true });
                        } else if (performance.now() - start < 8000) setTimeout(probe, 50);
                    };
                    probe();
                })();
            "#;
            let full_before = trace.count(STUDIO_LABEL, "listening-fullscreen-view");
            let (_, _, full_view_ok) = if covers_monitor {
                wait_for_action_ack(
                    &trace,
                    &studio,
                    full_probe,
                    STUDIO_LABEL,
                    "listening-fullscreen-view",
                    full_before,
                    "listening-fullscreen-probe-error",
                    budget(Duration::from_secs(12)),
                )
            } else {
                (false, false, false)
            };
            let no_cinema_window = handle.get_webview_window(label).is_none()
                && trace.count("native", "toggle-enter") == cinema_before;

            // Run inside the actual packaged WebView. This exercises the real
            // HUD timer and listeners, not a QA-forced visibility attribute.
            // The pointer events are confined to this owned document. Physical
            // pointer capture/release remains covered by --input-verify.
            let hud_probe = r#"
                (() => {
                    const expectedView = '__QA_VIEW__';
                    const ack = '__QA_HUD_ACK__';
                    const leaveHidden = '__QA_LEAVE_HIDDEN__' === 'true';
                    const start = performance.now();
                    const controls = '.studio-header,.stage-footer,.studio-dock,.stage-heading .stage-timing';
                    let step = 0, initial = null;
                    const root = () => document.querySelector('.studio-root');
                    const stage = () => root()?.querySelector('.ag-stage-host');
                    const pointer = () => {
                        const element = stage();
                        if (!element) return;
                        const r = element.getBoundingClientRect();
                        element.dispatchEvent(new PointerEvent('pointermove', {
                            bubbles: true, pointerType: 'mouse',
                            clientX: r.x + r.width / 2, clientY: r.y + r.height / 2
                        }));
                    };
                    const rect = element => {
                        if (!element) return null;
                        const r = element.getBoundingClientRect();
                        return [r.x,r.y,r.width,r.height];
                    };
                    const geometry = () => [rect(stage()),rect(root()?.querySelector('.studio-cover'))];
                    const stable = () => {
                        const current = geometry();
                        return initial.geometry.every((r,i) => r === null ? current[i] === null :
                            current[i] !== null && r.every((v,j) => Math.abs(v-current[i][j]) <= 1));
                    };
                    const visible = () => {
                        const dock = root()?.querySelector('.studio-dock');
                        if (!dock || root().dataset.studioHud !== 'visible') return false;
                        const css = getComputedStyle(dock);
                        return css.visibility === 'visible' && css.pointerEvents !== 'none' && Number(css.opacity) > .99;
                    };
                    const hidden = () => {
                        const nodes = [...(root()?.querySelectorAll(controls) || [])];
                        return root()?.dataset.studioHud === 'hidden' && nodes.length >= 2 &&
                            nodes.every(node => {
                                const css = getComputedStyle(node);
                                return css.visibility === 'hidden' && css.pointerEvents === 'none' && Number(css.opacity) < .01;
                            });
                    };
                    const hittable = () => !!document.elementFromPoint(initial.x, initial.y)?.closest('[data-action="toggle-cinema"]');
                    const probe = () => {
                        const r = root();
                        if (r?.dataset.studioView !== expectedView || r.dataset.studioFullscreen !== 'true'
                            || stage() !== window.__agQaListeningStage) return;
                        if (step === 0 && visible()) {
                            const box = r.querySelector('.studio-dock [data-action="toggle-cinema"]')?.getBoundingClientRect();
                            if (!box || box.width <= 0 || box.height <= 0) return;
                            initial = {geometry: geometry(), x:box.x+box.width/2, y:box.y+box.height/2};
                            if (!hittable()) return;
                            step = 1;
                        } else if (step === 1 && hidden()) {
                            if (!stable() || document.elementFromPoint(initial.x,initial.y)?.closest(controls)) return;
                            step = 2;
                            window.dispatchEvent(new KeyboardEvent('keydown',{key:'Tab',code:'Tab',bubbles:true,cancelable:true}));
                        } else if (step === 2 && visible()) {
                            if (!stable() || !hittable()) return;
                            step = 3;
                            pointer();
                        } else if (step === 3 && hidden()) {
                            if (!stable() || document.elementFromPoint(initial.x,initial.y)?.closest(controls)) return;
                            step = 4;
                            pointer();
                        } else if (step === 4 && visible()) {
                            if (!stable() || !hittable()) return;
                            if (leaveHidden) step = 5;
                            else step = 6;
                        } else if (step === 5 && hidden()) {
                            if (!stable() || document.elementFromPoint(initial.x,initial.y)?.closest(controls)) return;
                            step = 6;
                        }
                        if (step === 6) {
                            window.__agNativeFullscreenQaTrace?.(ack, {
                                view: expectedView, hiddenControlsNotHittable: true,
                                keyboardRevealed: true, pointerRevealed: true, geometryUnchanged: true,
                                leftHudHidden: leaveHidden
                            });
                            return;
                        }
                        if (performance.now() - start < 18000) setTimeout(probe, 50);
                    };
                    document.activeElement?.blur?.();
                    pointer();
                    probe();
                })();
            "#;
            let listening_hud_before = trace.count(STUDIO_LABEL, "listening-hud-verified");
            let listening_hud_script = hud_probe
                .replace("__QA_VIEW__", "listening")
                .replace("__QA_HUD_ACK__", "listening-hud-verified")
                .replace(
                    "__QA_LEAVE_HIDDEN__",
                    if index == 0 { "true" } else { "false" },
                );
            let (_, _, listening_hud_ok) = if full_view_ok && no_cinema_window {
                wait_for_action_ack(
                    &trace,
                    &studio,
                    &listening_hud_script,
                    STUDIO_LABEL,
                    "listening-hud-verified",
                    listening_hud_before,
                    "listening-hud-probe-error",
                    budget(Duration::from_secs(22)),
                )
            } else {
                (false, false, false)
            };

            // The same fullscreen Studio can switch its internal presentation
            // without creating another native window. Switch back to Listening
            // before testing the dock exit on the second cycle.
            let mut view_switch_ok = index == 0;
            let mut immersive_hud_ok = index == 0;
            if index == 1 && listening_hud_ok && no_cinema_window {
                let switch_before = trace.count(STUDIO_LABEL, "listening-fullscreen-switch");
                let switch_script = r#"
                    (() => {
                        const start = performance.now();
                        const probe = () => {
                            const root = document.querySelector('.studio-root');
                            const button = root?.querySelector('[data-action="toggle-cinema"]');
                            const stage = root?.querySelector('.ag-stage-host');
                            if (root?.dataset.studioView === 'immersive'
                                && button?.getAttribute('aria-pressed') === 'true'
                                && stage === window.__agQaListeningStage) {
                                window.__agNativeFullscreenQaTrace?.('listening-fullscreen-switch', { stageRetained: true });
                            } else if (performance.now() - start < 8000) setTimeout(probe, 50);
                        };
                        document.querySelector('.studio-root [data-action="toggle-immersive"]')?.click();
                        probe();
                    })();
                "#;
                let (_, _, switched) = wait_for_action_ack(
                    &trace,
                    &studio,
                    switch_script,
                    STUDIO_LABEL,
                    "listening-fullscreen-switch",
                    switch_before,
                    "listening-fullscreen-switch-error",
                    budget(Duration::from_secs(12)),
                );
                let immersive_hud_before = trace.count(STUDIO_LABEL, "immersive-hud-verified");
                let immersive_hud_script = hud_probe
                    .replace("__QA_VIEW__", "immersive")
                    .replace("__QA_HUD_ACK__", "immersive-hud-verified")
                    .replace("__QA_LEAVE_HIDDEN__", "false");
                let (_, _, immersive_verified) = if switched {
                    wait_for_action_ack(
                        &trace,
                        &studio,
                        &immersive_hud_script,
                        STUDIO_LABEL,
                        "immersive-hud-verified",
                        immersive_hud_before,
                        "immersive-hud-probe-error",
                        budget(Duration::from_secs(22)),
                    )
                } else {
                    (false, false, false)
                };
                immersive_hud_ok = immersive_verified;
                let return_before = trace.count(STUDIO_LABEL, "listening-fullscreen-return");
                let return_script = r#"
                    (() => {
                        const start = performance.now();
                        const probe = () => {
                            const root = document.querySelector('.studio-root');
                            if (root?.dataset.studioView === 'listening'
                                && root.dataset.studioHud === 'visible'
                                && root.querySelector('.ag-stage-host') === window.__agQaListeningStage) {
                                window.__agNativeFullscreenQaTrace?.('listening-fullscreen-return', { stageRetained: true });
                            } else if (performance.now() - start < 8000) setTimeout(probe, 50);
                        };
                        document.querySelector('.studio-root [data-action="show-listening"]')?.click();
                        probe();
                    })();
                "#;
                let (_, _, returned) = if immersive_hud_ok {
                    wait_for_action_ack(
                        &trace,
                        &studio,
                        return_script,
                        STUDIO_LABEL,
                        "listening-fullscreen-return",
                        return_before,
                        "listening-fullscreen-return-error",
                        budget(Duration::from_secs(12)),
                    )
                } else {
                    (false, false, false)
                };
                let window = studio.clone();
                let still_fullscreen = run_bounded(budget(Duration::from_secs(5)), move || {
                    window.is_fullscreen().unwrap_or(false)
                })
                .unwrap_or(false);
                view_switch_ok = switched
                    && returned
                    && still_fullscreen
                    && handle.get_webview_window(label).is_none()
                    && trace.count("native", "toggle-enter") == cinema_before;
            }
            mark_phase(
                &trace,
                &phase_file,
                &format!("listening_close_{}", index + 1),
            );
            let close_before = trace.count(STUDIO_LABEL, "listening-close-dispatched");
            let close_complete_before = trace.count("native", "studio-fullscreen-complete");
            let close_error_before = trace.count("native", "studio-fullscreen-error");
            let close_script = r#"
                (() => {
                    const cycle = "__QA_CYCLE__";
                    if (window.__agQaListeningClose === cycle) return;
                    const button = document.querySelector('.studio-root button[data-action="toggle-cinema"]');
                    if (!button || button.getAttribute('aria-pressed') !== 'true') return;
                    window.__agQaListeningClose = cycle;
                    window.__agNativeFullscreenQaTrace?.('listening-close-dispatched', { method: '__QA_METHOD__' });
                    if ('__QA_METHOD__' === 'Escape') {
                        window.dispatchEvent(new KeyboardEvent('keydown', { code: 'Escape', key: 'Escape', bubbles: true, cancelable: true }));
                    } else button.click();
                })();
            "#.replace("__QA_CYCLE__", &index.to_string()).replace("__QA_METHOD__", exit_method);
            let (_, _, close_dispatched) = if full_view_ok && listening_hud_ok && view_switch_ok {
                wait_for_action_ack(
                    &trace,
                    &studio,
                    &close_script,
                    STUDIO_LABEL,
                    "listening-close-dispatched",
                    close_before,
                    "listening-close-eval-error",
                    budget(Duration::from_secs(20)),
                )
            } else {
                (false, false, false)
            };
            let native_closed = close_dispatched
                && wait_for(budget(Duration::from_secs(20)), || {
                    trace.count("native", "studio-fullscreen-complete") > close_complete_before
                        || trace.count("native", "studio-fullscreen-error") > close_error_before
                })
                && trace.count("native", "studio-fullscreen-complete") > close_complete_before;
            let restored_geometry = if native_closed {
                let window = studio.clone();
                run_bounded(budget(Duration::from_secs(12)), move || {
                    wait_for(Duration::from_secs(5), || {
                        if !window.is_visible().unwrap_or(false)
                            || window.is_fullscreen().unwrap_or(true)
                        {
                            return false;
                        }
                        let (Some(old), Ok(pos), Ok(size)) = (
                            normal_geometry,
                            window.outer_position(),
                            window.outer_size(),
                        ) else {
                            return false;
                        };
                        let actual = [
                            pos.x as i64,
                            pos.y as i64,
                            size.width as i64,
                            size.height as i64,
                        ];
                        old.iter().zip(actual).all(|(a, b)| (*a - b).abs() <= 2)
                    })
                })
                .unwrap_or(false)
            } else {
                false
            };
            let restored_before = trace.count(STUDIO_LABEL, "listening-restored-view");
            let restored_script = r#"
                (() => {
                    const start = performance.now();
                    const probe = () => {
                        const root = document.querySelector('.studio-root');
                        const button = root?.querySelector('button[data-action="toggle-cinema"]');
                        const stage = root?.querySelector('.ag-stage-host');
                        if (root?.dataset.studioView === 'listening' && button?.getAttribute('aria-pressed') === 'false'
                            && root.dataset.studioFullscreen === 'false' && root.dataset.studioHud === 'visible'
                            && stage?.isConnected && stage === window.__agQaListeningStage) {
                            window.__agNativeFullscreenQaTrace?.('listening-restored-view', { stageRetained: true });
                        } else if (performance.now() - start < 8000) setTimeout(probe, 50);
                    };
                    probe();
                })();
            "#;
            let (_, _, restored_view) = if restored_geometry {
                wait_for_action_ack(
                    &trace,
                    &studio,
                    restored_script,
                    STUDIO_LABEL,
                    "listening-restored-view",
                    restored_before,
                    "listening-restore-probe-error",
                    budget(Duration::from_secs(12)),
                )
            } else {
                (false, false, false)
            };
            listening_passed = open_dispatched
                && native_opened
                && covers_monitor
                && full_view_ok
                && listening_hud_ok
                && immersive_hud_ok
                && no_cinema_window
                && view_switch_ok
                && close_dispatched
                && native_closed
                && restored_geometry
                && restored_view
                && handle.get_webview_window(label).is_none();
            listening_cycles.push(serde_json::json!({
                "exitMethod": exit_method, "passed": listening_passed,
                "buttonDispatched": open_dispatched, "nativeOpenConfirmed": native_opened,
                "coversMonitor": covers_monitor, "geometry": geometry, "listeningViewPreserved": full_view_ok,
                "noSeparateCinemaWindow": no_cinema_window, "inFullscreenViewSwitchVerified": view_switch_ok,
                "listeningHudVerified": listening_hud_ok, "immersiveHudVerified": index == 1 && immersive_hud_ok,
                "closeDispatched": close_dispatched, "nativeCloseConfirmed": native_closed,
                "windowedGeometryRestored": restored_geometry, "listeningViewAndStageRestored": restored_view
            }));
        }

        // Explicitly select Cinema in Studio before exercising the existing
        // separate native fullscreen and HUD lifecycle.
        let selected_before = trace.count(STUDIO_LABEL, "studio-cinema-selected");
        let select_cinema = r#"
            (() => {
                const start = performance.now();
                const probe = () => {
                    const root = document.querySelector('.studio-root');
                    if (root?.dataset.studioView === 'immersive') {
                        window.__agNativeFullscreenQaTrace?.('studio-cinema-selected', {});
                    } else if (performance.now() - start < 8000) setTimeout(probe, 50);
                };
                document.querySelector('.studio-root [data-action="toggle-immersive"]')?.click();
                probe();
            })();
        "#;
        let (_, _, cinema_selected) = if listening_passed && listening_cycles.len() == 2 {
            wait_for_action_ack(
                &trace,
                &studio,
                select_cinema,
                STUDIO_LABEL,
                "studio-cinema-selected",
                selected_before,
                "studio-cinema-select-error",
                budget(Duration::from_secs(12)),
            )
        } else {
            (false, false, false)
        };

        let mut cycles = Vec::new();
        let mut passed = studio_ready && cinema_selected;
        for (index, close_script) in [escape, exit_button].iter().enumerate() {
            if !passed || Instant::now() >= qa_deadline {
                break;
            }
            mark_phase(&trace, &phase_file, &format!("dispatch_open_{}", index + 1));
            let opening_script = format!(
                "{page_probe}\n{}",
                open_button.replace("__QA_CYCLE__", &index.to_string())
            );
            let close_script = format!("{page_probe}\n{close_script}");
            let dispatch_before = trace.count(STUDIO_LABEL, "button-dispatched");
            let toggle_before = trace.count("native", "toggle-enter");
            let toggle_window_before = trace.count("native", "toggle-window-ok");
            let toggle_complete_before = trace.count("native", "toggle-complete");
            let toggle_error_before = trace.count("native", "toggle-error");
            let close_dispatch_before = trace.count(label, "close-dispatched");
            let close_before = trace.count("native", "close-enter");
            let close_complete_before = trace.count("native", "close-complete");
            let close_error_before = trace.count("native", "close-error");
            let mount_before = trace.count(label, "cinema-mounted");
            let renderer_trace_start = trace.snapshot().len();
            let (clicked, open_eval_timeout, open_dispatched) = wait_for_action_ack(
                &trace,
                &studio,
                &opening_script,
                STUDIO_LABEL,
                "button-dispatched",
                dispatch_before,
                "studio-open-eval-error",
                budget(Duration::from_secs(30)),
            );
            mark_phase(
                &trace,
                &phase_file,
                &format!("wait_for_native_open_{}", index + 1),
            );
            let native_open_confirmed = || {
                trace.count("native", "toggle-window-ok") > toggle_window_before
                    && trace.count("native", "toggle-complete") > toggle_complete_before
                    && handle.get_webview_window(label).is_some()
            };
            if open_dispatched {
                let _ = wait_for(budget(Duration::from_secs(35)), || {
                    native_open_confirmed()
                        || trace.count("native", "toggle-error") > toggle_error_before
                });
            }
            // Recheck at the deadline: a transition completed on the last
            // event-loop turn is success only if ALL native evidence is present.
            let opened = open_dispatched && native_open_confirmed();
            let window_registered = handle.get_webview_window(label).is_some();
            mark_phase(
                &trace,
                &phase_file,
                &format!("check_native_geometry_{}", index + 1),
            );
            let native_geometry = if opened {
                let worker = handle.clone();
                // Native getters dispatch through the WebView/event loop and may
                // block independently of the polling deadline. Bound the whole
                // geometry probe without weakening any fullscreen assertion.
                run_bounded(budget(Duration::from_secs(20)), move || {
                    let fullscreen = wait_for(Duration::from_secs(6), || {
                        let Some(window) = worker.get_webview_window(windows::CINEMA_LABEL) else {
                            return false;
                        };
                        window.is_visible().unwrap_or(false)
                            && window.is_fullscreen().unwrap_or(false)
                    });
                    let mut geometry_ok = false;
                    let mut focused = false;
                    let mut geometry = serde_json::Value::Null;
                    if let Some(window) = worker.get_webview_window(windows::CINEMA_LABEL) {
                        if fullscreen {
                            geometry_ok = wait_for(Duration::from_secs(2), || {
                                let (Ok(pos), Ok(size), Ok(Some(monitor))) = (
                                    window.outer_position(),
                                    window.outer_size(),
                                    window.current_monitor(),
                                ) else {
                                    return false;
                                };
                                let near = |a: i64, b: i64| (a - b).abs() <= 2;
                                geometry = serde_json::json!({
                                    "window": [pos.x as i64, pos.y as i64, size.width as i64, size.height as i64],
                                    "monitor": [monitor.position().x as i64, monitor.position().y as i64,
                                        monitor.size().width as i64, monitor.size().height as i64]
                                });
                                near(pos.x as i64, monitor.position().x as i64)
                                    && near(pos.y as i64, monitor.position().y as i64)
                                    && near(size.width as i64, monitor.size().width as i64)
                                    && near(size.height as i64, monitor.size().height as i64)
                            });
                            focused = window.is_focused().unwrap_or(false);
                        }
                    }
                    (fullscreen, geometry_ok, geometry, focused)
                })
            } else {
                None
            };
            let geometry_timed_out = opened && native_geometry.is_none();
            let (fullscreen, geometry_ok, geometry, focused) =
                native_geometry.unwrap_or((false, false, serde_json::Value::Null, false));
            mark_phase(
                &trace,
                &phase_file,
                &format!("wait_for_cinema_mount_{}", index + 1),
            );
            let mut last_eval = Instant::now() - Duration::from_millis(250);
            let mut mount_probe_queued = false;
            let mut mount_probe_attempts = 0;
            // Native fullscreen and actual Cinema document mount are distinct.
            // Do not dispatch Escape during navigation / a cold WebView2 boot.
            let cinema_mounted = opened
                && wait_for(budget(Duration::from_secs(30)), || {
                    if trace.count(label, "cinema-mounted") > mount_before {
                        return true;
                    }
                    if !mount_probe_queued
                        && mount_probe_attempts < 3
                        && last_eval.elapsed() >= Duration::from_millis(250)
                    {
                        if let Some(window) = handle.get_webview_window(label) {
                            let (sent, timed_out) =
                                trace_eval(&trace, &window, page_probe, "cinema-eval-error");
                            mount_probe_queued = sent || timed_out;
                            mount_probe_attempts += 1;
                        }
                        last_eval = Instant::now();
                    }
                    false
                });
            mark_phase(
                &trace,
                &phase_file,
                &format!("wait_for_cinema_frame_{}", index + 1),
            );
            let frame_rendered = cinema_mounted
                && wait_for(budget(Duration::from_secs(15)), || {
                    trace
                        .snapshot()
                        .iter()
                        .skip(renderer_trace_start)
                        .any(|entry| {
                            entry["source"] == label
                                && entry["stage"] == "cinema-first-frame"
                                && entry["details"]["canvas2dAvailable"] == true
                                && entry["details"]["domMarkupLength"].as_u64().unwrap_or(0) > 0
                        })
                });
            // The production default Cinema scene is CPU-first. Do not opt
            // into a different GPU mode in a native window-lifecycle smoke test:
            // shader correctness is exercised separately in the browser suite.
            // Verify the actual default scene requested no GPU worker at all.
            let renderer_events = trace.snapshot();
            let mut worker_started = false;
            let mut cpu_default = false;
            let mut attempted_fallback = false;
            for entry in renderer_events.iter().skip(renderer_trace_start) {
                if entry["source"] != label {
                    continue;
                }
                match entry["stage"].as_str() {
                    Some("cinema-shader-worker-started") => worker_started = true,
                    Some("cinema-shader-not-requested") => cpu_default = true,
                    Some("cinema-shader-fallback") => attempted_fallback = true,
                    _ => {}
                }
            }
            let renderer_verified =
                frame_rendered && cpu_default && !worker_started && !attempted_fallback;
            // A mounted page already reported its real URL. Avoid a concurrent
            // native WebView2 URL query immediately before closing its controller.
            // Native URL probing is diagnostic only when mount never succeeds.
            let mounted_url = if opened && !cinema_mounted {
                cinema_url_probe(&handle)
            } else if cinema_mounted {
                serde_json::json!({"status": "confirmed-by-frontend-mount"})
            } else {
                serde_json::Value::Null
            };
            mark_phase(
                &trace,
                &phase_file,
                &format!("dispatch_close_{}", index + 1),
            );
            let (close_clicked, close_eval_timeout, close_dispatched) = if cinema_mounted {
                if let Some(window) = handle.get_webview_window(label) {
                    wait_for_action_ack(
                        &trace,
                        &window,
                        &close_script,
                        label,
                        "close-dispatched",
                        close_dispatch_before,
                        "cinema-close-eval-error",
                        budget(Duration::from_secs(30)),
                    )
                } else {
                    (false, false, false)
                }
            } else {
                (false, false, false)
            };
            mark_phase(
                &trace,
                &phase_file,
                &format!("wait_for_native_close_{}", index + 1),
            );
            let native_close_confirmed = || {
                handle.get_webview_window(label).is_none()
                    && trace.count("native", "close-complete") > close_complete_before
            };
            if close_dispatched {
                let _ = wait_for(budget(Duration::from_secs(30)), || {
                    native_close_confirmed()
                        || trace.count("native", "close-error") > close_error_before
                });
            }
            let closed = close_dispatched && handle.get_webview_window(label).is_none();
            let close_completed = close_dispatched && native_close_confirmed();
            let diagnostic_native_close = if opened && !cinema_mounted {
                mark_phase(&trace, &phase_file, "diagnostic_close_unmounted_cinema");
                close_unmounted_cinema(&handle)
            } else {
                serde_json::json!({"status": "not-run"})
            };
            let restore_probe = if close_completed {
                let window = studio.clone();
                run_bounded(budget(Duration::from_secs(8)), move || {
                    let visible = window.is_visible().unwrap_or(false);
                    let focused = visible
                        && wait_for(Duration::from_millis(750), || {
                            window.is_focused().unwrap_or(false)
                        });
                    (visible, focused)
                })
            } else {
                None
            };
            let restore_timed_out = close_completed && restore_probe.is_none();
            let (restored, studio_focused) = restore_probe.unwrap_or((false, false));
            let restored_view_before = trace.count(STUDIO_LABEL, "studio-cinema-restored");
            let restored_view_script = r#"
                (() => {
                    const start = performance.now();
                    const probe = () => {
                        const root = document.querySelector('.studio-root');
                        if (root?.dataset.studioView === 'immersive' &&
                            root.querySelector('[data-action="toggle-cinema"]')?.getAttribute('aria-pressed') === 'false') {
                            window.__agNativeFullscreenQaTrace?.('studio-cinema-restored', {});
                        } else if (performance.now() - start < 8000) setTimeout(probe, 50);
                    };
                    probe();
                })();
            "#;
            let (_, _, immersive_restored) = if restored {
                wait_for_action_ack(
                    &trace,
                    &studio,
                    restored_view_script,
                    STUDIO_LABEL,
                    "studio-cinema-restored",
                    restored_view_before,
                    "studio-cinema-restore-error",
                    budget(Duration::from_secs(12)),
                )
            } else {
                (false, false, false)
            };
            let button_dispatched =
                trace.count(STUDIO_LABEL, "button-dispatched") > dispatch_before;
            let native_toggle_entered = trace.count("native", "toggle-enter") > toggle_before;
            let native_close_entered = trace.count("native", "close-enter") > close_before;
            let failure_stage = if !open_dispatched {
                Some("Studio button acknowledgement")
            } else if !opened {
                Some("Native open completion")
            } else if !fullscreen || !geometry_ok {
                Some("Native fullscreen geometry")
            } else if !cinema_mounted {
                Some("Cinema mount")
            } else if !renderer_verified {
                Some("CPU frame")
            } else if !close_dispatched {
                Some("Cinema close acknowledgement")
            } else if !close_completed {
                Some("Native close completion")
            } else if !restored || !immersive_restored {
                Some("Studio restoration / selected Cinema view")
            } else {
                None
            };
            cycles.push(serde_json::json!({
                "exitMethod": if index == 0 { "Escape" } else { "Exit button" },
                "failureStage": failure_stage,
                "studioClickScheduled": clicked,
                "studioClickEvalTimedOut": open_eval_timeout,
                "studioButtonDispatched": button_dispatched,
                "nativeToggleInvoked": native_toggle_entered,
                "nativeOpenConfirmed": opened,
                "windowRegistered": window_registered,
                "cinemaCloseClickScheduled": close_clicked,
                "cinemaCloseEvalTimedOut": close_eval_timeout,
                "cinemaCloseDispatched": close_dispatched,
                "nativeCloseInvoked": native_close_entered,
                "windowOpened": opened,
                "cinemaUrlAfterMountWait": mounted_url,
                "cinemaMounted": cinema_mounted,
                "canvas2dFirstFrame": frame_rendered,
                "nativeRenderer": "actual production CPU/Canvas2D default",
                "cpuBackdropSelected": cpu_default,
                "unexpectedShaderWorkerStarted": worker_started,
                "unexpectedShaderFallback": attempted_fallback,
                "nativeGpuExercise": "not requested by default; tested separately",
                "rendererVerified": renderer_verified,
                "diagnosticNativeClose": diagnostic_native_close,
                "nativeFullscreen": fullscreen,
                "coversMonitor": geometry_ok,
                "nativeGeometryQueryTimedOut": geometry_timed_out,
                "geometry": geometry,
                "cinemaFocused": focused,
                "windowClosed": closed,
                "closeTransactionCompleted": close_completed,
                "studioVisible": restored,
                "immersiveViewRestored": immersive_restored,
                "studioRestoreQueryTimedOut": restore_timed_out,
                "studioFocused": studio_focused
            }));
            // The user may switch apps while QA runs. Focus is recorded rather
            // than a false failure when Windows correctly denies foreground access.
            passed = button_dispatched
                && native_toggle_entered
                && native_close_entered
                && opened
                && fullscreen
                && geometry_ok
                && cinema_mounted
                && renderer_verified
                && close_dispatched
                && closed
                && close_completed
                && restored
                && immersive_restored;
        }

        let final_pass =
            passed && cycles.len() == 2 && listening_passed && listening_cycles.len() == 2;
        let fallback = if !final_pass && trace.count("native", "toggle-enter") == 0 {
            mark_phase(&trace, &phase_file, "diagnostic_native_probe");
            native_probe(&handle)
        } else {
            serde_json::json!({"status": "not-run"})
        };
        trace.record("native", "qa-report-snapshot", serde_json::json!({}));
        let report = serde_json::json!({
            "passed": final_pass,
            "totalDeadlineReached": Instant::now() >= qa_deadline,
            "studioMounted": studio_ready,
            "listeningCycles": listening_cycles,
            "cinemaSelected": cinema_selected,
            "cycles": cycles,
            "diagnosticNativeProbe": fallback,
            "trace": trace.snapshot()
        });
        let written = std::fs::write(
            &report_file,
            serde_json::to_string_pretty(&report).unwrap_or_default(),
        )
        .is_ok();
        mark_phase(&trace, &phase_file, "done");
        trace.record("native", "qa-exit-requested", serde_json::json!({}));
        handle.exit(if final_pass && written { 0 } else { 1 });
    });
}

/// Exercises real Studio overlay/floating controls while checking Win32 hit
/// testing and capture state. The runner uses a fresh QA-only app profile.
fn run_input_verify(handle: tauri::AppHandle, out_dir: String) {
    use std::time::{Duration, Instant};

    fn bounded<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(work());
        });
        rx.recv_timeout(Duration::from_secs(3)).ok()
    }
    fn wait_for(timeout: Duration, mut condition: impl FnMut() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if condition() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }
    fn dispatch(
        trace: &FullscreenQaTrace,
        window: &tauri::WebviewWindow,
        token: &str,
        selector: &str,
    ) -> bool {
        let source = window.label().to_string();
        let script = format!(
            r#"(() => {{
            const token = {token};
            const control = document.querySelector({selector});
            if (document.documentElement.dataset.afterglowBoot !== 'mounted' || !control) return;
            const seen = window.__agInputQaSeen ||= {{}};
            if (seen[token]) return;
            seen[token] = true;
            const ipc = window.__TAURI_INTERNALS__;
            ipc.invoke('fullscreen_qa_trace', {{ stage: token, details: {{ executed: true }} }}).catch(() => {{}});
            control.click();
            ipc.invoke('fullscreen_qa_trace', {{ stage: token + '-after', details: {{ checked: control.checked ?? null, disabled: control.disabled ?? false }} }}).catch(() => {{}});
        }})()"#,
            token = serde_json::to_string(token).unwrap(),
            selector = serde_json::to_string(selector).unwrap()
        );
        let started = Instant::now();
        let mut last_eval = Instant::now() - Duration::from_secs(1);
        let mut attempts = 0;
        wait_for(Duration::from_secs(25), || {
            if trace.count(&source, token) > 0 {
                return true;
            }
            if attempts < 20
                && started.elapsed() < Duration::from_secs(22)
                && last_eval.elapsed() >= Duration::from_millis(500)
            {
                let win = window.clone();
                let js = script.clone();
                let result = bounded(move || win.eval(js).map_err(|e| e.to_string()));
                attempts += 1;
                last_eval = Instant::now();
                // Each action is deduplicated in the page, even if eval was queued
                // before a late acknowledgement.
                let _ = result;
            }
            false
        })
    }

    std::thread::spawn(move || {
        let dir = std::path::PathBuf::from(out_dir);
        let _ = std::fs::create_dir_all(&dir);
        let report_file = dir.join("input_verify.json");
        let trace = handle.state::<FullscreenQaTrace>();
        let mut report = serde_json::json!({"passed": false});
        let result = (|| -> Result<(), String> {
            let studio = handle
                .get_webview_window(STUDIO_LABEL)
                .ok_or("Missing Studio window")?;
            if !dispatch(
                &trace,
                &studio,
                "overlay-open-dispatched",
                "[data-action='toggle-overlay']:not(:checked)",
            ) {
                return Err("Studio overlay input did not dispatch".into());
            }
            report["overlayButtonDispatched"] = true.into();
            let mut overlay = Vec::new();
            let overlay_ready = wait_for(Duration::from_secs(30), || {
                let app = handle.clone();
                if let Some(rows) = bounded(move || {
                    app.try_state::<AppState>()
                        .map(|s| s.windows.verify_overlays(&app))
                        .unwrap_or_default()
                }) {
                    report["lastOverlayProbe"] = serde_json::json!(&rows);
                    if !rows.is_empty()
                        && rows.iter().all(|r| {
                            r.click_through_passed
                                && r.sampled_points_passed
                                && r.no_mouse_capture
                                && r.has_layered
                                && r.has_noactivate
                                && r.visible
                        })
                    {
                        overlay = rows;
                        return true;
                    }
                }
                false
            });
            if !overlay_ready {
                let win = studio.clone();
                let _ = bounded(move || {
                    win.eval(r#"window.__TAURI_INTERNALS__.invoke('fullscreen_qa_trace', {stage:'overlay-ui-status',details:{text:(document.querySelector('.status-pill-text')?.textContent||'').slice(0,350),checked:document.querySelector('[data-action="toggle-overlay"]')?.checked??null}}).catch(()=>{});"#)
                });
                std::thread::sleep(Duration::from_millis(500));
                return Err(
                    "Overlay never achieved verified click-through and capture-free state".into(),
                );
            }
            report["overlays"] = serde_json::to_value(&overlay).map_err(|e| e.to_string())?;
            let labels: Vec<_> = overlay.iter().map(|row| row.label.clone()).collect();
            let mounted = wait_for(Duration::from_secs(20), || {
                labels
                    .iter()
                    .all(|label| trace.count(label, "frontend-boot-mounted") > 0)
            });
            report["overlayMounted"] = mounted.into();
            if !mounted {
                return Err("Overlay renderer did not mount".into());
            }
            let first_frame = wait_for(Duration::from_secs(15), || {
                let events = trace.snapshot();
                labels.iter().all(|label| {
                    events.iter().any(|event| {
                        event["source"] == label.as_str()
                            && event["stage"] == "overlay-first-frame"
                            && event["details"]["canvas2dAvailable"] == true
                            && event["details"]["domMarkupLength"].as_u64().unwrap_or(0) > 0
                    })
                })
            });
            report["overlayFirstFrame"] = first_frame.into();
            if !first_frame {
                return Err("Visible overlay did not render a Canvas2D/DOM lyric frame".into());
            }
            if !dispatch(
                &trace,
                &studio,
                "overlay-close-dispatched",
                "[data-action='toggle-overlay']:checked",
            ) {
                return Err("Studio overlay close input did not dispatch".into());
            }
            let closed = wait_for(Duration::from_secs(20), || {
                labels
                    .iter()
                    .all(|label| handle.get_webview_window(label).is_none())
            });
            report["overlayClosed"] = closed.into();
            if !closed {
                return Err("Overlay window was not destroyed".into());
            }

            if !dispatch(
                &trace,
                &studio,
                "floating-open-dispatched",
                "button[data-action='toggle-floating']",
            ) {
                return Err("Studio floating input did not dispatch".into());
            }
            let label = windows::FLOATING_LABEL;
            let ready = wait_for(Duration::from_secs(25), || {
                handle.get_webview_window(label).is_some()
                    && trace.count(label, "frontend-boot-mounted") > 0
            });
            if !ready {
                return Err("Floating lyrics did not mount".into());
            }
            let floating = handle
                .get_webview_window(label)
                .ok_or("Floating window missing")?;
            let w = floating.clone();
            let geometry = bounded(move || {
                let hwnd = w.hwnd().ok()?.0 as isize;
                let size = w.outer_size().ok()?;
                let scale = w.scale_factor().ok()?;
                let capture = afterglow_platform_win::mouse_capture_for_window(hwnd);
                Some((size.width, size.height, scale, capture))
            })
            .flatten()
            .ok_or("Floating native geometry query failed")?;
            let bounded_size = geometry.0 > 0
                && geometry.1 > 0
                && geometry.0 as f64 <= (480.0 * geometry.2)
                && geometry.1 as f64 <= (200.0 * geometry.2);
            let no_capture = geometry.3 == Some(0);
            report["floating"] = serde_json::json!({"mounted":true,"width":geometry.0,"height":geometry.1,"scale":geometry.2,"boundedSize":bounded_size,"noMouseCapture":no_capture});
            if !bounded_size || !no_capture {
                return Err("Floating window was oversized or captured the mouse".into());
            }
            if physical_pointer_qa::enabled() {
                match physical_pointer_qa::verify_floating_drag(&trace, &floating) {
                    Ok(value) => report["physicalPointer"] = value,
                    Err(error) => {
                        report["physicalPointer"] =
                            serde_json::json!({"status":"failed","reason":error});
                        return Err(error);
                    }
                }
            } else {
                report["physicalPointer"] = serde_json::json!({"status":"not_requested"});
            }
            if !dispatch(
                &trace,
                &floating,
                "floating-close-dispatched",
                "button[data-action='close']",
            ) {
                return Err("Floating close button did not dispatch".into());
            }
            let floating_closed = wait_for(Duration::from_secs(20), || {
                handle.get_webview_window(label).is_none()
            });
            report["floatingClosed"] = floating_closed.into();
            if !floating_closed {
                return Err("Floating native window was not destroyed".into());
            }
            // Studio must remain interactive after both overlay and floating close.
            if !dispatch(
                &trace,
                &studio,
                "studio-after-children",
                "button[data-action='toggle-preview']",
            ) {
                return Err(
                    "Studio controls were not responsive after child windows closed".into(),
                );
            }
            report["studioStillResponsive"] = true.into();

            // Exercise the real Settings WebView's self-close IPC, then reopen
            // once. Both transactions must remove the native label while the
            // Studio remains alive.
            for cycle in 1..=2 {
                let drawer_token = format!("prefs-drawer-open-{cycle}");
                if !dispatch(
                    &trace,
                    &studio,
                    &drawer_token,
                    "button[data-action='toggle-inspector'][aria-expanded='false']",
                ) {
                    return Err("Studio Tune controls drawer did not open".into());
                }
                let open_token = format!("prefs-open-{cycle}");
                if !dispatch(
                    &trace,
                    &studio,
                    &open_token,
                    "#studio-controls:not([hidden]) button[data-action='open-settings']",
                ) {
                    return Err("Studio Preferences open input did not dispatch".into());
                }
                let prefs_label = windows::SETTINGS_LABEL;
                let ready = wait_for(Duration::from_secs(20), || {
                    handle.get_webview_window(prefs_label).is_some()
                        && trace.count(prefs_label, "frontend-boot-mounted") >= cycle
                });
                if !ready {
                    return Err("Preferences WebView did not mount".into());
                }
                let prefs = handle
                    .get_webview_window(prefs_label)
                    .ok_or("Missing Preferences window")?;
                if cycle == 1 {
                    // Real mounted Preferences is the only updater action
                    // surface. Offline QA must deny every action without
                    // reading credentials or touching network/installer paths.
                    let probe = prefs.clone();
                    let _ = bounded(move || {
                        probe.eval(r#"
                        (() => {
                            if (window.__agUpdaterQaProbe) return;
                            window.__agUpdaterQaProbe = true;
                            const ipc = window.__TAURI_INTERNALS__;
                            (async () => {
                                const rows = [];
                                for (const [name,args] of [
                                    ['get_update_status', {}],
                                    ['check_for_updates', {}],
                                    ['set_periodic_update_checks', {enabled:true}],
                                    ['download_available_update', {}],
                                    ['install_verified_update', {}],
                                    ['discard_update', {}],
                                ]) rows.push(await ipc.invoke(name,args));
                                const disabled = rows.every(s => s.phase === 'disabled'
                                    && s.disabledReason === 'qa' && !s.periodicChecks
                                    && !s.version && !s.receivedBytes);
                                await ipc.invoke('fullscreen_qa_trace',{stage:'updater-preferences-qa-disabled',details:{disabled}});
                            })().catch(() => {});
                        })()
                    "#)
                    });
                    if !wait_for(Duration::from_secs(20), || {
                        trace.snapshot().iter().any(|event| {
                            event["source"] == windows::SETTINGS_LABEL
                                && event["stage"] == "updater-preferences-qa-disabled"
                                && event["details"]["disabled"] == true
                        })
                    }) {
                        return Err("Preferences updater ignored offline QA policy".into());
                    }
                    report["updaterPreferencesQaDisabled"] = true.into();
                }
                let close_token = format!("prefs-close-{cycle}");
                if !dispatch(
                    &trace,
                    &prefs,
                    &close_token,
                    if cycle == 1 {
                        ".settings-header button[data-action='close']"
                    } else {
                        ".settings-footer button[data-action='close']"
                    },
                ) {
                    return Err("Preferences close input did not dispatch".into());
                }
                drop(prefs);
                if !wait_for(Duration::from_secs(20), || {
                    handle.get_webview_window(prefs_label).is_none()
                }) {
                    return Err("Preferences native close did not remove the window".into());
                }
                let close_drawer_token = format!("prefs-drawer-close-{cycle}");
                if !dispatch(
                    &trace,
                    &studio,
                    &close_drawer_token,
                    "#studio-controls:not([hidden]) button[data-action='close-inspector']",
                ) {
                    return Err("Studio Tune controls drawer did not close".into());
                }
            }
            report["preferencesSelfCloseCycles"] = 2.into();

            // The input smoke profile is isolated. Simulate repeated actual
            // Lyrics drawer opening/closing and manual style selection, then
            // check the native persisted setting for every click. All four
            // styles are unpinned in defaults, so only the initial transition
            // away from pinned Ship is allowed to replace the native tray menu.
            if !wait_for(Duration::from_secs(8), || {
                tray::refresh_counts(&handle).is_some_and(|(_, _, queued)| !queued)
            }) {
                return Err("Tray refresh did not settle before style stress".into());
            }
            let before = tray::refresh_counts(&handle).ok_or("Missing tray refresh counters")?;
            let stress_script = r#"(() => {
                if (window.__agTrayStyleStress) return;
                window.__agTrayStyleStress = true;
                const ipc = window.__TAURI_INTERNALS__;
                const send = (stage, details) => ipc.invoke('fullscreen_qa_trace', {stage, details}).catch(() => {});
                const delay = ms => new Promise(resolve => setTimeout(resolve, ms));
                const waitFor = async predicate => {
                    const deadline = performance.now() + 6000;
                    while (performance.now() < deadline) {
                        if (await predicate()) return;
                        await delay(50);
                    }
                    throw new Error('Timed out awaiting style or drawer state');
                };
                const click = selector => {
                    const control = document.querySelector(selector);
                    if (!control || control.disabled) throw new Error('Missing control: ' + selector);
                    control.click();
                };
                const open = id => {
                    const el = document.querySelector(id);
                    return !!el && !el.hidden;
                };
                (async () => {
                    await send('tray-style-stress-start', {});
                    const styles = ['Constellation', 'Web', 'Silk', 'Butter'];
                    for (let i = 0; i < 12; i++) {
                        click('button[data-action="open-lyrics-controls"]');
                        await waitFor(() => open('#studio-controls'));
                        click('#studio-controls button[data-action="close-inspector"]');
                        await waitFor(() => !open('#studio-controls'));
                        click('button[data-action="open-library"]');
                        await waitFor(() => open('#studio-library'));
                        const style = styles[i % styles.length];
                        click('#studio-library .gallery-card[data-style="' + style + '"]');
                        await waitFor(async () => {
                            const settings = await ipc.invoke('get_settings');
                            return settings.selectedStyle === style && settings.selectedEngine === 'Kinetic';
                        });
                        click('#studio-library button[data-action="close-sidebar"]');
                        await waitFor(() => !open('#studio-library'));
                    }
                    await send('tray-style-stress-complete', {cycles: 12});
                })().catch(error => send('tray-style-stress-error', {error: String(error).slice(0, 350)}));
            })()"#;
            let stress = studio.clone();
            let _ = bounded(move || stress.eval(stress_script));
            let stress_finished = wait_for(Duration::from_secs(70), || {
                trace.count(STUDIO_LABEL, "tray-style-stress-complete") > 0
                    || trace.count(STUDIO_LABEL, "tray-style-stress-error") > 0
            });
            if !stress_finished || trace.count(STUDIO_LABEL, "tray-style-stress-error") > 0 {
                return Err("Native Lyrics drawer/style persistence stress failed".into());
            }
            if !wait_for(Duration::from_secs(8), || {
                tray::refresh_counts(&handle)
                    .is_some_and(|(requests, _, queued)| !queued && requests >= before.0 + 12)
            }) {
                return Err("Tray refresh did not settle after style stress".into());
            }
            let after = tray::refresh_counts(&handle).ok_or("Missing tray refresh counters")?;
            let requests = after.0.saturating_sub(before.0);
            let replacements = after.1.saturating_sub(before.1);
            report["trayMenuStress"] = serde_json::json!({
                "cycles": 12,
                "requests": requests,
                "nativeMenuReplacements": replacements,
                "passed": requests >= 12 && replacements <= 2,
            });
            if requests < 12 || replacements > 2 {
                return Err(
                    "Unrelated style saves caused excessive native tray menu replacements".into(),
                );
            }
            // A real mounted Studio must not be able to turn the legacy
            // shader QA IPC into arbitrary filesystem I/O. The probe directory
            // is beneath this isolated run's report directory and must remain
            // absent. Never try the command on a real user path.
            let probe = dir.join("qa-denial-probe");
            if probe.exists() {
                return Err("QA denial probe directory must be absent".into());
            }
            let probe_path = serde_json::to_string(&probe.to_string_lossy()).unwrap();
            let script = format!(
                r#"(() => {{
                    if (window.__agQaDeniedProbe) return;
                    window.__agQaDeniedProbe = true;
                    const ipc = window.__TAURI_INTERNALS__;
                    (async () => {{
                        const outDir = {probe_path};
                        const deny = async (name, args) => {{
                            try {{ await ipc.invoke(name, args); return false; }}
                            catch (error) {{ return String(error).includes('Shader verification I/O is not enabled'); }}
                        }};
                        const png = await deny('save_stage7_artifact', {{outDir,filename:'stage7_mode_0_fluidSimulation.png',base64Content:'iVBORw0KGgo='}});
                        const phase = await deny('write_stage71_phase', {{outDir,phase:'done'}});
                        const signal = await deny('read_stage71_signal', {{outDir}});
                        const finish = await deny('finish_stage7_bench', {{outDir,reportJson:'{{}}',reportName:'stage7_verify.json'}});
                        const credentials = await ipc.invoke('get_credential_status');
                        const updateStatus = await ipc.invoke('get_update_status');
                        const updateDeny = async (name,args) => {{
                            try {{ await ipc.invoke(name,args); return false; }}
                            catch(error) {{ return String(error).includes('Updater actions require Afterglow Preferences'); }}
                        }};
                        const updaterActionsDenied = (await Promise.all([
                            updateDeny('check_for_updates', {{}}),
                            updateDeny('set_periodic_update_checks', {{enabled:true}}),
                            updateDeny('download_available_update', {{}}),
                            updateDeny('install_verified_update', {{}}),
                            updateDeny('discard_update', {{}}),
                        ])).every(Boolean);
                        const updaterQa = updateStatus.phase==='disabled' && updateStatus.disabledReason==='qa' && !updateStatus.periodicChecks;
                        await ipc.invoke('fullscreen_qa_trace', {{stage:'shader-qa-io-denied',details:{{png,phase,signal,finish,offlineCredentials:!credentials.musixmatchConfigured&&!credentials.ciderConfigured,updaterActionsDenied,updaterQa}}}});
                    }})().catch(() => {{}});
                }})()"#
            );
            let win = studio.clone();
            let _ = bounded(move || win.eval(script));
            if !wait_for(Duration::from_secs(20), || {
                trace.snapshot().iter().any(|event| {
                    event["source"] == STUDIO_LABEL
                        && event["stage"] == "shader-qa-io-denied"
                        && event["details"]["png"] == true
                        && event["details"]["phase"] == true
                        && event["details"]["signal"] == true
                        && event["details"]["finish"] == true
                        && event["details"]["offlineCredentials"] == true
                        && event["details"]["updaterActionsDenied"] == true
                        && event["details"]["updaterQa"] == true
                })
            }) || probe.exists()
            {
                return Err("Shader QA isolation or offline credential mode failed".into());
            }
            report["shaderQaIoDenied"] = true.into();
            report["updaterQaDenied"] = true.into();
            Ok(())
        })();
        report["passed"] = result.is_ok().into();
        if let Err(error) = &result {
            report["failure"] = error.clone().into();
        }
        report["trace"] = serde_json::json!(trace.snapshot());
        let _ = std::fs::write(
            &report_file,
            serde_json::to_string_pretty(&report).unwrap_or_default(),
        );
        handle.exit(if result.is_ok() { 0 } else { 1 });
    });
}

fn run_stage9_verify(handle: tauri::AppHandle, out_dir: String) {
    use afterglow_platform_win::credentials::{
        delete_named_credential, read_named_credential, write_named_credential,
    };
    use afterglow_platform_win::{
        enumerate_displays, platform_capabilities, set_keep_display_awake,
    };

    std::thread::spawn(move || {
        let dir = std::path::PathBuf::from(&out_dir);
        let _ = std::fs::create_dir_all(&dir);
        let phase_file = dir.join("stage71_phase.txt");
        let signal_file = dir.join("stage71_signal.txt");
        let wait_signal = |expected: &str| {
            let start = std::time::Instant::now();
            while start.elapsed() < std::time::Duration::from_secs(15) {
                if let Ok(s) = std::fs::read_to_string(&signal_file) {
                    if s.trim() == expected {
                        return true;
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(80));
            }
            false
        };

        std::thread::sleep(std::time::Duration::from_millis(2200));

        // 1. Capture clean Studio first.
        let _ = std::fs::write(&phase_file, "capture_s9_studio");
        let _ = wait_signal("s9_studio_ok");

        // 2. Open Preferences alone & capture top + scrolled bottom (Keep-Awake + Credentials).
        if let Some(st) = handle.try_state::<AppState>() {
            let _ = st.windows.open_settings(&handle, false);
        }
        std::thread::sleep(std::time::Duration::from_millis(1200));
        let _ = std::fs::write(&phase_file, "capture_s9_prefs");
        let _ = wait_signal("s9_prefs_ok");

        let h_pref_scroll = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            if let Some(w) = h_pref_scroll.get_webview_window(windows::SETTINGS_LABEL) {
                let _ = w.eval("const b = document.querySelector('.settings-body'); if (b) b.scrollTop = b.scrollHeight;");
            }
        });
        std::thread::sleep(std::time::Duration::from_millis(450));
        let _ = std::fs::write(&phase_file, "capture_s9_prefs_bottom");
        let _ = wait_signal("s9_prefs_bottom_ok");

        // 3. Open Floating Mini-Player alone & capture cleanly.
        if let Some(st) = handle.try_state::<AppState>() {
            let _ = st.windows.close_settings(&handle, false);
            let _ = st.windows.open_floating(&handle, false);
            tray::rebuild_tray_menu(&handle);
        }
        std::thread::sleep(std::time::Duration::from_millis(1200));
        let _ = std::fs::write(&phase_file, "capture_s9_floating");
        let _ = wait_signal("s9_floating_ok");

        // 4. Close Floating, enable Overlay (reflecting in tray snapshot without overwriting disk), capture Overlay cleanly.
        let h_ov = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            if let Some(st) = h_ov.try_state::<AppState>() {
                st.windows.close_floating(&h_ov, false);
                let resolved = {
                    let mut g = st.settings.lock().unwrap_or_else(|e| e.into_inner());
                    g.overlay_enabled = true;
                    g.overlay_always_on_top = true;
                    g.clone()
                };
                let _ = st.windows.sync_overlays(&h_ov, &resolved);
                tray::rebuild_tray_menu(&h_ov);
            }
        });
        std::thread::sleep(std::time::Duration::from_millis(1300));
        let _ = std::fs::write(&phase_file, "capture_s9_overlay");
        let _ = wait_signal("s9_overlay_ok");

        // 5. Gather live OS checks (overlay Win32 styles + WindowFromPoint, DPI, tray, credentials, keep-awake).
        let (tx, rx) = std::sync::mpsc::channel();
        let h2 = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            let st = h2.try_state::<AppState>();
            let overlays = st
                .as_ref()
                .map(|s| s.windows.verify_overlays(&h2))
                .unwrap_or_default();
            let win_state = st
                .as_ref()
                .map(|s| s.windows.snapshot(&h2, true))
                .unwrap_or(windows::WindowStateDto {
                    settings_open: false,
                    floating_open: false,
                    cinema_open: false,
                    studio_fullscreen: false,
                    overlay_enabled: false,
                    overlay_count: 0,
                    overlay_labels: Vec::new(),
                    overlay_display_ids: Vec::new(),
                    last_overlay_stole_focus: false,
                });
            let tray_items = tray::describe_tray_menu(&h2);
            let tray_active = st.as_ref().map(|s| s.is_tray_active()).unwrap_or(false);
            let settings_path = st
                .as_ref()
                .map(|s| s.settings_path.display().to_string())
                .unwrap_or_default();
            let settings_raw = std::fs::read_to_string(&settings_path).unwrap_or_default();
            let _ = tx.send((overlays, win_state, tray_items, tray_active, settings_raw));
        });
        let (overlays, win_state, tray_items, tray_active, settings_raw) = rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap_or_else(|_| {
                panic!("Timed out collecting Stage 9 main-thread state");
            });

        // 6. Test Credential Manager ephemeral round-trip + verify zero secret leakage in settings.json.
        let test_target = format!(
            "app.afterglow.windows.credentials/stage9.verify.{}",
            std::process::id()
        );
        let sentinel = "AG_STAGE9_SENTINEL_DO_NOT_LEAK";
        let cred_write_ok = write_named_credential(&test_target, sentinel).is_ok();
        let cred_read_ok = read_named_credential(&test_target).as_deref() == Some(sentinel);
        let cred_delete_ok = delete_named_credential(&test_target).is_ok();
        let cred_gone_ok = read_named_credential(&test_target).is_none();
        let settings_leak_free = !settings_raw.contains("musixmatchAPIKey\":\"")
            && !settings_raw.contains("ciderAppToken\":\"")
            && !settings_raw.contains(sentinel);

        // 7. Test keep-awake Win32 call.
        let keep_awake_on = set_keep_display_awake(true);
        let keep_awake_off = set_keep_display_awake(false);

        // 8. Close Overlay, open Cinema alone, capture cleanly.
        if let Some(st) = handle.try_state::<AppState>() {
            st.windows.close_all_overlays(&handle);
            let _ = st.windows.open_cinema(&handle, None, false);
            tray::rebuild_tray_menu(&handle);
        }
        std::thread::sleep(std::time::Duration::from_millis(1600));
        let _ = std::fs::write(&phase_file, "capture_s9_cinema");
        let _ = wait_signal("s9_cinema_ok");

        // 9. Close all child windows, allow Win32 WM_DESTROY to drain, and verify closure.
        let h4 = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            if let Some(st) = h4.try_state::<AppState>() {
                st.windows.close_all_child_windows(&h4);
                let mut g = st.settings.lock().unwrap_or_else(|e| e.into_inner());
                g.overlay_enabled = false;
            }
        });
        std::thread::sleep(std::time::Duration::from_millis(350));
        let (tx2, rx2) = std::sync::mpsc::channel();
        let h5 = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            if let Some(st) = h5.try_state::<AppState>() {
                let _ = tx2.send(st.windows.snapshot(&h5, false));
            }
        });
        let win_after_close = rx2.recv_timeout(std::time::Duration::from_secs(5)).ok();

        let displays = enumerate_displays();
        let caps = platform_capabilities();
        let report = serde_json::json!({
            "capabilities": caps,
            "displays": displays,
            "trayActive": tray_active,
            "trayMenuItems": tray_items,
            "windowsOpen": win_state,
            "overlays": overlays,
            "windowsAfterClose": win_after_close,
            "credentials": {
                "writeOk": cred_write_ok,
                "readOk": cred_read_ok,
                "deleteOk": cred_delete_ok,
                "goneAfterDelete": cred_gone_ok,
                "settingsLeakFree": settings_leak_free
            },
            "keepAwake": {
                "enableOk": keep_awake_on,
                "disableOk": keep_awake_off
            }
        });
        let _ = std::fs::write(
            dir.join("stage9_verify.json"),
            serde_json::to_string_pretty(&report).unwrap_or_default(),
        );
        let _ = std::fs::write(&phase_file, "s9_done");
        handle.exit(0);
    });
}

fn url_encode(input: &str) -> String {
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
