use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Deserialize;
use tokio::sync::watch;

use crate::cache::{now_apple_secs, UniversalLyricsCache};
use crate::http::RetryConfig;
use crate::matcher::normalize_isrc;
use crate::multilingual::{contains_telugu_script, transliterate_telugu_to_latin};
use crate::normalizer;
use crate::rate_limiter::ProviderRateLimiter;

use super::{
    build_url_with_query, is_cancelled, HttpGetTransport, ProviderQueryAttempt, RetrievalTrack,
};

pub const MUSICBRAINZ_PROVIDER_ID: &str = "musicbrainz";
pub const MUSICBRAINZ_DISPLAY_NAME: &str = "MusicBrainz";
pub const MUSICBRAINZ_USER_AGENT: &str =
    "Afterglow/1.0 (https://github.com/afterglow-app; macOS lyrics studio)";
pub const MUSICBRAINZ_MAX_RETRIES: usize = 0;
pub const MUSICBRAINZ_TIMEOUT: Duration = Duration::from_secs(4);
pub const MUSICBRAINZ_RATE_LIMIT: Duration = Duration::from_millis(1050);
pub const MUSICBRAINZ_NEGATIVE_TTL_SECS: f64 = 6.0 * 3600.0;
pub const MUSICBRAINZ_DURATION_TOLERANCE_MS: f64 = 6000.0;

const MUSICBRAINZ_RECORDING_URL: &str = "https://musicbrainz.org/ws/2/recording/";

#[derive(Debug, Deserialize)]
struct MusicBrainzSearchResponse {
    recordings: Vec<MusicBrainzRecording>,
}

#[derive(Debug, Deserialize)]
struct MusicBrainzRecording {
    #[serde(default)]
    isrcs: Option<Vec<String>>,
    #[serde(default)]
    length: Option<f64>,
}

/// Outcome of a MusicBrainz ISRC lookup.
/// Mirrors Swift `(isrc: String?, attempt: ProviderQueryAttempt?)` while explicitly exposing
/// whether a failure was transient (HTTP `503` or network failure) vs. an ordinary miss.
#[derive(Debug, Clone, PartialEq)]
pub struct MusicBrainzResolution {
    pub isrc: Option<String>,
    pub attempt: Option<ProviderQueryAttempt>,
    pub is_transient_error: bool,
}

/// Thread-safe equivalent of Swift `actor MusicBrainzISRCEnricher`
/// (`UniversalLyricsEngine.swift:428-501`).
///
/// Cache ownership:
/// - Positive ISRCs reuse the shared `Arc<UniversalLyricsCache>` (`lookup_isrc` / `store_isrc`).
/// - Negative misses use an enricher-local in-memory map with a 6-hour TTL, matching Swift
///   verbatim without modifying accepted `cache.rs` or `lyrics_cache_v2.json` v3 schema.
///
/// Rate limiting:
/// - Reuses `Arc<ProviderRateLimiter>` under provider ID `"musicbrainz"` (`1.05s` interval),
///   isolated from all other providers.
pub struct MusicBrainzISRCEnricher {
    cache: Arc<UniversalLyricsCache>,
    transport: Arc<dyn HttpGetTransport>,
    rate_limiter: Arc<ProviderRateLimiter>,
    retry_config: RetryConfig,
    negative_cache: Mutex<HashMap<String, f64>>,
}

impl MusicBrainzISRCEnricher {
    pub fn new(
        cache: Arc<UniversalLyricsCache>,
        transport: Arc<dyn HttpGetTransport>,
        rate_limiter: Arc<ProviderRateLimiter>,
    ) -> Self {
        Self {
            cache,
            transport,
            rate_limiter,
            retry_config: RetryConfig {
                max_retries: MUSICBRAINZ_MAX_RETRIES,
                timeout: MUSICBRAINZ_TIMEOUT,
            },
            negative_cache: Mutex::new(HashMap::new()),
        }
    }

    /// Mirrors Swift `MusicBrainzISRCEnricher.resolveISRC(for:)`.
    pub async fn resolve_isrc(
        &self,
        track: &RetrievalTrack,
        cancel: Option<&watch::Receiver<bool>>,
    ) -> Option<String> {
        self.resolve_isrc_with_trace(track, cancel).await.isrc
    }

    /// Mirrors Swift `MusicBrainzISRCEnricher.resolveISRCWithTrace(for:)`.
    pub async fn resolve_isrc_with_trace(
        &self,
        track: &RetrievalTrack,
        cancel: Option<&watch::Receiver<bool>>,
    ) -> MusicBrainzResolution {
        self.resolve_isrc_with_trace_at(track, cancel, now_apple_secs())
            .await
    }

    /// Deterministic clock variant of `resolve_isrc_with_trace` for testing 6-hour negative-cache
    /// expiry boundaries without real sleeps.
    pub async fn resolve_isrc_with_trace_at(
        &self,
        track: &RetrievalTrack,
        cancel: Option<&watch::Receiver<bool>>,
        now_secs: f64,
    ) -> MusicBrainzResolution {
        if let Some(existing) = normalize_isrc(track.isrc.as_deref()) {
            return MusicBrainzResolution {
                isrc: Some(existing),
                attempt: None,
                is_transient_error: false,
            };
        }

        let identity = track.identity();
        if let Some(cached) = self.cache.lookup_isrc(&identity) {
            return MusicBrainzResolution {
                isrc: Some(cached.clone()),
                attempt: Some(ProviderQueryAttempt::new(
                    MUSICBRAINZ_PROVIDER_ID,
                    MUSICBRAINZ_DISPLAY_NAME,
                    "ISRC cache",
                    identity,
                    None,
                    1,
                    Some(cached),
                    None,
                    None,
                    "Cached ISRC",
                    0.0,
                )),
                is_transient_error: false,
            };
        }

        {
            let neg = self
                .negative_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(&missed_at) = neg.get(&identity) {
                if (now_secs - missed_at) < MUSICBRAINZ_NEGATIVE_TTL_SECS {
                    return MusicBrainzResolution {
                        isrc: None,
                        attempt: Some(ProviderQueryAttempt::new(
                            MUSICBRAINZ_PROVIDER_ID,
                            MUSICBRAINZ_DISPLAY_NAME,
                            "ISRC lookup",
                            format!("{} / {}", track.title, track.artist),
                            None,
                            0,
                            None,
                            None,
                            None,
                            "Skipped (recent miss)",
                            0.0,
                        )),
                        is_transient_error: false,
                    };
                }
            }
        }

        if track.title.is_empty() || track.artist.is_empty() {
            return MusicBrainzResolution {
                isrc: None,
                attempt: None,
                is_transient_error: false,
            };
        }

        let base_title = normalizer::strip_subtitle(&track.title);
        let title = if contains_telugu_script(&base_title) {
            transliterate_telugu_to_latin(&base_title)
        } else {
            normalizer::clean_title(&track.title)
        };
        let artist = normalizer::artist_variants(&track.artist)
            .into_iter()
            .find(|v| !v.contains('.'))
            .unwrap_or_else(|| normalizer::primary_artist(&track.artist));

        if is_cancelled(cancel) {
            return MusicBrainzResolution {
                isrc: None,
                attempt: None,
                is_transient_error: false,
            };
        }
        self.rate_limiter
            .wait_turn(MUSICBRAINZ_PROVIDER_ID, MUSICBRAINZ_RATE_LIMIT)
            .await;
        if is_cancelled(cancel) {
            return MusicBrainzResolution {
                isrc: None,
                attempt: None,
                is_transient_error: false,
            };
        }

        let query = format!("recording:\"{title}\" AND artist:\"{artist}\"");
        let url = build_url_with_query(
            MUSICBRAINZ_RECORDING_URL,
            &[
                ("query", &query),
                ("inc", "isrcs"),
                ("fmt", "json"),
                ("limit", "3"),
            ],
        );

        let started = Instant::now();
        let resp = self
            .transport
            .get(&url, MUSICBRAINZ_USER_AGENT, &self.retry_config, cancel)
            .await;
        let latency_ms = started.elapsed().as_secs_f64() * 1000.0;

        // Never poison negative cache or report transient failure on cancellation.
        if is_cancelled(cancel) && resp.status_code.is_none() {
            return MusicBrainzResolution {
                isrc: None,
                attempt: None,
                is_transient_error: false,
            };
        }

        let parsed = if resp.status_code == Some(200) {
            resp.data
                .as_deref()
                .and_then(|bytes| serde_json::from_slice::<MusicBrainzSearchResponse>(bytes).ok())
        } else {
            None
        };

        let Some(payload) = parsed else {
            let is_rate_limited = resp.status_code == Some(503);
            let is_transient = is_rate_limited || resp.failed_network;
            let reason = if is_rate_limited {
                "Rate limited (503)"
            } else if resp.failed_network {
                "Network timeout"
            } else {
                "No ISRC"
            };
            if !is_transient {
                self.record_negative_miss(identity, now_secs);
            }
            return MusicBrainzResolution {
                isrc: None,
                attempt: Some(ProviderQueryAttempt::new(
                    MUSICBRAINZ_PROVIDER_ID,
                    MUSICBRAINZ_DISPLAY_NAME,
                    "ISRC lookup",
                    query,
                    resp.status_code,
                    0,
                    None,
                    None,
                    None,
                    reason,
                    latency_ms,
                )),
                is_transient_error: is_transient,
            };
        };

        let total_recordings = payload.recordings.len();
        let target_ms = (track.duration > 0.0).then_some(track.duration * 1000.0);

        for recording in &payload.recordings {
            let Some(first_isrc) = recording.isrcs.as_deref().and_then(|list| list.first()) else {
                continue;
            };
            if let (Some(target), Some(length_ms)) = (target_ms, recording.length) {
                if (length_ms - target).abs() > MUSICBRAINZ_DURATION_TOLERANCE_MS {
                    continue;
                }
            }
            self.cache.store_isrc(&identity, first_isrc);
            let normalized = normalize_isrc(Some(first_isrc));
            return MusicBrainzResolution {
                isrc: normalized.clone(),
                attempt: Some(ProviderQueryAttempt::new(
                    MUSICBRAINZ_PROVIDER_ID,
                    MUSICBRAINZ_DISPLAY_NAME,
                    "ISRC lookup",
                    query,
                    resp.status_code,
                    total_recordings,
                    normalized,
                    None,
                    None,
                    "Resolved ISRC",
                    latency_ms,
                )),
                is_transient_error: false,
            };
        }

        self.record_negative_miss(identity, now_secs);
        MusicBrainzResolution {
            isrc: None,
            attempt: Some(ProviderQueryAttempt::new(
                MUSICBRAINZ_PROVIDER_ID,
                MUSICBRAINZ_DISPLAY_NAME,
                "ISRC lookup",
                query,
                resp.status_code,
                total_recordings,
                None,
                None,
                None,
                "No matching ISRC",
                latency_ms,
            )),
            is_transient_error: false,
        }
    }

    fn record_negative_miss(&self, identity: String, now_secs: f64) {
        let mut neg = self
            .negative_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        neg.insert(identity, now_secs);
    }
}
