use std::sync::{Arc, Mutex};
use std::thread;

use afterglow_core::playback_clock::{
    PlaybackClock, FRESH_REPORT_THRESHOLD_SECS, HARD_SNAP_DRIFT_SECS, SLEW_DRIFT_THRESHOLD_SECS,
    SLEW_FACTOR,
};

fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn playback_clock_initial_state_and_constants_match_swift() {
    assert_eq!(FRESH_REPORT_THRESHOLD_SECS, 0.005);
    assert_eq!(HARD_SNAP_DRIFT_SECS, 0.75);
    assert_eq!(SLEW_DRIFT_THRESHOLD_SECS, 0.12);
    assert_eq!(SLEW_FACTOR, 0.45);

    let clock = PlaybackClock::new_at(42.0);
    assert_eq!(clock.anchor_position(), 0.0);
    assert_eq!(clock.anchor_uptime(), 42.0);
    assert!(!clock.is_playing());
    assert_eq!(clock.duration(), 0.0);
    assert_eq!(clock.last_reported_position(), -1.0);
    assert!(clock.active_identity().is_none());
    assert_eq!(clock.position(50.0, 0.0, 0.0), 0.0);
}

#[test]
fn playback_clock_matches_swift_testmain_reference_scenario() {
    // Direct port of Tests/TestMain.swift:233-250
    let mut clock = PlaybackClock::new();
    clock.reset(Some("a|b".into()), 10.0, 200.0, true, 100.0);
    assert!(approx(clock.position(102.0, 0.0, 0.0), 12.0));

    // Drift +0.30 (> 0.12, fresh) slews to 12.0 + 0.30 * 0.45 = 12.135
    clock.sync(12.30, 200.0, true, 102.0, "a|b");
    let slewed = clock.position(102.0, 0.0, 0.0);
    assert!(slewed > 12.0 && slewed < 12.30);
    assert!(approx(slewed, 12.135));

    // Large jump (> 0.75) hard-snaps immediately
    clock.sync(45.0, 200.0, true, 103.0, "a|b");
    assert!(approx(clock.position(103.0, 0.0, 0.0), 45.0));

    // Pause freezes position
    clock.sync(45.0, 200.0, false, 104.0, "a|b");
    assert!(approx(clock.position(120.0, 0.0, 0.0), 45.0));

    // Seek forward and output latency subtraction
    clock.handle_seek(80.0, 120.0);
    assert!(approx(clock.position(120.0, 0.0, 0.0), 80.0));
    assert!(approx(clock.position(120.0, 0.0, 0.2), 79.8));

    // Resume + system wake preserves elapsed playing time
    clock.sync(80.0, 200.0, true, 120.0, "a|b");
    clock.handle_system_wake(130.0);
    assert!(approx(clock.position(130.0, 0.0, 0.0), 90.0));
}

#[test]
fn playback_clock_drift_freshness_and_exact_boundaries() {
    let mut clock = PlaybackClock::new();
    clock.reset(Some("t1".into()), 10.0, 120.0, true, 100.0);

    // Exactly at slew threshold (0.12): strict `>`, so MUST NOT slew
    clock.sync(10.12, 120.0, true, 100.0, "t1");
    assert!(approx(clock.anchor_position(), 10.0));

    // Stale repeated report (|reported - last| == 0.005) with drift 0.30 MUST NOT slew
    clock.reset(Some("t1".into()), 10.0, 120.0, true, 100.0);
    clock.sync(10.30, 120.0, true, 100.30, "t1"); // drift 0.0, sets last = 10.30
    clock.sync(10.305, 120.0, true, 100.0, "t1"); // fresh == false (0.005 is not > 0.005)
    assert!(approx(clock.anchor_position(), 10.0));

    // Fresh report with drift 0.30 (> 0.12, <= 0.75) slews by 0.45 * drift
    clock.reset(Some("t1".into()), 10.0, 120.0, true, 100.0);
    clock.sync(10.30, 120.0, true, 100.0, "t1");
    assert!(approx(clock.anchor_position(), 10.135));
    assert!(approx(clock.anchor_uptime(), 100.0));

    // Negative drift -0.30 slews backward by 0.45 * -0.30 = -0.135
    clock.reset(Some("t1".into()), 10.0, 120.0, true, 100.0);
    clock.sync(9.70, 120.0, true, 100.0, "t1");
    assert!(approx(clock.anchor_position(), 9.865));

    // Exactly at hard-snap threshold (0.75): strict `>`, so slews (does NOT hard-snap)
    clock.reset(Some("t1".into()), 10.0, 120.0, true, 100.0);
    clock.sync(10.75, 120.0, true, 100.0, "t1");
    assert!(approx(clock.anchor_position(), 10.0 + 0.75 * 0.45));

    // Just above hard-snap threshold (0.751): hard-snaps to exact reported position
    clock.reset(Some("t1".into()), 10.0, 120.0, true, 100.0);
    clock.sync(10.751, 120.0, true, 100.0, "t1");
    assert!(approx(clock.anchor_position(), 10.751));

    // Negative hard-snap (< -0.75) snaps backward immediately
    clock.sync(2.0, 120.0, true, 101.0, "t1");
    assert!(approx(clock.anchor_position(), 2.0));
}

#[test]
fn playback_clock_handles_pause_resume_seek_identity_reset_and_offsets() {
    let mut clock = PlaybackClock::new();
    clock.reset(Some("track|1".into()), 0.0, 100.0, true, 10.0);

    // Repeated pause/resume transitions
    clock.sync(20.0, 100.0, false, 30.0, "track|1");
    assert!(!clock.is_playing());
    assert!(approx(clock.position(50.0, 0.0, 0.0), 20.0));
    // While paused, syncing a new position updates anchor immediately
    clock.sync(25.0, 100.0, false, 55.0, "track|1");
    assert!(approx(clock.position(80.0, 0.0, 0.0), 25.0));
    // System wake while paused updates anchorUptime without advancing position
    clock.handle_system_wake(90.0);
    assert!(approx(clock.anchor_position(), 25.0));
    assert!(approx(clock.anchor_uptime(), 90.0));

    // Resume
    clock.sync(25.0, 100.0, true, 90.0, "track|1");
    assert!(clock.is_playing());
    assert!(approx(clock.position(95.0, 0.0, 0.0), 30.0));

    // Seek forward and backward (clamped to [0, duration])
    clock.handle_seek(95.0, 95.0);
    assert!(approx(clock.position(95.0, 0.0, 0.0), 95.0));
    assert!(approx(clock.last_reported_position(), 95.0));
    clock.handle_seek(150.0, 96.0);
    assert!(approx(clock.anchor_position(), 100.0));
    assert!(approx(clock.last_reported_position(), 100.0));
    clock.handle_seek(-10.0, 97.0);
    assert!(approx(clock.anchor_position(), 0.0));
    assert!(approx(clock.last_reported_position(), 0.0));

    // Per-track offset and Bluetooth output latency combined + clamped
    clock.handle_seek(1.0, 100.0);
    assert!(approx(clock.position(100.0, 0.5, 0.2), 1.3));
    assert!(approx(clock.position(100.0, -5.0, 0.2), 0.0));
    assert!(approx(clock.position(100.0, 200.0, 0.0), 100.0));

    // Track identity change forces full reset
    clock.sync(5.0, 250.0, true, 120.0, "track|2");
    assert_eq!(clock.active_identity(), Some("track|2"));
    assert!(approx(clock.duration(), 250.0));
    assert!(approx(clock.position(125.0, 0.0, 0.0), 10.0));

    // Reset with nil identity (no active track)
    clock.reset(None, 0.0, 0.0, false, 130.0);
    assert!(clock.active_identity().is_none());
    assert!(!clock.is_playing());
}

#[test]
fn playback_clock_handles_extremes_backwards_uptime_and_concurrency() {
    // Unknown duration (0.0 or negative) does not upper-clamp position
    let mut clock = PlaybackClock::new();
    clock.reset(Some("open".into()), 50.0, -10.0, true, 10.0);
    assert_eq!(clock.duration(), 0.0);
    assert!(approx(clock.position(1010.0, 0.0, 0.0), 1050.0));

    // Backward monotonic uptime delta is floored at 0 (never rewinds)
    assert!(approx(clock.position(5.0, 0.0, 0.0), 50.0));

    // NaN / extreme values stay finite and non-negative
    clock.reset(Some("nan".into()), -5.0, 100.0, true, 10.0);
    assert_eq!(clock.anchor_position(), 0.0);
    assert_eq!(clock.last_reported_position(), -5.0); // raw unclamped, matching Swift
    assert!(clock.position(f64::NAN, 0.0, 0.0).is_finite());
    assert_eq!(clock.position(f64::INFINITY, 0.0, 0.0), 100.0);
    assert_eq!(clock.position(f64::NEG_INFINITY, 0.0, 0.0), 0.0);

    // Concurrent access via Arc<Mutex<PlaybackClock>> verifies Send + Sync safety
    let shared = Arc::new(Mutex::new(PlaybackClock::new()));
    shared
        .lock()
        .unwrap()
        .reset(Some("conc".into()), 0.0, 1000.0, true, 0.0);
    let mut handles = Vec::new();
    for t in 0..4 {
        let c = Arc::clone(&shared);
        handles.push(thread::spawn(move || {
            for i in 0..50 {
                let mut g = c.lock().unwrap();
                let u = (t * 50 + i) as f64 * 0.1;
                g.sync(u, 1000.0, true, u, "conc");
                let pos = g.position(u, 0.0, 0.0);
                assert!(pos >= 0.0 && pos <= 1000.0);
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
}
