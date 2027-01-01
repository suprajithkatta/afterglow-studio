use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::Mutex as AsyncMutex;

/// Thread-safe, per-provider isolated equivalent of Swift `actor ProviderRateLimiter`.
/// One provider's wait lock never blocks or throttles unrelated providers.
pub struct ProviderRateLimiter {
    slots: Mutex<HashMap<String, Arc<AsyncMutex<Option<Instant>>>>>,
}

impl Default for ProviderRateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

impl ProviderRateLimiter {
    pub fn new() -> Self {
        Self {
            slots: Mutex::new(HashMap::new()),
        }
    }

    fn slot_for(&self, provider_id: &str) -> Arc<AsyncMutex<Option<Instant>>> {
        let mut guard = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .entry(provider_id.to_string())
            .or_insert_with(|| Arc::new(AsyncMutex::new(None)))
            .clone()
    }

    /// Waits until at least `min_interval` has elapsed since the previous call for `provider_id`.
    /// Matches Swift `ProviderRateLimiter.waitTurn(providerID:minInterval:)`.
    pub async fn wait_turn(&self, provider_id: &str, min_interval: Duration) {
        if min_interval.is_zero() {
            return;
        }
        let slot = self.slot_for(provider_id);
        let mut last = slot.lock().await;
        if let Some(prev) = *last {
            let elapsed = prev.elapsed();
            if elapsed < min_interval {
                let remaining_secs = (min_interval - elapsed).as_secs_f64();
                let wait_ms = ((remaining_secs * 1000.0).ceil() as u64).max(1);
                tokio::time::sleep(Duration::from_millis(wait_ms)).await;
            }
        }
        *last = Some(Instant::now());
    }

    /// Deterministic clock/sleeper variant matching Swift's rounding rule (`ceil(ms).max(1)`).
    pub async fn wait_turn_with<C, S, SFut>(
        &self,
        provider_id: &str,
        min_interval_secs: f64,
        last_secs: &mut HashMap<String, f64>,
        mut now_fn: C,
        mut sleep_fn: S,
    ) where
        C: FnMut() -> f64,
        S: FnMut(Duration) -> SFut,
        SFut: Future<Output = ()>,
    {
        if min_interval_secs <= 0.0 {
            return;
        }
        let now = now_fn();
        if let Some(&prev) = last_secs.get(provider_id) {
            let elapsed = now - prev;
            if elapsed < min_interval_secs {
                let wait_ms = (((min_interval_secs - elapsed) * 1000.0).ceil() as u64).max(1);
                sleep_fn(Duration::from_millis(wait_ms)).await;
            }
        }
        last_secs.insert(provider_id.to_string(), now_fn());
    }
}
