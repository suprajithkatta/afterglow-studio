//! Windows-specific platform abstraction layer for Afterglow Desktop.
//!
//! Stage 3 provides the clean boundary for display enumeration, app data paths,
//! Win32 window-style helpers, and OS capability reporting. GSMTC playback monitoring,
//! WASAPI loopback capture, Credential Manager secrets, Toast notifications, and
//! `SetThreadExecutionState` keep-awake hooks will be added here in subsequent stages.

pub mod credentials;
pub mod gsmtc;
pub mod power;
pub mod wasapi;

pub use credentials::{delete_credential, read_credential, write_credential, CredentialAccount};
pub use gsmtc::{
    probe_sessions_once, GsmtcEvent, GsmtcMonitor, GsmtcPlaybackSnapshot, GsmtcPlayerFilter,
    GsmtcPlayerKind, GsmtcSessionSummary, GsmtcTimelineTracker, TimelineSyncDecision,
    MAX_TIMELINE_EXTRAPOLATION_SECS,
};
pub use power::set_keep_display_awake;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
pub use wasapi::{
    enumerate_output_devices, AudioDeviceInfo, AudioFormatInfo, WasapiEvent, WasapiLoopbackCapture,
    DEFAULT_WINDOW_SAMPLES,
};

/// Metadata for a connected Windows monitor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayInfo {
    pub id: String,
    pub name: String,
    pub is_primary: bool,
    pub physical_x: i32,
    pub physical_y: i32,
    pub physical_width: u32,
    pub physical_height: u32,
    pub scale_factor: f64,
    pub logical_width: f64,
    pub logical_height: f64,
}

/// Capabilities exposed by `afterglow-platform-win` at the current port stage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformCapabilities {
    pub os: String,
    pub display_enumeration: bool,
    pub overlay_window_styles: bool,
    pub gsmtc_monitoring: bool,
    pub wasapi_capture: bool,
    pub credential_manager: bool,
    pub keep_awake: bool,
    pub toast_notifications: bool,
    pub system_tray: bool,
}

pub fn platform_capabilities() -> PlatformCapabilities {
    PlatformCapabilities {
        os: format!("windows-{}", std::env::consts::ARCH),
        display_enumeration: true,
        overlay_window_styles: true,
        gsmtc_monitoring: true,
        wasapi_capture: true,
        credential_manager: true,
        keep_awake: true,
        toast_notifications: false,
        system_tray: true,
    }
}

/// Returns the per-user Windows application data directory for Afterglow
/// (`%LOCALAPPDATA%\Afterglow`, falling back to `%APPDATA%\Afterglow` or cwd).
pub fn app_data_dir() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local).join("Afterglow");
    }
    if let Some(roaming) = std::env::var_os("APPDATA") {
        return PathBuf::from(roaming).join("Afterglow");
    }
    PathBuf::from(".").join(".afterglow-data")
}

/// Returns the persisted settings file path (`settings.json`).
pub fn settings_file_path() -> PathBuf {
    app_data_dir().join("settings.json")
}

/// Returns the universal lyrics v3 cache path (`universal_lyrics_cache_v3.json`).
pub fn lyrics_cache_file_path() -> PathBuf {
    app_data_dir().join("universal_lyrics_cache_v3.json")
}

/// Returns the legacy LRCLIB cache migration source path (`lrclib_cache.json`).
pub fn legacy_lrclib_cache_path() -> PathBuf {
    app_data_dir().join("lrclib_cache.json")
}

/// Enumerates active Windows displays using Win32 `EnumDisplayMonitors` + `GetMonitorInfoW`.
#[cfg(target_os = "windows")]
pub fn enumerate_displays() -> Vec<DisplayInfo> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{LPARAM, RECT, TRUE};
    use windows_sys::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
    };

    const MONITORINFOF_PRIMARY: u32 = 1;

    unsafe extern "system" fn callback(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let out = &mut *(data as *mut Vec<DisplayInfo>);
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut info.monitorInfo as *mut _ as *mut _) != 0 {
            let r = info.monitorInfo.rcMonitor;
            let w = (r.right - r.left).max(0) as u32;
            let h = (r.bottom - r.top).max(0) as u32;
            let end = info
                .szDevice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(info.szDevice.len());
            let name = OsString::from_wide(&info.szDevice[..end])
                .to_string_lossy()
                .into_owned();
            let is_primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0;
            let mut dpi_x: u32 = 96;
            let mut dpi_y: u32 = 96;
            let scale_factor = if windows_sys::Win32::UI::HiDpi::GetDpiForMonitor(
                hmon,
                windows_sys::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI,
                &mut dpi_x,
                &mut dpi_y,
            ) == 0
                && dpi_x > 0
            {
                (dpi_x as f64) / 96.0
            } else {
                1.0
            };
            out.push(DisplayInfo {
                id: name.clone(),
                name,
                is_primary,
                physical_x: r.left,
                physical_y: r.top,
                physical_width: w,
                physical_height: h,
                scale_factor,
                logical_width: (w as f64) / scale_factor,
                logical_height: (h as f64) / scale_factor,
            });
        }
        TRUE
    }

    let mut displays = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(callback),
            &mut displays as *mut Vec<DisplayInfo> as LPARAM,
        );
    }
    displays
}

#[cfg(not(target_os = "windows"))]
pub fn enumerate_displays() -> Vec<DisplayInfo> {
    Vec::new()
}

/// Applies borderless click-through overlay extended styles on a native Win32 HWND,
/// explicitly clearing `WS_EX_APPWINDOW` so the overlay never appears in Alt+Tab.
#[cfg(target_os = "windows")]
pub fn apply_overlay_ex_styles(hwnd_raw: isize, click_through: bool, always_on_top: bool) -> u32 {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, HWND_NOTOPMOST,
        HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_APPWINDOW,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    };

    let hwnd = hwnd_raw as HWND;
    if hwnd.is_null() {
        return 0;
    }

    unsafe {
        let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        ex |= (WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) as isize;
        ex &= !(WS_EX_APPWINDOW as isize);
        if click_through {
            ex |= WS_EX_TRANSPARENT as isize;
        } else {
            ex &= !(WS_EX_TRANSPARENT as isize);
        }
        if always_on_top {
            ex |= WS_EX_TOPMOST as isize;
        } else {
            ex &= !(WS_EX_TOPMOST as isize);
        }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
        SetWindowPos(
            hwnd,
            if always_on_top {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            },
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32
    }
}

/// Show a prepared click-through overlay without requesting foreground activation.
/// Tauri's ordinary show can activate a just-created WebView2 window.
#[cfg(target_os = "windows")]
pub fn show_overlay_noactivate(hwnd_raw: isize) -> bool {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
        SWP_SHOWWINDOW,
    };
    let hwnd = hwnd_raw as HWND;
    if hwnd.is_null() {
        return false;
    }
    unsafe {
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE
                | SWP_NOMOVE
                | SWP_NOSIZE
                | SWP_NOZORDER
                | SWP_NOOWNERZORDER
                | SWP_SHOWWINDOW,
        ) != 0
    }
}

/// Reads the current Win32 `GWL_EXSTYLE` bitmask of a window handle.
#[cfg(target_os = "windows")]
pub fn read_window_ex_style(hwnd_raw: isize) -> u32 {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, GWL_EXSTYLE};
    let hwnd = hwnd_raw as HWND;
    if hwnd.is_null() {
        return 0;
    }
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 }
}

/// Returns the current Win32 foreground window handle (0 if none).
#[cfg(target_os = "windows")]
pub fn foreground_window_hwnd() -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    unsafe { GetForegroundWindow() as isize }
}

#[cfg(not(target_os = "windows"))]
pub fn foreground_window_hwnd() -> isize {
    0
}

/// Returns the HWND under the given physical screen coordinate via Win32 `WindowFromPoint`.
/// Click-through windows (`WS_EX_TRANSPARENT`) are skipped by Windows hit-testing.
#[cfg(target_os = "windows")]
pub fn window_at_point(x: i32, y: i32) -> isize {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::WindowFromPoint;
    unsafe { WindowFromPoint(POINT { x, y }) as isize }
}

#[cfg(not(target_os = "windows"))]
pub fn window_at_point(_x: i32, _y: i32) -> isize {
    0
}

/// Return the top-level window receiving hit-testing at a screen position.
/// Comparing only the child HWND can miss a WebView2 child of an overlay.
#[cfg(target_os = "windows")]
pub fn root_window_at_point(x: i32, y: i32) -> isize {
    root_window_hwnd(window_at_point(x, y))
}

/// Resolve a captured child HWND to its top-level owner.
#[cfg(target_os = "windows")]
pub fn root_window_hwnd(hwnd_raw: isize) -> isize {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, GA_ROOT};
    let hwnd = hwnd_raw as HWND;
    if hwnd.is_null() {
        return 0;
    }
    unsafe { GetAncestor(hwnd, GA_ROOT) as isize }
}

#[cfg(not(target_os = "windows"))]
pub fn root_window_hwnd(_hwnd_raw: isize) -> isize {
    0
}

#[cfg(not(target_os = "windows"))]
pub fn root_window_at_point(_x: i32, _y: i32) -> isize {
    0
}

/// Query the window's GUI thread for a mouse capture (without changing global input).
#[cfg(target_os = "windows")]
pub fn mouse_capture_for_window(hwnd_raw: isize) -> Option<isize> {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetGUIThreadInfo, GetWindowThreadProcessId, GUITHREADINFO,
    };
    let hwnd = hwnd_raw as HWND;
    if hwnd.is_null() {
        return None;
    }
    unsafe {
        let thread = GetWindowThreadProcessId(hwnd, std::ptr::null_mut());
        if thread == 0 {
            return None;
        }
        let mut info: GUITHREADINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        if GetGUIThreadInfo(thread, &mut info) == 0 {
            None
        } else {
            Some(info.hwndCapture as isize)
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn mouse_capture_for_window(_hwnd_raw: isize) -> Option<isize> {
    None
}

/// Returns the effective DPI for a Win32 window handle (defaults to 96).
#[cfg(target_os = "windows")]
pub fn window_dpi(hwnd_raw: isize) -> u32 {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    let hwnd = hwnd_raw as HWND;
    if hwnd.is_null() {
        return 96;
    }
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 {
        96
    } else {
        dpi
    }
}

#[cfg(not(target_os = "windows"))]
pub fn window_dpi(_hwnd_raw: isize) -> u32 {
    96
}

/// Checks whether a window handle is currently visible (`IsWindowVisible`).
#[cfg(target_os = "windows")]
pub fn is_window_visible(hwnd_raw: isize) -> bool {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;
    let hwnd = hwnd_raw as HWND;
    if hwnd.is_null() {
        return false;
    }
    unsafe { IsWindowVisible(hwnd) != 0 }
}

#[cfg(not(target_os = "windows"))]
pub fn is_window_visible(_hwnd_raw: isize) -> bool {
    false
}

/// Atomically writes UTF-8 text to a file via sibling temporary file + rename.
pub fn write_file_atomic(path: &std::path::Path, content: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("data.json");
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));
    std::fs::write(&tmp_path, content.as_bytes())?;
    std::fs::rename(&tmp_path, path)
}
