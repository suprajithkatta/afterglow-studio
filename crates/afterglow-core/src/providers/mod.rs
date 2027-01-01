pub mod cider;
pub mod engine;
pub mod lrclib;
pub mod lyrics_ovh;
pub mod musicbrainz;
pub mod musixmatch;

use std::future::Future;
use std::pin::Pin;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use uuid::Uuid;

use crate::cache::now_apple_secs;
use crate::http::{HttpResponse, HttpRetryClient, RetryConfig};
use crate::matcher::{
    LyricsConfidenceBreakdown, LyricsSearchQuery, LyricsSearchResult, TrackIdentity,
};
use crate::models::{LyricDocument, PlayerChoice};
use crate::normalizer;

/// Boxed `Send` future alias used to keep `RemoteLyricsProvider` and `HttpGetTransport`
/// object-safe without introducing an `async-trait` dependency.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Mirrors Swift `ProviderQueryAttempt` in `MultilingualLyrics.swift:833-846`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderQueryAttempt {
    pub id: Uuid,
    #[serde(rename = "providerID")]
    pub provider_id: String,
    pub provider_name: String,
    pub query_kind: String,
    pub query_string: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u16>,
    pub result_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
    pub outcome: String,
    pub latency_ms: f64,
    /// Seconds since Apple Reference Date (2001-01-01T00:00:00Z), matching Swift `Date`.
    pub timestamp: f64,
}

impl ProviderQueryAttempt {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        provider_id: impl Into<String>,
        provider_name: impl Into<String>,
        query_kind: impl Into<String>,
        query_string: impl Into<String>,
        http_status: Option<u16>,
        result_count: usize,
        matched_title: Option<String>,
        matched_artist: Option<String>,
        confidence: Option<f64>,
        outcome: impl Into<String>,
        latency_ms: f64,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            provider_id: provider_id.into(),
            provider_name: provider_name.into(),
            query_kind: query_kind.into(),
            query_string: query_string.into(),
            http_status,
            result_count,
            matched_title,
            matched_artist,
            confidence,
            outcome: outcome.into(),
            latency_ms,
            timestamp: now_apple_secs(),
        }
    }
}

/// Playback track metadata required by remote lyrics providers.
/// Mirrors the provider-relevant fields of Swift `PlaybackSnapshot` without modifying `matcher::TrackIdentity`.
#[derive(Debug, Clone, PartialEq)]
pub struct RetrievalTrack {
    pub player: PlayerChoice,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    pub track_identifier: Option<String>,
    pub isrc: Option<String>,
    pub track_genre: Option<String>,
}

impl Default for RetrievalTrack {
    fn default() -> Self {
        Self {
            player: PlayerChoice::Automatic,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            duration: 0.0,
            track_identifier: None,
            isrc: None,
            track_genre: None,
        }
    }
}

impl RetrievalTrack {
    pub fn identity(&self) -> String {
        normalizer::identity_key(&self.artist, &self.title)
    }

    pub fn to_track_identity(&self) -> TrackIdentity {
        TrackIdentity {
            title: self.title.clone(),
            artist: self.artist.clone(),
            album: self.album.clone(),
            duration: self.duration,
            track_identifier: self.track_identifier.clone(),
            isrc: self.isrc.clone(),
        }
    }

    pub fn to_search_query(&self) -> LyricsSearchQuery {
        LyricsSearchQuery {
            title: self.title.clone(),
            artist: self.artist.clone(),
            album: self.album.clone(),
            duration: (self.duration > 0.0).then_some(self.duration),
            isrc: self.isrc.clone(),
        }
    }
}

/// Mirrors Swift `ProviderFetchOutcome` in `UniversalLyricsEngine.swift:165-170`.
#[derive(Debug, Clone, PartialEq)]
pub enum ProviderFetchOutcome {
    Hit {
        document: LyricDocument,
        confidence: f64,
        provider_id: String,
        breakdown: LyricsConfidenceBreakdown,
    },
    Instrumental {
        provider_id: String,
    },
    NotFound,
    TransientError(String),
}

/// Mirrors Swift `ProviderTraceResult` in `UniversalLyricsEngine.swift:172-175`.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderTraceResult {
    pub outcome: ProviderFetchOutcome,
    pub attempts: Vec<ProviderQueryAttempt>,
}

/// Mirrors Swift `UniversalLyricsDiagnostics` in `UniversalLyricsEngine.swift:177-189`.
#[derive(Debug, Clone, PartialEq)]
pub struct UniversalLyricsDiagnostics {
    pub attempted_providers: Vec<String>,
    pub winning_provider: Option<String>,
    pub resolved_isrc: Option<String>,
    pub isrc_source: String,
    pub from_cache: bool,
    pub cache_status: String,
    pub confidence: Option<f64>,
    pub confidence_summary: Option<String>,
    pub attempts: Vec<ProviderQueryAttempt>,
    pub failure_reason: Option<String>,
    pub notes: Vec<String>,
}

impl Default for UniversalLyricsDiagnostics {
    fn default() -> Self {
        Self {
            attempted_providers: Vec::new(),
            winning_provider: None,
            resolved_isrc: None,
            isrc_source: "Unavailable".to_string(),
            from_cache: false,
            cache_status: "Miss".to_string(),
            confidence: None,
            confidence_summary: None,
            attempts: Vec::new(),
            failure_reason: None,
            notes: Vec::new(),
        }
    }
}

/// Mirrors Swift `UniversalLyricsResult` in `UniversalLyricsEngine.swift:191-195`.
#[derive(Debug, Clone, PartialEq)]
pub struct UniversalLyricsResult {
    pub document: Option<LyricDocument>,
    pub instrumental: bool,
    pub diagnostics: UniversalLyricsDiagnostics,
}

/// Abstraction over `HttpRetryClient::get` so providers reuse Subsystem 5 in production
/// while remaining deterministically testable without external network access.
pub trait HttpGetTransport: Send + Sync {
    fn get<'a>(
        &'a self,
        url: &'a str,
        user_agent: &'a str,
        config: &'a RetryConfig,
        cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, HttpResponse>;
}

impl HttpGetTransport for HttpRetryClient {
    fn get<'a>(
        &'a self,
        url: &'a str,
        user_agent: &'a str,
        config: &'a RetryConfig,
        cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, HttpResponse> {
        Box::pin(async move { HttpRetryClient::get(self, url, user_agent, config, cancel).await })
    }
}

/// Mirrors Swift `RemoteLyricsProvider` in `UniversalLyricsEngine.swift:197-235`.
pub trait RemoteLyricsProvider: Send + Sync {
    fn provider_id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn priority(&self) -> i32;
    fn supports_synchronized_lyrics(&self) -> bool {
        true
    }
    fn is_enabled(&self) -> bool;

    fn fetch<'a>(
        &'a self,
        track: &'a RetrievalTrack,
        query: &'a LyricsSearchQuery,
        cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, ProviderFetchOutcome>;

    fn fetch_with_trace<'a>(
        &'a self,
        track: &'a RetrievalTrack,
        query: &'a LyricsSearchQuery,
        _genre: Option<&'a str>,
        cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, ProviderTraceResult> {
        Box::pin(async move {
            let start = Instant::now();
            let outcome = self.fetch(track, query, cancel).await;
            let latency_ms = start.elapsed().as_secs_f64() * 1000.0;
            let (outcome_desc, conf, matched) = match &outcome {
                ProviderFetchOutcome::Hit {
                    document,
                    confidence,
                    ..
                } => {
                    let timing = match document.timing {
                        crate::models::LyricTiming::Word => "word",
                        crate::models::LyricTiming::Line => "line",
                        crate::models::LyricTiming::Plain => "plain",
                    };
                    (
                        format!("Hit ({timing})"),
                        Some(*confidence),
                        Some(document.title.clone()),
                    )
                }
                ProviderFetchOutcome::Instrumental { .. } => {
                    ("Instrumental".to_string(), None, None)
                }
                ProviderFetchOutcome::NotFound => ("No match".to_string(), None, None),
                ProviderFetchOutcome::TransientError(msg) => (msg.clone(), None, None),
            };
            let kind = if query.isrc.is_some() {
                "ISRC + metadata"
            } else {
                "Metadata"
            };
            let attempt = ProviderQueryAttempt::new(
                self.provider_id(),
                self.display_name(),
                kind,
                format!("{} / {}", query.title, query.artist),
                None,
                usize::from(matched.is_some()),
                matched,
                None,
                conf,
                outcome_desc,
                latency_ms,
            );
            ProviderTraceResult {
                outcome,
                attempts: vec![attempt],
            }
        })
    }

    fn search<'a>(
        &'a self,
        query: &'a LyricsSearchQuery,
        cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, Vec<LyricsSearchResult>>;
}

/// Returns true if the cancellation watch channel has fired.
pub(crate) fn is_cancelled(cancel: Option<&watch::Receiver<bool>>) -> bool {
    cancel.is_some_and(|rx| *rx.borrow())
}

/// Percent-encodes a URL query component using RFC 3986 unreserved characters.
/// Spaces encode as `%20` to match Swift `URLComponents.queryItems`.
pub fn url_encode_query_value(value: &str) -> String {
    percent_encode(value, |b| {
        b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~')
    })
}

/// Builds a URL with percent-encoded query parameters while preserving item order.
pub fn build_url_with_query(base_url: &str, items: &[(&str, &str)]) -> String {
    if items.is_empty() {
        return base_url.to_string();
    }
    let query = items
        .iter()
        .map(|(k, v)| {
            format!(
                "{}={}",
                url_encode_query_value(k),
                url_encode_query_value(v)
            )
        })
        .collect::<Vec<_>>()
        .join("&");
    format!("{base_url}?{query}")
}

/// Mirrors Swift `LyricsOvhProvider.pathEncode(_:)` (`urlPathAllowed` minus `/?#[]@!$&'()*+,;=`).
pub fn path_encode_ovh(value: &str) -> String {
    percent_encode(value, |b| {
        b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b':')
    })
}

fn percent_encode(input: &str, is_unreserved: impl Fn(u8) -> bool) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if is_unreserved(b) {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(&mut out, "%{b:02X}");
        }
    }
    out
}
