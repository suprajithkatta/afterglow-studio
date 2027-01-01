use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::http::RetryConfig;
use crate::matcher::{score_confidence, LyricsSearchQuery, LyricsSearchResult};
use crate::models::{LyricDocument, LyricTiming};
use crate::multilingual::{contains_telugu_script, detect_language};
use crate::normalizer;
use crate::parsers::{parse_lrc, parse_lyricsfile_yaml, parse_plain, ParseMetadata};
use crate::rate_limiter::ProviderRateLimiter;

use super::{
    build_url_with_query, is_cancelled, BoxFuture, HttpGetTransport, ProviderFetchOutcome,
    ProviderQueryAttempt, ProviderTraceResult, RemoteLyricsProvider, RetrievalTrack,
};

pub const LRCLIB_PROVIDER_ID: &str = "lrclib";
pub const LRCLIB_DISPLAY_NAME: &str = "LRCLIB";
pub const LRCLIB_PRIORITY: i32 = 100;
pub const LRCLIB_USER_AGENT: &str =
    "Afterglow/1.0 (https://github.com/afterglow-app; macOS lyrics studio)";
pub const LRCLIB_MAX_RETRIES: usize = 2;
pub const LRCLIB_TIMEOUT: Duration = Duration::from_secs(10);
pub const LRCLIB_RATE_LIMIT: Duration = Duration::from_millis(200);
pub const LRCLIB_FETCH_CONFIDENCE_THRESHOLD: f64 = 0.54;
pub const LRCLIB_SEARCH_CONFIDENCE_THRESHOLD: f64 = 0.42;

const LRCLIB_GET_URL: &str = "https://lrclib.net/api/get";
const LRCLIB_SEARCH_URL: &str = "https://lrclib.net/api/search";

/// Mirrors Swift `LRCLIBRecord` in `LRCLIBProvider.swift:3-15`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LRCLIBRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instrumental: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_word_sync: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plain_lyrics: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synced_lyrics: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lyricsfile: Option<String>,
}

/// Schema representation of Swift `LRCLIBCache.Entry` in `LRCLIBProvider.swift:344-348`.
/// Migration logic is intentionally deferred to the engine integration stage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyLRCLIBCacheEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<LRCLIBRecord>,
    pub instrumental: bool,
    /// Seconds since Apple Reference Date (2001-01-01T00:00:00Z).
    pub cached_at: f64,
}

/// Mirrors Swift `LRCLIBFetchOutcome` in `LRCLIBProvider.swift:17-23`.
#[derive(Debug, Clone, PartialEq)]
pub struct LRCLIBFetchOutcome {
    pub document: Option<LyricDocument>,
    pub instrumental: bool,
    pub from_cache: bool,
    pub attempts: Vec<ProviderQueryAttempt>,
    pub saw_network_failure: bool,
}

/// Mirrors Swift `LRCLIBMetadata` in `LRCLIBProvider.swift:25-75`.
pub struct LRCLIBMetadata;

impl LRCLIBMetadata {
    pub fn clean_title(title: &str) -> String {
        normalizer::clean_title(title)
    }

    pub fn primary_artist(artist: &str) -> String {
        normalizer::primary_artist(artist)
    }

    pub fn is_acceptable_match(
        query: &LyricsSearchQuery,
        record: &LRCLIBRecord,
        genre: Option<&str>,
    ) -> bool {
        Self::score_record(query, record, genre) >= LRCLIB_FETCH_CONFIDENCE_THRESHOLD
    }

    pub fn score_record(
        query: &LyricsSearchQuery,
        record: &LRCLIBRecord,
        genre: Option<&str>,
    ) -> f64 {
        let title = record
            .track_name
            .as_deref()
            .or(record.name.as_deref())
            .unwrap_or("");
        let artist = record.artist_name.as_deref().unwrap_or("");
        let stub = LyricDocument {
            id: uuid::Uuid::nil(),
            title: title.to_string(),
            artist: artist.to_string(),
            source_name: LRCLIB_PROVIDER_ID.to_string(),
            lines: Vec::new(),
            timing: LyricTiming::Plain,
            album: record.album_name.clone(),
            duration: record.duration,
            track_identifier: None,
            isrc: None,
        };
        score_confidence(query, &stub, genre).total
    }

    pub fn has_telugu_script(record: &LRCLIBRecord) -> bool {
        let combined = format!(
            "{}{}{}",
            record.synced_lyrics.as_deref().unwrap_or(""),
            record.plain_lyrics.as_deref().unwrap_or(""),
            record.lyricsfile.as_deref().unwrap_or("")
        );
        contains_telugu_script(&combined)
    }

    pub fn has_word_sync(record: &LRCLIBRecord) -> bool {
        record.has_word_sync == Some(true)
            || record
                .lyricsfile
                .as_deref()
                .is_some_and(|s| s.contains("words:"))
    }

    pub fn ranking_score(
        query: &LyricsSearchQuery,
        record: &LRCLIBRecord,
        genre: Option<&str>,
    ) -> f64 {
        let base = Self::score_record(query, record, genre);
        if base < LRCLIB_FETCH_CONFIDENCE_THRESHOLD {
            return base;
        }
        let has_word = Self::has_word_sync(record);
        let has_synced = record
            .synced_lyrics
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
        let has_plain = record
            .plain_lyrics
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
        let timing_score = if has_word {
            3.0
        } else if has_synced {
            2.0
        } else if has_plain {
            1.0
        } else {
            return base - 0.5;
        };
        let detection = detect_language(&query.title, &query.artist, &query.album, genre, None);
        let telugu_bonus = if detection.language.is_telugu() && Self::has_telugu_script(record) {
            0.08
        } else {
            0.0
        };
        timing_score + base + telugu_bonus
    }
}

/// Mirrors Swift `LRCLIBRecordConverter` in `LRCLIBProvider.swift:293-341`.
/// Precedence: `lyricsfile` YAML > `syncedLyrics` LRC > `plainLyrics` plain text.
pub struct LRCLIBRecordConverter;

impl LRCLIBRecordConverter {
    pub fn to_document(
        record: &LRCLIBRecord,
        fallback_query: &LyricsSearchQuery,
        track_identifier: Option<&str>,
    ) -> Option<LyricDocument> {
        let title_candidate = record
            .track_name
            .as_deref()
            .or(record.name.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let resolved_title = title_candidate.unwrap_or(&fallback_query.title);

        let artist_candidate = record
            .artist_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let resolved_artist = artist_candidate.unwrap_or(&fallback_query.artist);

        let album = record.album_name.as_deref().map(str::trim);
        let duration = record.duration.or(fallback_query.duration);
        let source_name = record
            .id
            .map(|id| format!("LRCLIB #{id}"))
            .unwrap_or_else(|| LRCLIB_DISPLAY_NAME.to_string());

        let meta = ParseMetadata {
            title: resolved_title,
            artist: resolved_artist,
            source_name: &source_name,
            album,
            duration,
            track_identifier,
            isrc: None,
        };

        if let Some(lyricsfile) = record.lyricsfile.as_deref() {
            if !lyricsfile.trim().is_empty() {
                if let Some(doc) = parse_lyricsfile_yaml(lyricsfile, &meta) {
                    return Some(doc);
                }
            }
        }

        if let Some(synced) = record.synced_lyrics.as_deref() {
            if !synced.trim().is_empty() {
                let doc = parse_lrc(synced, &meta);
                if !doc.lines.is_empty() {
                    return Some(doc);
                }
            }
        }

        if let Some(plain) = record.plain_lyrics.as_deref() {
            if !plain.trim().is_empty() {
                let doc = parse_plain(plain, &meta);
                if !doc.lines.is_empty() {
                    return Some(doc);
                }
            }
        }

        None
    }
}

/// Mirrors Swift `LRCLIBLyricsProvider` in `LRCLIBProvider.swift:405-645`.
///
/// Always reuses Subsystem 5's `HttpGetTransport` (`HttpRetryClient`) and `ProviderRateLimiter`.
/// Legacy `LRCLIBCache` migration is intentionally handled by the engine stage, not here.
pub struct LRCLIBLyricsProvider {
    transport: Arc<dyn HttpGetTransport>,
    rate_limiter: Arc<ProviderRateLimiter>,
    retry_config: RetryConfig,
}

impl LRCLIBLyricsProvider {
    pub fn new(
        transport: Arc<dyn HttpGetTransport>,
        rate_limiter: Arc<ProviderRateLimiter>,
    ) -> Self {
        Self {
            transport,
            rate_limiter,
            retry_config: RetryConfig {
                max_retries: LRCLIB_MAX_RETRIES,
                timeout: LRCLIB_TIMEOUT,
            },
        }
    }

    pub async fn search(
        &self,
        query: &LyricsSearchQuery,
        cancel: Option<&watch::Receiver<bool>>,
    ) -> Vec<LyricsSearchResult> {
        if query.is_empty() {
            return Vec::new();
        }
        let (records, _, _) = self.search_records_with_status(query, None, cancel).await;
        let mut results = Vec::new();
        let mut seen_ids = HashSet::new();
        for record in records {
            if let Some(id) = record.id {
                if !seen_ids.insert(id) {
                    continue;
                }
            }
            let confidence = LRCLIBMetadata::score_record(query, &record, None);
            if confidence < LRCLIB_SEARCH_CONFIDENCE_THRESHOLD {
                continue;
            }
            if let Some(doc) = LRCLIBRecordConverter::to_document(&record, query, None) {
                results.push(LyricsSearchResult {
                    document: doc,
                    provider_name: LRCLIB_DISPLAY_NAME.to_string(),
                    confidence,
                });
            }
        }
        results.sort_by(|a, b| {
            b.has_synchronized_lyrics()
                .cmp(&a.has_synchronized_lyrics())
                .then_with(|| {
                    (b.document.timing == LyricTiming::Word)
                        .cmp(&(a.document.timing == LyricTiming::Word))
                })
                .then_with(|| b.confidence.total_cmp(&a.confidence))
        });
        results
    }

    pub async fn fetch_best(
        &self,
        track: &RetrievalTrack,
        cancel: Option<&watch::Receiver<bool>>,
    ) -> LRCLIBFetchOutcome {
        let query = track.to_search_query();
        let genre = track.track_genre.as_deref();
        let mut logs = Vec::new();

        let (exact, exact_logs) = self.fetch_exact_with_trace(&query, genre, cancel).await;
        logs.extend(exact_logs);

        let mut candidates = Vec::new();
        if let Some(exact_record) = exact {
            if is_pure_instrumental(&exact_record) {
                return LRCLIBFetchOutcome {
                    document: None,
                    instrumental: true,
                    from_cache: false,
                    attempts: logs,
                    saw_network_failure: false,
                };
            }
            if LRCLIBMetadata::is_acceptable_match(&query, &exact_record, genre) {
                if let Some(doc) = LRCLIBRecordConverter::to_document(
                    &exact_record,
                    &query,
                    track.track_identifier.as_deref(),
                ) {
                    let detection =
                        detect_language(&track.title, &track.artist, &track.album, genre, None);
                    let already_ideal = doc.timing == LyricTiming::Word
                        && (!detection.language.is_telugu()
                            || LRCLIBMetadata::has_telugu_script(&exact_record));
                    if already_ideal {
                        return LRCLIBFetchOutcome {
                            document: Some(doc),
                            instrumental: false,
                            from_cache: false,
                            attempts: logs,
                            saw_network_failure: false,
                        };
                    }
                    candidates.push(exact_record);
                }
            }
        }

        if is_cancelled(cancel) {
            return LRCLIBFetchOutcome {
                document: None,
                instrumental: false,
                from_cache: false,
                attempts: logs,
                saw_network_failure: false,
            };
        }

        let (records, encountered_network_failure, search_logs) =
            self.search_records_with_status(&query, genre, cancel).await;
        logs.extend(search_logs);
        candidates.extend(records);

        if let Some(best) = select_best(&candidates, &query, genre) {
            if is_pure_instrumental(best) {
                return LRCLIBFetchOutcome {
                    document: None,
                    instrumental: true,
                    from_cache: false,
                    attempts: logs,
                    saw_network_failure: false,
                };
            }
            if let Some(doc) =
                LRCLIBRecordConverter::to_document(best, &query, track.track_identifier.as_deref())
            {
                return LRCLIBFetchOutcome {
                    document: Some(doc),
                    instrumental: false,
                    from_cache: false,
                    attempts: logs,
                    saw_network_failure: false,
                };
            }
        }

        LRCLIBFetchOutcome {
            document: None,
            instrumental: false,
            from_cache: false,
            attempts: logs,
            saw_network_failure: encountered_network_failure,
        }
    }

    async fn fetch_exact_with_trace(
        &self,
        query: &LyricsSearchQuery,
        genre: Option<&str>,
        cancel: Option<&watch::Receiver<bool>>,
    ) -> (Option<LRCLIBRecord>, Vec<ProviderQueryAttempt>) {
        if query.title.is_empty() || query.artist.is_empty() {
            return (None, Vec::new());
        }
        let mut logs = Vec::new();
        let mut variants: Vec<(&'static str, Vec<(&'static str, String)>)> = Vec::new();

        let mut full = vec![
            ("track_name", query.title.clone()),
            ("artist_name", query.artist.clone()),
        ];
        if !query.album.is_empty() {
            full.push(("album_name", query.album.clone()));
        }
        if let Some(duration) = query.duration {
            if duration > 0.0 {
                full.push(("duration", (duration.round() as i64).to_string()));
            }
        }
        variants.push(("Exact /api/get", full));

        let clean_title = normalizer::clean_title(&query.title);
        let primary_artist = normalizer::primary_artist(&query.artist);
        if !clean_title.is_empty()
            && !primary_artist.is_empty()
            && (clean_title != query.title || primary_artist != query.artist)
        {
            variants.push((
                "Cleaned /api/get",
                vec![("track_name", clean_title), ("artist_name", primary_artist)],
            ));
        }

        for (kind, owned_items) in variants {
            if is_cancelled(cancel) {
                break;
            }
            let item_refs: Vec<(&str, &str)> =
                owned_items.iter().map(|(k, v)| (*k, v.as_str())).collect();
            let url = build_url_with_query(LRCLIB_GET_URL, &item_refs);
            let query_desc = item_refs
                .iter()
                .map(|(k, v)| format!("{k}=\"{v}\""))
                .collect::<Vec<_>>()
                .join(" ");

            let started = Instant::now();
            self.rate_limiter
                .wait_turn(LRCLIB_PROVIDER_ID, LRCLIB_RATE_LIMIT)
                .await;
            let resp = self
                .transport
                .get(&url, LRCLIB_USER_AGENT, &self.retry_config, cancel)
                .await;
            let latency_ms = started.elapsed().as_secs_f64() * 1000.0;

            if resp.status_code == Some(200) {
                if let Some(data) = resp.data.as_deref() {
                    if let Ok(record) = serde_json::from_slice::<LRCLIBRecord>(data) {
                        let score = LRCLIBMetadata::score_record(query, &record, genre);
                        let accepted = score >= LRCLIB_FETCH_CONFIDENCE_THRESHOLD;
                        let matched_title =
                            record.track_name.clone().or_else(|| record.name.clone());
                        logs.push(ProviderQueryAttempt::new(
                            LRCLIB_PROVIDER_ID,
                            LRCLIB_DISPLAY_NAME,
                            kind,
                            query_desc,
                            resp.status_code,
                            1,
                            matched_title,
                            record.artist_name.clone(),
                            Some(score),
                            if accepted {
                                "Exact hit"
                            } else {
                                "Rejected low confidence"
                            },
                            latency_ms,
                        ));
                        if accepted {
                            return (Some(record), logs);
                        }
                        continue;
                    }
                }
            }

            let outcome = match resp.status_code {
                Some(404) => "No exact match".to_string(),
                None => {
                    if is_cancelled(cancel) && !resp.failed_network {
                        "Cancelled".to_string()
                    } else {
                        "Network error".to_string()
                    }
                }
                Some(code) => format!("HTTP {code}"),
            };
            logs.push(ProviderQueryAttempt::new(
                LRCLIB_PROVIDER_ID,
                LRCLIB_DISPLAY_NAME,
                kind,
                query_desc,
                resp.status_code,
                0,
                None,
                None,
                None,
                outcome,
                latency_ms,
            ));
        }

        (None, logs)
    }

    async fn search_records_with_status(
        &self,
        query: &LyricsSearchQuery,
        genre: Option<&str>,
        cancel: Option<&watch::Receiver<bool>>,
    ) -> (Vec<LRCLIBRecord>, bool, Vec<ProviderQueryAttempt>) {
        let mut collected: Vec<LRCLIBRecord> = Vec::new();
        let mut seen_ids = HashSet::new();
        let mut any_failure = false;
        let mut logs = Vec::new();
        let detection = detect_language(&query.title, &query.artist, &query.album, genre, None);

        let variants = normalizer::query_variants(&query.title, &query.artist, &query.album, genre);
        let mut seen_query_keys = HashSet::new();

        for (index, variant) in variants.iter().enumerate() {
            if is_cancelled(cancel) {
                break;
            }
            let items: Vec<(&str, &str)> = match variant.q.as_deref() {
                Some(q) if !q.is_empty() => vec![("q", q)],
                _ => {
                    let mut list = Vec::new();
                    if !variant.title.is_empty() {
                        list.push(("track_name", variant.title.as_str()));
                    }
                    if !variant.artist.is_empty() {
                        list.push(("artist_name", variant.artist.as_str()));
                    }
                    list
                }
            };
            if items.is_empty() {
                continue;
            }
            let mut dedupe_parts: Vec<String> = items
                .iter()
                .map(|(k, v)| format!("{k}={}", v.to_lowercase()))
                .collect();
            dedupe_parts.sort();
            let dedupe_key = dedupe_parts.join("&");
            if !seen_query_keys.insert(dedupe_key) {
                continue;
            }

            let url = build_url_with_query(LRCLIB_SEARCH_URL, &items);
            let started = Instant::now();
            self.rate_limiter
                .wait_turn(LRCLIB_PROVIDER_ID, LRCLIB_RATE_LIMIT)
                .await;
            let resp = self
                .transport
                .get(&url, LRCLIB_USER_AGENT, &self.retry_config, cancel)
                .await;
            let latency_ms = started.elapsed().as_secs_f64() * 1000.0;

            if resp.status_code.is_none() {
                if !is_cancelled(cancel) || resp.failed_network {
                    any_failure = true;
                }
                logs.push(ProviderQueryAttempt::new(
                    LRCLIB_PROVIDER_ID,
                    LRCLIB_DISPLAY_NAME,
                    variant.kind.clone(),
                    variant.display_string(),
                    None,
                    0,
                    None,
                    None,
                    None,
                    if is_cancelled(cancel) && !resp.failed_network {
                        "Cancelled"
                    } else {
                        "Network error"
                    },
                    latency_ms,
                ));
                continue;
            }

            let decoded = if resp.status_code == Some(200) {
                resp.data
                    .as_deref()
                    .and_then(|bytes| serde_json::from_slice::<Vec<LRCLIBRecord>>(bytes).ok())
            } else {
                None
            };

            let Some(records) = decoded else {
                logs.push(ProviderQueryAttempt::new(
                    LRCLIB_PROVIDER_ID,
                    LRCLIB_DISPLAY_NAME,
                    variant.kind.clone(),
                    variant.display_string(),
                    resp.status_code,
                    0,
                    None,
                    None,
                    None,
                    "No match",
                    latency_ms,
                ));
                continue;
            };

            for record in &records {
                if let Some(id) = record.id {
                    if seen_ids.insert(id) {
                        collected.push(record.clone());
                    }
                } else {
                    collected.push(record.clone());
                }
            }

            let best_now = select_best(&records, query, genre);
            let best_score = best_now.map(|r| LRCLIBMetadata::score_record(query, r, genre));
            let outcome_label = if let Some(best) = best_now {
                let timing_tag = if LRCLIBMetadata::has_word_sync(best) {
                    "word"
                } else if best.synced_lyrics.as_deref().is_some_and(|s| !s.is_empty()) {
                    "line"
                } else {
                    "plain"
                };
                let te_tag = if LRCLIBMetadata::has_telugu_script(best) {
                    ", Telugu script"
                } else {
                    ""
                };
                format!("Matched ({timing_tag}{te_tag})")
            } else if records.is_empty() {
                "No results".to_string()
            } else {
                "Rejected low confidence".to_string()
            };

            let matched_title = best_now
                .and_then(|r| r.track_name.clone().or_else(|| r.name.clone()))
                .or_else(|| records.first().and_then(|r| r.track_name.clone()));
            let matched_artist = best_now
                .and_then(|r| r.artist_name.clone())
                .or_else(|| records.first().and_then(|r| r.artist_name.clone()));
            let confidence = best_score.or_else(|| {
                records
                    .first()
                    .map(|r| LRCLIBMetadata::score_record(query, r, genre))
            });

            logs.push(ProviderQueryAttempt::new(
                LRCLIB_PROVIDER_ID,
                LRCLIB_DISPLAY_NAME,
                variant.kind.clone(),
                variant.display_string(),
                resp.status_code,
                records.len(),
                matched_title,
                matched_artist,
                confidence,
                outcome_label,
                latency_ms,
            ));

            if index <= 3 {
                if let Some(overall_best) = select_best(&collected, query, genre) {
                    if LRCLIBMetadata::has_word_sync(overall_best)
                        && (!detection.language.is_telugu()
                            || LRCLIBMetadata::has_telugu_script(overall_best))
                    {
                        break;
                    }
                }
            }
        }

        let saw_network_failure = any_failure && collected.is_empty();
        (collected, saw_network_failure, logs)
    }
}

/// Mirrors Swift `LRCLIBRemoteProvider` in `UniversalLyricsEngine.swift:503-529`.
pub struct LRCLIBRemoteProvider {
    pub enabled: bool,
    inner: LRCLIBLyricsProvider,
}

impl LRCLIBRemoteProvider {
    pub fn new(
        enabled: bool,
        transport: Arc<dyn HttpGetTransport>,
        rate_limiter: Arc<ProviderRateLimiter>,
    ) -> Self {
        Self {
            enabled,
            inner: LRCLIBLyricsProvider::new(transport, rate_limiter),
        }
    }
}

impl RemoteLyricsProvider for LRCLIBRemoteProvider {
    fn provider_id(&self) -> &'static str {
        LRCLIB_PROVIDER_ID
    }

    fn display_name(&self) -> &'static str {
        LRCLIB_DISPLAY_NAME
    }

    fn priority(&self) -> i32 {
        LRCLIB_PRIORITY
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
            let trace = self
                .fetch_with_trace(track, query, track.track_genre.as_deref(), cancel)
                .await;
            trace.outcome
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
            let outcome = self.inner.fetch_best(track, cancel).await;
            if outcome.instrumental {
                return ProviderTraceResult {
                    outcome: ProviderFetchOutcome::Instrumental {
                        provider_id: LRCLIB_PROVIDER_ID.to_string(),
                    },
                    attempts: outcome.attempts,
                };
            }
            if let Some(mut doc) = outcome.document {
                if doc.isrc.is_none() {
                    if let Some(isrc) = &query.isrc {
                        doc.isrc = Some(isrc.clone());
                    }
                }
                let breakdown = score_confidence(query, &doc, genre);
                let confidence = breakdown.total;
                return ProviderTraceResult {
                    outcome: ProviderFetchOutcome::Hit {
                        document: doc,
                        confidence,
                        provider_id: LRCLIB_PROVIDER_ID.to_string(),
                        breakdown,
                    },
                    attempts: outcome.attempts,
                };
            }
            if outcome.saw_network_failure {
                return ProviderTraceResult {
                    outcome: ProviderFetchOutcome::TransientError(
                        "LRCLIB network error".to_string(),
                    ),
                    attempts: outcome.attempts,
                };
            }
            ProviderTraceResult {
                outcome: ProviderFetchOutcome::NotFound,
                attempts: outcome.attempts,
            }
        })
    }

    fn search<'a>(
        &'a self,
        query: &'a LyricsSearchQuery,
        cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, Vec<LyricsSearchResult>> {
        Box::pin(async move { self.inner.search(query, cancel).await })
    }
}

/// Mirrors Swift's untrimmed empty check on instrumental records (`LRCLIBProvider.swift:448,487`).
fn is_pure_instrumental(record: &LRCLIBRecord) -> bool {
    record.instrumental == Some(true)
        && record.synced_lyrics.as_deref().is_none_or(str::is_empty)
        && record.plain_lyrics.as_deref().is_none_or(str::is_empty)
        && record.lyricsfile.as_deref().is_none_or(str::is_empty)
}

fn select_best<'a>(
    records: &'a [LRCLIBRecord],
    query: &LyricsSearchQuery,
    genre: Option<&str>,
) -> Option<&'a LRCLIBRecord> {
    records
        .iter()
        .filter(|record| {
            if !LRCLIBMetadata::is_acceptable_match(query, record, genre) {
                return false;
            }
            let has_text = record
                .lyricsfile
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
                || record
                    .synced_lyrics
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty())
                || record
                    .plain_lyrics
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty());
            has_text || record.instrumental == Some(true)
        })
        .max_by(|a, b| {
            LRCLIBMetadata::ranking_score(query, a, genre)
                .total_cmp(&LRCLIBMetadata::ranking_score(query, b, genre))
        })
}
