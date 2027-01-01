// Hosted CI-only regression. Ordinary --input-verify never synthesizes input.
use crate::FullscreenQaTrace;

pub(super) fn enabled() -> bool {
    cfg!(target_os = "windows")
        && std::env::var("AFTERGLOW_HOSTED_POINTER_QA").as_deref() == Ok("1")
        && std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true")
        && std::env::var("CI").as_deref() == Ok("true")
        && std::env::var("RUNNER_OS").as_deref() == Ok("Windows")
}

#[cfg(target_os = "windows")]
pub(super) fn verify_floating_drag(
    trace: &FullscreenQaTrace,
    window: &tauri::WebviewWindow,
) -> Result<serde_json::Value, String> {
    use afterglow_platform_win::{mouse_capture_for_window, root_window_at_point};
    use std::{
        ffi::c_void,
        thread,
        time::{Duration, Instant},
    };

    if !enabled() || window.label() != crate::windows::FLOATING_LABEL {
        return Err(
            "Physical drag is permitted only on hosted CI's exact floating QA window".into(),
        );
    }

    // Keep the QA input ABI local, avoiding a new desktop crate dependency.
    // INPUT's largest native union member is MOUSEINPUT.
    #[repr(C)]
    #[derive(Clone, Copy, PartialEq)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    struct MouseInput {
        dx: i32,
        dy: i32,
        mouse_data: u32,
        flags: u32,
        time: u32,
        extra_info: usize,
    }
    #[repr(C)]
    struct Input {
        kind: u32,
        mouse: MouseInput,
    }
    type Hwnd = *mut c_void;
    const LEFT_DOWN: u32 = 0x0002;
    const LEFT_UP: u32 = 0x0004;
    const VK_LBUTTON: i32 = 0x01;
    #[link(name = "user32")]
    extern "system" {
        fn GetCursorPos(point: *mut Point) -> i32;
        fn SetCursorPos(x: i32, y: i32) -> i32;
        fn ClientToScreen(hwnd: Hwnd, point: *mut Point) -> i32;
        fn GetWindowRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
        fn GetWindowThreadProcessId(hwnd: Hwnd, process: *mut u32) -> u32;
        fn GetAsyncKeyState(key: i32) -> i16;
        fn SendInput(count: u32, inputs: *const Input, size: i32) -> u32;
    }
    fn cursor() -> Option<Point> {
        let mut point = Point { x: 0, y: 0 };
        (unsafe { GetCursorPos(&mut point) } != 0).then_some(point)
    }
    fn rect(hwnd: Hwnd) -> Option<Rect> {
        let mut r = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        (unsafe { GetWindowRect(hwnd, &mut r) } != 0).then_some(r)
    }
    fn button(flags: u32) -> bool {
        let input = Input {
            kind: 0,
            mouse: MouseInput {
                dx: 0,
                dy: 0,
                mouse_data: 0,
                flags,
                time: 0,
                extra_info: 0,
            },
        };
        unsafe { SendInput(1, &input, std::mem::size_of::<Input>() as i32) == 1 }
    }
    fn held() -> bool {
        unsafe { GetAsyncKeyState(VK_LBUTTON) < 0 }
    }
    struct PointerGuard {
        saved: Point,
        pressed: bool,
    }
    impl Drop for PointerGuard {
        fn drop(&mut self) {
            // Always release *our* synthetic press before restoring the cursor,
            // including early-return and unwind paths.
            if self.pressed {
                let _ = button(LEFT_UP);
            }
            if !held() {
                unsafe {
                    SetCursorPos(self.saved.x, self.saved.y);
                }
            }
        }
    }

    if std::mem::size_of::<Input>()
        != if cfg!(target_pointer_width = "64") {
            40
        } else {
            28
        }
    {
        return Err("Unexpected Windows INPUT ABI; no pointer input sent".into());
    }
    let hwnd_raw = window.hwnd().map_err(|e| e.to_string())?.0 as isize;
    let hwnd = hwnd_raw as Hwnd;
    let mut owner = 0;
    if hwnd.is_null()
        || unsafe { GetWindowThreadProcessId(hwnd, &mut owner) } == 0
        || owner != std::process::id()
        || held()
        || mouse_capture_for_window(hwnd_raw) != Some(0)
    {
        return Err("Floating QA window unavailable, not owned by this QA process, or pointer already held/captured; no input sent".into());
    }

    // Measure the existing real drag handle, not a guessed screen coordinate.
    // elementFromPoint guarantees the measured center is actually the handle.
    let win = window.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let result = win.eval(
            r#"(() => {
            const handle = document.querySelector('.floating-drag-handle[data-tauri-drag-region]');
            if (!handle) return;
            const r = handle.getBoundingClientRect();
            const x = r.left + r.width/2, y = r.top + r.height/2;
            const hit = document.elementFromPoint(x,y);
            if (hit !== handle || !r.width || !r.height) return;
            window.__TAURI_INTERNALS__.invoke('fullscreen_qa_trace', {
              stage:'physical-drag-target',details:{x,y,dpr:window.devicePixelRatio}
            }).catch(()=>{});
        })()"#,
        );
        let _ = tx.send(result.is_ok());
    });
    let _ = rx.recv_timeout(Duration::from_secs(3));
    let deadline = Instant::now() + Duration::from_secs(5);
    let point = loop {
        if let Some(e) = trace.snapshot().into_iter().find(|e| {
            e["source"] == crate::windows::FLOATING_LABEL && e["stage"] == "physical-drag-target"
        }) {
            break e["details"].clone();
        }
        if Instant::now() >= deadline {
            return Err("Real floating drag handle was not hit-testable; no input sent".into());
        }
        thread::sleep(Duration::from_millis(50));
    };
    let (x, y, dpr) = (
        point["x"].as_f64().ok_or("Missing handle x")?,
        point["y"].as_f64().ok_or("Missing handle y")?,
        point["dpr"].as_f64().ok_or("Missing handle DPI")?,
    );
    if !(0.5..=4.0).contains(&dpr) || !(0.0..=2000.0).contains(&x) || !(0.0..=1000.0).contains(&y) {
        return Err("Invalid real drag handle geometry; no input sent".into());
    }
    let mut target = Point {
        x: (x * dpr).round() as i32,
        y: (y * dpr).round() as i32,
    };
    if unsafe { ClientToScreen(hwnd, &mut target) } == 0
        || root_window_at_point(target.x, target.y) != hwnd_raw
    {
        return Err(
            "Floating drag handle is not beneath the exact owned window root; no input sent".into(),
        );
    }
    let before = rect(hwnd).ok_or("Could not measure floating window before pointer test")?;
    let saved = cursor().ok_or("Could not read cursor before pointer test")?;
    let mut guard = PointerGuard {
        saved,
        pressed: false,
    };

    if unsafe { SetCursorPos(target.x, target.y) } == 0 {
        return Err("Could not position pointer inside QA floating window".into());
    }
    thread::sleep(Duration::from_millis(100));
    // Immediately re-check actual cursor/root before the only DOWN event.
    if cursor() != Some(target)
        || root_window_at_point(target.x, target.y) != hwnd_raw
        || mouse_capture_for_window(hwnd_raw) != Some(0)
        || held()
    {
        return Err("Pointer or ownership changed before mouse-down; no input sent".into());
    }
    if !button(LEFT_DOWN) {
        return Err("Hosted mouse-down injection failed".into());
    }
    guard.pressed = true;
    thread::sleep(Duration::from_millis(150));

    // Both current and destination root must remain this specific owned floating
    // window. No other app is ever a target of pointer movement or mouse-down.
    for step in 1..=4 {
        let next = Point {
            x: target.x + step * 8,
            y: target.y,
        };
        let current = cursor().ok_or("Cannot verify pointer during drag")?;
        if root_window_at_point(current.x, current.y) != hwnd_raw
            || root_window_at_point(next.x, next.y) != hwnd_raw
            || unsafe { SetCursorPos(next.x, next.y) } == 0
        {
            return Err("Floating window no longer owns drag path; released pointer".into());
        }
        thread::sleep(Duration::from_millis(80));
    }
    // Release even on errors (PointerGuard) and explicitly confirm capture gone.
    if !button(LEFT_UP) {
        return Err("Mouse-up injection failed (release retried by guard)".into());
    }
    guard.pressed = false;

    let until = Instant::now() + Duration::from_secs(3);
    loop {
        if !held() && mouse_capture_for_window(hwnd_raw) == Some(0) {
            break;
        }
        if Instant::now() >= until {
            return Err("Mouse button/capture remained held after actual drag release".into());
        }
        thread::sleep(Duration::from_millis(50));
    }
    let after = rect(hwnd).ok_or("Could not measure floating window after drag")?;
    let delta_x = after.left - before.left;
    let delta_y = after.top - before.top;
    if delta_x.abs().max(delta_y.abs()) < 8 {
        return Err("Mouse capture released, but floating window never actually dragged".into());
    }
    Ok(serde_json::json!({
        "status":"passed", "moved":true, "deltaX":delta_x, "deltaY":delta_y,
        "noMouseCapture":true, "buttonReleased":true
    }))
}

#[cfg(not(target_os = "windows"))]
pub(super) fn verify_floating_drag(
    _trace: &FullscreenQaTrace,
    _window: &tauri::WebviewWindow,
) -> Result<serde_json::Value, String> {
    Err("Physical pointer QA is Windows-hosted only".into())
}
