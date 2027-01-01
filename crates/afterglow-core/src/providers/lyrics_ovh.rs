use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::sync::watch;
use uuid::Uuid;

use crate::http::RetryConfig;
use crate::matcher::{score_confidence, LyricsSearchQuery, LyricsSearchResult};
use crate::models::{LyricDocument, LyricTiming, PlayerChoice};
use crate::multilingual::{
    contains_telugu_script, romanized_spelling_variants, to_nfc, transliterate_telugu_to_latin,
};
use crate::normalizer;
use crate::parsers::{parse_plain, ParseMetadata};
use crate::rate_limiter::ProviderRateLimiter;

use super::{
    is_cancelled, path_encode_ovh, BoxFuture, HttpGetTransport, ProviderFetchOutcome,
    ProviderQueryAttempt, ProviderTraceResult, RemoteLyricsProvider, RetrievalTrack,
};

pub const LYRICS_OVH_PROVIDER_ID: &str = "lyrics.ovh";
pub const LYRICS_OVH_DISPLAY_NAME: &str = "Lyrics.ovh";
pub const LYRICS_OVH_PRIORITY: i32 = 70;
pub const LYRICS_OVH_USER_AGENT: &str =
    "Afterglow/1.0 (https://github.com/afterglow-app; macOS lyrics studio)";
pub const LYRICS_OVH_MAX_RETRIES: usize = 1;
pub const LYRICS_OVH_EXACT_TIMEOUT: Duration = Duration::from_secs(7);
pub const LYRICS_OVH_SUGGEST_TIMEOUT: Duration = Duration::from_secs(6);
pub const LYRICS_OVH_RATE_LIMIT: Duration = Duration::from_millis(350);
pub const LYRICS_OVH_EXACT_CONFIDENCE_THRESHOLD: f64 = 0.50;
pub const LYRICS_OVH_SUGGEST_CONFIDENCE_THRESHOLD: f64 = 0.62;
pub const LYRICS_OVH_MAX_EXACT_ATTEMPTS: usize = 5;
pub const LYRICS_OVH_MAX_SUGGESTIONS: usize = 8;

const LYRICS_OVH_EXACT_URL_PREFIX: &str = "https://api.lyrics.ovh/v1/";
const LYRICS_OVH_SUGGEST_URL_PREFIX: &str = "https://api.lyrics.ovh/suggest/";
const LYRICS_OVH_SOURCE_NAME: &str = "Lyrics.ovh (unsynced)";
const FRENCH_HEADER_PREFIX: &str = "Paroles de la chanson ";

struct Suggestion {
    title: String,
    artist: String,
    isrc: Option<String>,
    score: f64,
}

/// Mirrors Swift `LyricsOvhProvider` in `LyricsManager.swift:318-554`.
///
/// Reuses `HttpGetTransport` (`HttpRetryClient`) and `ProviderRateLimiter` (`0.35s` interval).
pub struct LyricsOvhProvider {
    pub enabled: bool,
    transport: Arc<dyn HttpGetTransport>,
    rate_limiter: Arc<ProviderRateLimiter>,
    exact_retry_config: RetryConfig,
    suggest_retry_config: RetryConfig,
}

impl LyricsOvhProvider {
    pub fn new(
        enabled: bool,
        transport: Arc<dyn HttpGetTransport>,
        rate_limiter: Arc<ProviderRateLimiter>,
    ) -> Self {
        Self {
            enabled,
            transport,
            rate_limiter,
            exact_retry_config: RetryConfig {
                max_retries: LYRICS_OVH_MAX_RETRIES,
                timeout: LYRICS_OVH_EXACT_TIMEOUT,
            },
            suggest_retry_config: RetryConfig {
                max_retries: LYRICS_OVH_MAX_RETRIES,
                timeout: LYRICS_OVH_SUGGEST_TIMEOUT,
            },
        }
    }

    async fn fetch_exact_with_trace(
        &self,
        kind: &str,
        artist: &str,
        title: &str,
        query: &LyricsSearchQuery,
        track: &RetrievalTrack,
        genre: Option<&str>,
        isrc: Option<&str>,
        cancel: Option<&watch::Receiver<bool>>,
    ) -> (Option<ProviderFetchOutcome>, ProviderQueryAttempt) {
        let start = Instant::now();
        self.rate_limiter
            .wait_turn(LYRICS_OVH_PROVIDER_ID, LYRICS_OVH_RATE_LIMIT)
            .await;

        let encoded_artist = path_encode_ovh(artist);
        let encoded_title = path_encode_ovh(title);
        let url = format!("{LYRICS_OVH_EXACT_URL_PREFIX}{encoded_artist}/{encoded_title}");
        let query_str = format!("{artist} / {title}");

        let resp = self
            .transport
            .get(
                &url,
                LYRICS_OVH_USER_AGENT,
                &self.exact_retry_config,
                cancel,
            )
            .await;
        let latency_ms = start.elapsed().as_secs_f64() * 1000.0;

        if resp.failed_network {
            return (
                Some(ProviderFetchOutcome::TransientError(
                    "Lyrics.ovh unreachable".to_string(),
                )),
                ProviderQueryAttempt::new(
                    LYRICS_OVH_PROVIDER_ID,
                    LYRICS_OVH_DISPLAY_NAME,
                    kind,
                    query_str,
                    None,
                    0,
                    None,
                    None,
                    None,
                    "Network error",
                    latency_ms,
                ),
            );
        }

        let raw_lyrics = if resp.status_code == Some(200) {
            resp.data
                .as_deref()
                .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok())
                .and_then(|json| {
                    json.get("lyrics")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
        } else {
            None
        };

        let Some(raw_lyrics) = raw_lyrics else {
            let outcome = if resp.status_code == Some(404) {
                "No match"
            } else {
                "Empty response"
            };
            return (
                None,
                ProviderQueryAttempt::new(
                    LYRICS_OVH_PROVIDER_ID,
                    LYRICS_OVH_DISPLAY_NAME,
                    kind,
                    query_str,
                    resp.status_code,
                    0,
                    None,
                    None,
                    None,
                    outcome,
                    latency_ms,
                ),
            );
        };

        let cleaned = clean_plain_lyrics(&raw_lyrics);
        if cleaned.is_empty() {
            return (
                None,
                ProviderQueryAttempt::new(
                    LYRICS_OVH_PROVIDER_ID,
                    LYRICS_OVH_DISPLAY_NAME,
                    kind,
                    query_str,
                    resp.status_code,
                    0,
                    None,
                    None,
                    None,
                    "Empty lyrics body",
                    latency_ms,
                ),
            );
        }

        let meta = ParseMetadata {
            title,
            artist,
            source_name: LYRICS_OVH_SOURCE_NAME,
            album: (!track.album.is_empty()).then_some(track.album.as_str()),
            duration: (track.duration > 0.0).then_some(track.duration),
            track_identifier: track.track_identifier.as_deref(),
            isrc: None,
        };
        let mut doc = parse_plain(&cleaned, &meta);
        doc.isrc = isrc.map(str::to_string).or_else(|| query.isrc.clone());
        let breakdown = score_confidence(query, &doc, genre);
        let confidence = breakdown.total;

        if confidence < LYRICS_OVH_EXACT_CONFIDENCE_THRESHOLD {
            return (
                None,
                ProviderQueryAttempt::new(
                    LYRICS_OVH_PROVIDER_ID,
                    LYRICS_OVH_DISPLAY_NAME,
                    kind,
                    query_str,
                    resp.status_code,
                    1,
                    Some(title.to_string()),
                    Some(artist.to_string()),
                    Some(confidence),
                    "Rejected low confidence",
                    latency_ms,
                ),
            );
        }

        (
            Some(ProviderFetchOutcome::Hit {
                document: doc,
                confidence,
                provider_id: LYRICS_OVH_PROVIDER_ID.to_string(),
                breakdown,
            }),
            ProviderQueryAttempt::new(
                LYRICS_OVH_PROVIDER_ID,
                LYRICS_OVH_DISPLAY_NAME,
                kind,
                query_str,
                resp.status_code,
                1,
                Some(title.to_string()),
                Some(artist.to_string()),
                Some(confidence),
                "Hit (plain)",
                latency_ms,
            ),
        )
    }

    async fn suggest_best_with_trace(
        &self,
        query: &LyricsSearchQuery,
        genre: Option<&str>,
        cancel: Option<&watch::Receiver<bool>>,
    ) -> (Option<Suggestion>, Option<ProviderQueryAttempt>) {
        let start = Instant::now();
        self.rate_limiter
            .wait_turn(LYRICS_OVH_PROVIDER_ID, LYRICS_OVH_RATE_LIMIT)
            .await;

        let base_title = normalizer::strip_subtitle(&query.title);
        let q_title = if contains_telugu_script(&base_title) {
            transliterate_telugu_to_latin(&base_title)
        } else {
            base_title
        };
        let q_artist = normalizer::primary_artist(&query.artist);
        let q = [q_title.as_str(), q_artist.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if q.is_empty() {
            return (None, None);
        }

        let encoded = path_encode_ovh(&q);
        let url = format!("{LYRICS_OVH_SUGGEST_URL_PREFIX}{encoded}");
        let resp = self
            .transport
            .get(
                &url,
                LYRICS_OVH_USER_AGENT,
                &self.suggest_retry_config,
                cancel,
            )
            .await;
        let latency_ms = start.elapsed().as_secs_f64() * 1000.0;

        let items = if resp.status_code == Some(200) {
            resp.data
                .as_deref()
                .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok())
                .and_then(|json| json.get("data").and_then(Value::as_array).cloned())
        } else {
            None
        };

        let Some(items) = items else {
            let outcome = if resp.failed_network {
                "Network error"
            } else {
                "No suggestions"
            };
            return (
                None,
                Some(ProviderQueryAttempt::new(
                    LYRICS_OVH_PROVIDER_ID,
                    LYRICS_OVH_DISPLAY_NAME,
                    "Suggest",
                    q,
                    resp.status_code,
                    0,
                    None,
                    None,
                    None,
                    outcome,
                    latency_ms,
                )),
            );
        };

        let mut best: Option<Suggestion> = None;
        let mut top_rejected_title: Option<String> = None;
        let mut top_rejected_score = 0.0_f64;

        for item in items.iter().take(LYRICS_OVH_MAX_SUGGESTIONS) {
            let title = item
                .get("title_short")
                .and_then(Value::as_str)
                .or_else(|| item.get("title").and_then(Value::as_str))
                .unwrap_or("");
            let artist = item
                .get("artist")
                .and_then(|a| a.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let album = item
                .get("album")
                .and_then(|a| a.get("title"))
                .and_then(Value::as_str)
                .map(str::to_string);
            let duration = item.get("duration").and_then(Value::as_f64);
            let isrc = item.get("isrc").and_then(Value::as_str).map(str::to_string);

            let stub = LyricDocument {
                id: Uuid::nil(),
                title: title.to_string(),
                artist: artist.to_string(),
                source_name: "suggest".to_string(),
                lines: Vec::new(),
                timing: LyricTiming::Plain,
                album,
                duration,
                track_identifier: None,
                isrc: isrc.clone(),
            };
            let score = score_confidence(query, &stub, genre).total;
            if score > top_rejected_score {
                top_rejected_score = score;
                top_rejected_title = Some(format!("{title} — {artist}"));
            }
            if score < LYRICS_OVH_SUGGEST_CONFIDENCE_THRESHOLD {
                continue;
            }
            if best.as_ref().is_none_or(|b| score > b.score) {
                best = Some(Suggestion {
                    title: title.to_string(),
                    artist: artist.to_string(),
                    isrc,
                    score,
                });
            }
        }

        let outcome = if best.is_some() {
            "Suggestion matched"
        } else {
            "No confident suggestion"
        };
        let matched_title = best
            .as_ref()
            .map(|b| format!("{} — {}", b.title, b.artist))
            .or(top_rejected_title);
        let confidence = best
            .as_ref()
            .map(|b| b.score)
            .or_else(|| (top_rejected_score > 0.0).then_some(top_rejected_score));

        let trace = ProviderQueryAttempt::new(
            LYRICS_OVH_PROVIDER_ID,
            LYRICS_OVH_DISPLAY_NAME,
            "Suggest",
            q,
            resp.status_code,
            items.len(),
            matched_title,
            None,
            confidence,
            outcome,
            latency_ms,
        );
        (best, Some(trace))
    }
}

impl RemoteLyricsProvider for LyricsOvhProvider {
    fn provider_id(&self) -> &'static str {
        LYRICS_OVH_PROVIDER_ID
    }

    fn display_name(&self) -> &'static str {
        LYRICS_OVH_DISPLAY_NAME
    }

    fn priority(&self) -> i32 {
        LYRICS_OVH_PRIORITY
    }

    fn supports_synchronized_lyrics(&self) -> bool {
        false
    }

    fn is_enabled(&self) -> bool {
        self.enabled
    }

    fn fetch<'a>(
        &'a self,
        track: &'a RetrievalTrack,
        query: &'a LyricsSearchQuery,
        cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, ProviderFetchOutcome> {
        Box::pin(async move {
            self.fetch_with_trace(track, query, track.track_genre.as_deref(), cancel)
                .await
                .outcome
        })
    }

    fn fetch_with_trace<'a>(
        &'a self,
        track: &'a RetrievalTrack,
        query: &'a LyricsSearchQuery,
        genre: Option<&'a str>,
        cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, ProviderTraceResult> {
        Box::pin(async move {
            if !self.enabled {
                return ProviderTraceResult {
                    outcome: ProviderFetchOutcome::NotFound,
                    attempts: Vec::new(),
                };
            }

            let mut attempts: Vec<(&'static str, String, String)> = Vec::new();
            let mut seen_pairs = HashSet::new();
            let mut logs = Vec::new();

            let mut add_pair = |kind: &'static str, artist: &str, title: &str| {
                let a_nfc = to_nfc(artist);
                let a = a_nfc.trim();
                let t_nfc = to_nfc(title);
                let t = t_nfc.trim();
                if a.is_empty() || t.is_empty() {
                    return;
                }
                let key = format!("{}|{}", a.to_lowercase(), t.to_lowercase());
                if seen_pairs.insert(key) {
                    attempts.push((kind, a.to_string(), t.to_string()));
                }
            };

            let primary_artist = normalizer::primary_artist(&query.artist);
            let clean_title = normalizer::clean_title(&query.title);
            let base_title = normalizer::strip_subtitle(&query.title);
            let title_has_telugu = contains_telugu_script(&query.title);

            add_pair(
                if title_has_telugu {
                    "Original Telugu title"
                } else {
                    "Exact original"
                },
                &query.artist,
                &query.title,
            );
            add_pair(
                "Cleaned title + primary artist",
                &primary_artist,
                &clean_title,
            );
            add_pair("Base title + primary artist", &primary_artist, &base_title);

            let effective_title = if base_title.is_empty() {
                &clean_title
            } else {
                &base_title
            };
            if title_has_telugu {
                let tr_title = transliterate_telugu_to_latin(effective_title);
                let tr_artist = if contains_telugu_script(&primary_artist) {
                    transliterate_telugu_to_latin(&primary_artist)
                } else {
                    primary_artist.clone()
                };
                add_pair("Transliterated title", &tr_artist, &tr_title);
                if let Some(compact) = romanized_spelling_variants(&tr_title).first() {
                    add_pair("Transliterated spelling", &tr_artist, compact);
                }
            } else if let Some(av) = normalizer::artist_variants(&query.artist).get(1) {
                add_pair("Artist variant", av, effective_title);
            }

            let mut saw_network_error = false;
            for (kind, artist, title) in attempts.iter().take(LYRICS_OVH_MAX_EXACT_ATTEMPTS) {
                if is_cancelled(cancel) {
                    return ProviderTraceResult {
                        outcome: ProviderFetchOutcome::NotFound,
                        attempts: logs,
                    };
                }
                let (outcome, trace) = self
                    .fetch_exact_with_trace(kind, artist, title, query, track, genre, None, cancel)
                    .await;
                logs.push(trace);
                if let Some(out) = outcome {
                    if matches!(out, ProviderFetchOutcome::TransientError(_)) {
                        saw_network_error = true;
                    } else {
                        return ProviderTraceResult {
                            outcome: out,
                            attempts: logs,
                        };
                    }
                }
            }

            if is_cancelled(cancel) {
                return ProviderTraceResult {
                    outcome: ProviderFetchOutcome::NotFound,
                    attempts: logs,
                };
            }

            let (suggested, suggest_trace) =
                self.suggest_best_with_trace(query, genre, cancel).await;
            if let Some(trace) = suggest_trace {
                logs.push(trace);
            }
            if let Some(suggested) = suggested {
                if is_cancelled(cancel) {
                    return ProviderTraceResult {
                        outcome: ProviderFetchOutcome::NotFound,
                        attempts: logs,
                    };
                }
                let (outcome, trace) = self
                    .fetch_exact_with_trace(
                        "Suggest follow-up",
                        &suggested.artist,
                        &suggested.title,
                        query,
                        track,
                        genre,
                        suggested.isrc.as_deref(),
                        cancel,
                    )
                    .await;
                logs.push(trace);
                if let Some(out) = outcome {
                    if matches!(out, ProviderFetchOutcome::TransientError(_)) {
                        saw_network_error = true;
                    } else {
                        return ProviderTraceResult {
                            outcome: out,
                            attempts: logs,
                        };
                    }
                }
            }

            let final_outcome = if saw_network_error && !is_cancelled(cancel) {
                ProviderFetchOutcome::TransientError("Lyrics.ovh network error".to_string())
            } else {
                ProviderFetchOutcome::NotFound
            };
            ProviderTraceResult {
                outcome: final_outcome,
                attempts: logs,
            }
        })
    }

    fn search<'a>(
        &'a self,
        query: &'a LyricsSearchQuery,
        cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, Vec<LyricsSearchResult>> {
        Box::pin(async move {
            if !self.enabled || query.is_empty() {
                return Vec::new();
            }
            let dummy = RetrievalTrack {
                player: PlayerChoice::Automatic,
                title: query.title.clone(),
                artist: query.artist.clone(),
                album: query.album.clone(),
                duration: query.duration.unwrap_or(0.0),
                track_identifier: None,
                isrc: query.isrc.clone(),
                track_genre: None,
            };
            if let ProviderFetchOutcome::Hit {
                document,
                confidence,
                ..
            } = self.fetch(&dummy, query, cancel).await
            {
                return vec![LyricsSearchResult {
                    document,
                    provider_name: LYRICS_OVH_SOURCE_NAME.to_string(),
                    confidence,
                }];
            }
            Vec::new()
        })
    }
}

/// Mirrors Swift `LyricsOvhProvider.cleanPlainLyrics(_:)` (`LyricsManager.swift:525-547`).
fn clean_plain_lyrics(raw: &str) -> String {
    let mut text = raw.replace("\r\n", "\n").replace('\r', "\n");
    if text.starts_with(FRENCH_HEADER_PREFIX) {
        if let Some(pos) = text.find('\n') {
            text = text[pos + 1..].to_string();
        }
    }
    let mut compact: Vec<&str> = Vec::new();
    let mut last_blank = true;
    for line in text.split('\n') {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !last_blank {
                compact.push("");
            }
            last_blank = true;
        } else {
            compact.push(trimmed);
            last_blank = false;
        }
    }
    compact.join("\n").trim().to_string()
}
