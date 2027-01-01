/// Minimum change between consecutive reported positions to consider a report "fresh"
/// for slewing (matches Swift `PlaybackClock.sync` `abs(reported - lastReportedPosition) > 0.005`).
pub const FRESH_REPORT_THRESHOLD_SECS: f64 = 0.005;

/// Drift threshold above which playback position hard-snaps immediately
/// (matches Swift `abs(drift) > 0.75`).
pub const HARD_SNAP_DRIFT_SECS: f64 = 0.75;

/// Drift threshold above which a fresh playing report smoothly slews the clock
/// (matches Swift `fresh && abs(drift) > 0.12`).
pub const SLEW_DRIFT_THRESHOLD_SECS: f64 = 0.12;

/// Fraction of drift applied per slew step (matches Swift `predicted + drift * 0.45`).
pub const SLEW_FACTOR: f64 = 0.45;

/// Deterministic monotonic playback clock mirroring Swift `struct PlaybackClock`
/// (`Sources/Afterglow/PlayerMonitor.swift:67-138`).
///
/// Always advances at real-time (`1.0x`) monotonic uptime while playing; variable playback
/// rates and internal polling timers are not supported in the original Swift implementation.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaybackClock {
    anchor_position: f64,
    anchor_uptime: f64,
    is_playing: bool,
    duration: f64,
    last_reported_position: f64,
    active_identity: Option<String>,
}

impl Default for PlaybackClock {
    fn default() -> Self {
        Self::new()
    }
}

impl PlaybackClock {
    pub fn new() -> Self {
        Self::new_at(0.0)
    }

    /// Creates an idle clock anchored at the supplied monotonic uptime (seconds).
    pub fn new_at(uptime: f64) -> Self {
        Self {
            anchor_position: 0.0,
            anchor_uptime: uptime,
            is_playing: false,
            duration: 0.0,
            last_reported_position: -1.0,
            active_identity: None,
        }
    }

    pub fn anchor_position(&self) -> f64 {
        self.anchor_position
    }

    pub fn anchor_uptime(&self) -> f64 {
        self.anchor_uptime
    }

    pub fn is_playing(&self) -> bool {
        self.is_playing
    }

    pub fn duration(&self) -> f64 {
        self.duration
    }

    pub fn last_reported_position(&self) -> f64 {
        self.last_reported_position
    }

    pub fn active_identity(&self) -> Option<&str> {
        self.active_identity.as_deref()
    }

    /// Mirrors Swift `PlaybackClock.reset(identity:position:duration:isPlaying:uptime:)`.
    pub fn reset(
        &mut self,
        identity: Option<String>,
        position: f64,
        duration: f64,
        is_playing: bool,
        uptime: f64,
    ) {
        self.active_identity = identity;
        let capped = if duration > 0.0 {
            duration.min(position)
        } else {
            position
        };
        self.anchor_position = capped.max(0.0);
        self.anchor_uptime = uptime;
        self.duration = duration.max(0.0);
        self.is_playing = is_playing;
        self.last_reported_position = position;
    }

    /// Mirrors Swift `PlaybackClock.sync(reported:duration:isPlaying:uptime:identity:)`.
    pub fn sync(
        &mut self,
        reported: f64,
        duration: f64,
        is_playing: bool,
        uptime: f64,
        identity: &str,
    ) {
        let clamped_duration = duration.max(0.0);
        if self.active_identity.as_deref() != Some(identity) {
            self.reset(
                Some(identity.to_string()),
                reported,
                clamped_duration,
                is_playing,
                uptime,
            );
            return;
        }
        self.duration = clamped_duration;
        if self.is_playing != is_playing {
            self.anchor_position = self.clamp(reported);
            self.anchor_uptime = uptime;
            self.is_playing = is_playing;
            self.last_reported_position = reported;
            return;
        }
        let predicted = self.position(uptime, 0.0, 0.0);
        let drift = reported - predicted;
        let fresh = (reported - self.last_reported_position).abs() > FRESH_REPORT_THRESHOLD_SECS;
        self.last_reported_position = reported;

        if !is_playing || drift.abs() > HARD_SNAP_DRIFT_SECS {
            self.anchor_position = self.clamp(reported);
            self.anchor_uptime = uptime;
        } else if fresh && drift.abs() > SLEW_DRIFT_THRESHOLD_SECS {
            let slewed = predicted + drift * SLEW_FACTOR;
            self.anchor_position = self.clamp(slewed);
            self.anchor_uptime = uptime;
        }
    }

    /// Mirrors Swift `PlaybackClock.handleSeek(to:uptime:)`.
    pub fn handle_seek(&mut self, position: f64, uptime: f64) {
        self.anchor_position = self.clamp(position);
        self.anchor_uptime = uptime;
        self.last_reported_position = self.anchor_position;
    }

    /// Mirrors Swift `PlaybackClock.handleSystemWake(uptime:)`.
    pub fn handle_system_wake(&mut self, uptime: f64) {
        if self.is_playing {
            self.anchor_position = self.position(uptime, 0.0, 0.0);
        }
        self.anchor_uptime = uptime;
    }

    /// Mirrors Swift `PlaybackClock.position(at:offset:outputLatency:)`.
    pub fn position(&self, uptime: f64, offset: f64, output_latency: f64) -> f64 {
        let elapsed = if self.is_playing {
            (uptime - self.anchor_uptime).max(0.0)
        } else {
            0.0
        };
        self.clamp(self.anchor_position + elapsed + offset - output_latency)
    }

    fn clamp(&self, value: f64) -> f64 {
        let floored = value.max(0.0);
        if self.duration > 0.0 {
            floored.min(self.duration)
        } else {
            floored
        }
    }
}
