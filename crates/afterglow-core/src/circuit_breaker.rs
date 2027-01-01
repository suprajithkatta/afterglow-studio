use std::collections::HashMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::cache::now_apple_secs;

pub const COOLDOWN_THRESHOLD: u32 = 3;
pub const COOLDOWN_DURATION_SECS: f64 = 45.0;

/// Mirrors Swift `ProviderHealthSnapshot` in `LyricsManager.swift`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderHealthSnapshot {
    #[serde(rename = "providerID")]
    pub provider_id: String,
    pub display_name: String,
    pub available: bool,
    pub consecutive_failures: u32,
    pub total_requests: u64,
    pub total_failures: u64,
    pub average_latency_ms: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cooling_down_until: Option<f64>,
}

impl ProviderHealthSnapshot {
    pub fn is_cooling_down(&self, now_secs: f64) -> bool {
        self.cooling_down_until
            .is_some_and(|until| until > now_secs)
    }
}

#[derive(Debug, Clone)]
struct ProviderStats {
    display_name: String,
    consecutive_failures: u32,
    total_requests: u64,
    total_failures: u64,
    total_latency_ms: f64,
    cooling_down_until: Option<f64>,
}

/// Thread-safe equivalent of Swift `actor ProviderHealthTracker` (circuit breaker).
///
/// Matches Swift's exact state transitions:
/// - Opens (`cooling_down_until = now + 45s`) after 3 consecutive transient failures.
/// - Non-transient failures increment `total_requests` & latency only (do not open breaker).
/// - When cooldown expires (`until <= now`), `should_skip` clears cooldown & resets
///   `consecutive_failures = 0` (Swift resets directly to closed; no separate half-open enum).
/// - Any success clears cooldown and resets `consecutive_failures = 0`.
pub struct ProviderHealthTracker {
    stats: Mutex<HashMap<String, ProviderStats>>,
}

impl Default for ProviderHealthTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl ProviderHealthTracker {
    pub fn new() -> Self {
        Self {
            stats: Mutex::new(HashMap::new()),
        }
    }

    pub fn should_skip(&self, provider_id: &str) -> bool {
        self.should_skip_at(provider_id, now_apple_secs())
    }

    pub fn should_skip_at(&self, provider_id: &str, now_secs: f64) -> bool {
        let mut guard = self.stats.lock().unwrap_or_else(|e| e.into_inner());
        let Some(entry) = guard.get_mut(provider_id) else {
            return false;
        };
        let Some(until) = entry.cooling_down_until else {
            return false;
        };
        if until <= now_secs {
            entry.cooling_down_until = None;
            entry.consecutive_failures = 0;
            return false;
        }
        true
    }

    pub fn record_success(&self, provider_id: &str, display_name: &str, latency_ms: f64) {
        let mut guard = self.stats.lock().unwrap_or_else(|e| e.into_inner());
        let entry = guard
            .entry(provider_id.to_string())
            .or_insert_with(|| ProviderStats {
                display_name: display_name.to_string(),
                consecutive_failures: 0,
                total_requests: 0,
                total_failures: 0,
                total_latency_ms: 0.0,
                cooling_down_until: None,
            });
        entry.display_name = display_name.to_string();
        entry.total_requests += 1;
        entry.consecutive_failures = 0;
        entry.cooling_down_until = None;
        entry.total_latency_ms += latency_ms;
    }

    pub fn record_failure(
        &self,
        provider_id: &str,
        display_name: &str,
        latency_ms: f64,
        is_transient: bool,
    ) {
        self.record_failure_at(
            provider_id,
            display_name,
            latency_ms,
            is_transient,
            now_apple_secs(),
        );
    }

    pub fn record_failure_at(
        &self,
        provider_id: &str,
        display_name: &str,
        latency_ms: f64,
        is_transient: bool,
        now_secs: f64,
    ) {
        let mut guard = self.stats.lock().unwrap_or_else(|e| e.into_inner());
        let entry = guard
            .entry(provider_id.to_string())
            .or_insert_with(|| ProviderStats {
                display_name: display_name.to_string(),
                consecutive_failures: 0,
                total_requests: 0,
                total_failures: 0,
                total_latency_ms: 0.0,
                cooling_down_until: None,
            });
        entry.display_name = display_name.to_string();
        entry.total_requests += 1;
        entry.total_latency_ms += latency_ms;
        if is_transient {
            entry.total_failures += 1;
            entry.consecutive_failures += 1;
            if entry.consecutive_failures >= COOLDOWN_THRESHOLD {
                entry.cooling_down_until = Some(now_secs + COOLDOWN_DURATION_SECS);
            }
        }
    }

    pub fn snapshot(&self, providers: &[(&str, &str, bool)]) -> Vec<ProviderHealthSnapshot> {
        self.snapshot_at(providers, now_apple_secs())
    }

    pub fn snapshot_at(
        &self,
        providers: &[(&str, &str, bool)],
        now_secs: f64,
    ) -> Vec<ProviderHealthSnapshot> {
        let guard = self.stats.lock().unwrap_or_else(|e| e.into_inner());
        providers
            .iter()
            .map(|(id, name, enabled)| {
                let s = guard.get(*id);
                let total_requests = s.map_or(0, |st| st.total_requests);
                let avg = if total_requests > 0 {
                    s.map_or(0.0, |st| st.total_latency_ms) / total_requests as f64
                } else {
                    0.0
                };
                let cooling_until = s.and_then(|st| st.cooling_down_until);
                let cooling_active = cooling_until.is_some_and(|u| u > now_secs);
                ProviderHealthSnapshot {
                    provider_id: (*id).to_string(),
                    display_name: (*name).to_string(),
                    available: *enabled && !cooling_active,
                    consecutive_failures: s.map_or(0, |st| st.consecutive_failures),
                    total_requests,
                    total_failures: s.map_or(0, |st| st.total_failures),
                    average_latency_ms: avg,
                    cooling_down_until: cooling_until,
                }
            })
            .collect()
    }

    pub fn reset(&self) {
        let mut guard = self.stats.lock().unwrap_or_else(|e| e.into_inner());
        guard.clear();
    }
}
