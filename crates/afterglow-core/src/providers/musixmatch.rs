use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tokio::sync::watch;

use crate::http::RetryConfig;
use crate::matcher::{normalize_isrc, score_confidence, LyricsSearchQuery, LyricsSearchResult};
use crate::models::PlayerChoice;
use crate::parsers::{parse_plain, ParseMetadata};

use super::{
    build_url_with_query, is_cancelled, BoxFuture, HttpGetTransport, ProviderFetchOutcome,
    RemoteLyricsProvider, RetrievalTrack,
};

pub const MUSIXMATCH_PROVIDER_ID: &str = "musixmatch";
pub const MUSIXMATCH_DISPLAY_NAME: &str = "Musixmatch API";
pub const MUSIXMATCH_PRIORITY: i32 = 90;
pub const MUSIXMATCH_USER_AGENT: &str = "Afterglow/1.0 (macOS lyrics studio)";
pub const MUSIXMATCH_MAX_RETRIES: usize = 1;
pub const MUSIXMATCH_TIMEOUT: Duration = Duration::from_secs(8);

const MUSIXMATCH_ENDPOINT: &str = "https://api.musixmatch.com/ws/1.1/matcher.lyrics.get";
const COMMERCIAL_NOTICE: &str = "This Lyrics is NOT for Commercial use";
const WATERMARK_PREFIX: &str = "*******";

/// Mirrors Swift `MusixmatchAPIProvider` in `UniversalLyricsEngine.swift:531-600`.
///
/// Notes:
/// - Does NOT use `ProviderRateLimiter` (matching the original Swift implementation).
/// - Uses the default `RemoteLyricsProvider::fetch_with_trace` implementation (never logs `apikey`).
/// - Does NOT inspect an `instrumental` flag and does NOT apply a minimum confidence gate.
pub struct MusixmatchAPIProvider {
    api_key: String,
    transport: Arc<dyn HttpGetTransport>,
    retry_config: RetryConfig,
}

impl MusixmatchAPIProvider {
    pub fn new(api_key: impl Into<String>, transport: Arc<dyn HttpGetTransport>) -> Self {
        Self {
            api_key: api_key.into(),
            transport,
            retry_config: RetryConfig {
                max_retries: MUSIXMATCH_MAX_RETRIES,
                timeout: MUSIXMATCH_TIMEOUT,
            },
        }
    }
}

impl RemoteLyricsProvider for MusixmatchAPIProvider {
    fn provider_id(&self) -> &'static str {
        MUSIXMATCH_PROVIDER_ID
    }

    fn display_name(&self) -> &'static str {
        MUSIXMATCH_DISPLAY_NAME
    }

    fn priority(&self) -> i32 {
        MUSIXMATCH_PRIORITY
    }

    fn supports_synchronized_lyrics(&self) -> bool {
        false
    }

    fn is_enabled(&self) -> bool {
        !self.api_key.trim().is_empty()
    }

    fn fetch<'a>(
        &'a self,
        track: &'a RetrievalTrack,
        query: &'a LyricsSearchQuery,
        cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, ProviderFetchOutcome> {
        Box::pin(async move {
            let key = self.api_key.trim();
            if key.is_empty() || is_cancelled(cancel) {
                return ProviderFetchOutcome::NotFound;
            }

            let normalized_isrc = normalize_isrc(query.isrc.as_deref());
            let mut items = vec![
                ("apikey", key),
                ("q_track", query.title.as_str()),
                ("q_artist", query.artist.as_str()),
            ];
            if let Some(isrc) = normalized_isrc.as_deref() {
                items.push(("track_isrc", isrc));
            }
            let url = build_url_with_query(MUSIXMATCH_ENDPOINT, &items);

            let resp = self
                .transport
                .get(&url, MUSIXMATCH_USER_AGENT, &self.retry_config, cancel)
                .await;

            if resp.failed_network {
                return ProviderFetchOutcome::TransientError(
                    "Musixmatch network error".to_string(),
                );
            }

            if resp.status_code != Some(200) {
                return ProviderFetchOutcome::NotFound;
            }
            let Some(data) = resp.data.as_deref() else {
                return ProviderFetchOutcome::NotFound;
            };
            let Ok(json) = serde_json::from_slice::<Value>(data) else {
                return ProviderFetchOutcome::NotFound;
            };

            let status_code = json
                .get("message")
                .and_then(|m| m.get("header"))
                .and_then(|h| h.get("status_code"))
                .and_then(Value::as_i64);
            if status_code != Some(200) {
                return ProviderFetchOutcome::NotFound;
            }

            let Some(raw) = json
                .get("message")
                .and_then(|m| m.get("body"))
                .and_then(|b| b.get("lyrics"))
                .and_then(|l| l.get("lyrics_body"))
                .and_then(Value::as_str)
            else {
                return ProviderFetchOutcome::NotFound;
            };

            let cleaned = strip_musixmatch_watermark(raw);
            if cleaned.is_empty() {
                return ProviderFetchOutcome::NotFound;
            }

            let meta = ParseMetadata {
                title: &track.title,
                artist: &track.artist,
                source_name: MUSIXMATCH_DISPLAY_NAME,
                album: (!track.album.is_empty()).then_some(track.album.as_str()),
                duration: (track.duration > 0.0).then_some(track.duration),
                track_identifier: track.track_identifier.as_deref(),
                isrc: None,
            };
            let mut doc = parse_plain(&cleaned, &meta);
            doc.isrc = query.isrc.clone();
            let breakdown = score_confidence(query, &doc, None);
            ProviderFetchOutcome::Hit {
                document: doc,
                confidence: breakdown.total,
                provider_id: MUSIXMATCH_PROVIDER_ID.to_string(),
                breakdown,
            }
        })
    }

    fn search<'a>(
        &'a self,
        query: &'a LyricsSearchQuery,
        cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, Vec<LyricsSearchResult>> {
        Box::pin(async move {
            if !self.is_enabled() {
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
                    provider_name: MUSIXMATCH_DISPLAY_NAME.to_string(),
                    confidence,
                }];
            }
            Vec::new()
        })
    }
}

/// Mirrors Swift's `components(separatedBy: .newlines)` filtering and trimming
/// (`UniversalLyricsEngine.swift:574-578`).
fn strip_musixmatch_watermark(raw: &str) -> String {
    split_unicode_newlines(raw)
        .into_iter()
        .filter(|line| {
            !line.contains(COMMERCIAL_NOTICE) && !line.trim().starts_with(WATERMARK_PREFIX)
        })
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

fn split_unicode_newlines(source: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let bytes = source.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let ch_len = if bytes[i] == b'\r' {
            parts.push(&source[start..i]);
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                2
            } else {
                1
            }
        } else if bytes[i] == b'\n' {
            parts.push(&source[start..i]);
            1
        } else {
            let Some(ch) = source[i..].chars().next() else {
                break;
            };
            if matches!(ch, '\u{0085}' | '\u{2028}' | '\u{2029}') {
                parts.push(&source[start..i]);
                ch.len_utf8()
            } else {
                i += ch.len_utf8();
                continue;
            }
        };
        i += ch_len;
        start = i;
    }
    parts.push(&source[start..]);
    parts
}
