//! Display keep-awake helper mirroring macOS `ProcessInfo.beginActivity([.idleDisplaySleepDisabled])`.

/// Enables or disables preventing Windows display/system idle sleep.
/// Returns `true` if `SetThreadExecutionState` succeeded.
#[cfg(target_os = "windows")]
pub fn set_keep_display_awake(enabled: bool) -> bool {
    use windows_sys::Win32::System::Power::{
        SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
    };

    let flags = if enabled {
        ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    unsafe { SetThreadExecutionState(flags) != 0 }
}

#[cfg(not(target_os = "windows"))]
pub fn set_keep_display_awake(_enabled: bool) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "windows")]
    #[test]
    fn keep_awake_toggles_cleanly() {
        assert!(set_keep_display_awake(true));
        assert!(set_keep_display_awake(false));
    }
}
