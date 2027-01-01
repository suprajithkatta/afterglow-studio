use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use serde::Deserialize;
use tokio::sync::{watch, Mutex as AsyncMutex};

use crate::cache::{now_apple_secs, CacheEntry, UniversalLyricsCache};
use crate::circuit_breaker::{ProviderHealthSnapshot, ProviderHealthTracker};
use crate::http::HttpRetryClient;
use crate::matcher::{normalize_isrc, score_confidence, LyricsSearchQuery};
use crate::models::{LyricDocument, LyricTiming};
use crate::rate_limiter::ProviderRateLimiter;

use super::cider::{CiderLocalProvider, CiderPostTransport};
use super::lrclib::{LRCLIBRecordConverter, LRCLIBRemoteProvider, LegacyLRCLIBCacheEntry};
use super::lyrics_ovh::LyricsOvhProvider;
use super::musicbrainz::MusicBrainzISRCEnricher;
use super::musixmatch::MusixmatchAPIProvider;
use super::{
    is_cancelled, ProviderFetchOutcome, ProviderQueryAttempt, RemoteLyricsProvider, RetrievalTrack,
    UniversalLyricsDiagnostics, UniversalLyricsResult,
};

/// Configuration for building the standard 4-provider stack + MusicBrainz enricher.
#[derive(Clone)]
pub struct ProviderStackConfig {
    pub lrclib_enabled: bool,
    pub lyrics_ovh_enabled: bool,
    pub musixmatch_api_key: String,
    pub cider_app_token: String,
    pub enrich_isrc: bool,
    pub offline_only: bool,
    pub bypass_cache: bool,
}

impl std::fmt::Debug for ProviderStackConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderStackConfig")
            .field("lrclib_enabled", &self.lrclib_enabled)
            .field("lyrics_ovh_enabled", &self.lyrics_ovh_enabled)
            .field(
                "musixmatch_configured",
                &!self.musixmatch_api_key.trim().is_empty(),
            )
            .field("cider_configured", &!self.cider_app_token.trim().is_empty())
            .field("enrich_isrc", &self.enrich_isrc)
            .field("offline_only", &self.offline_only)
            .field("bypass_cache", &self.bypass_cache)
            .finish()
    }
}

impl Default for ProviderStackConfig {
    fn default() -> Self {
        Self {
            lrclib_enabled: true,
            lyrics_ovh_enabled: true,
            musixmatch_api_key: String::new(),
            cider_app_token: String::new(),
            enrich_isrc: true,
            offline_only: false,
            bypass_cache: false,
        }
    }
}

/// Minimal structural check mirroring Swift `UniversalLyricsCache.loadIfNeeded()`
/// (`UniversalLyricsEngine.swift:317-328`) to guard legacy `lrclib_cache.json` migration.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct V3PayloadProbe {
    #[allow(dead_code)]
    entries: HashMap<String, serde_json::Value>,
    #[allow(dead_code)]
    isrc_map: HashMap<String, String>,
}

fn has_valid_v3_cache_file(path: &Path) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    serde_json::from_slice::<V3PayloadProbe>(&bytes).is_ok()
}

/// Opens a single shared `Arc<UniversalLyricsCache>` for `v3_path`, migrating legacy
/// `lrclib_cache.json` **only** when `v3_path` does not exist or cannot be decoded as valid JSON.
/// Never overwrites newer v3 entries on subsequent launches.
pub fn open_shared_cache_with_migration(
    v3_path: impl Into<PathBuf>,
    legacy_lrclib_path: impl Into<PathBuf>,
) -> Arc<UniversalLyricsCache> {
    let v3 = v3_path.into();
    let legacy = legacy_lrclib_path.into();
    let should_migrate = !has_valid_v3_cache_file(&v3);
    let cache = Arc::new(UniversalLyricsCache::with_legacy_lrclib_path(&v3, &legacy));

    if should_migrate {
        cache.migrate_legacy_entries(|key, value| {
            let entry: LegacyLRCLIBCacheEntry = serde_json::from_value(value.clone()).ok()?;
            let mut parts = key.split('|');
            let artist = parts.next().unwrap_or("");
            let title = parts.next().unwrap_or("");
            let fallback = LyricsSearchQuery::new(title, artist);
            let doc = entry
                .record
                .as_ref()
                .and_then(|rec| LRCLIBRecordConverter::to_document(rec, &fallback, None));
            Some((doc, entry.instrumental, entry.cached_at))
        });
    }

    cache
}

/// Mirrors Swift `UniversalLyricsEngine` in `UniversalLyricsEngine.swift:699-1012`.
///
/// Provider priority order (descending):
/// 1. `cider` (110)
/// 2. `lrclib` (100)
/// 3. `musixmatch` (90)
/// 4. `lyrics.ovh` (70)
///
/// MusicBrainz runs as an ISRC enricher when `resolved_isrc` is absent and online.
pub struct UniversalLyricsEngine {
    pub providers: Vec<Arc<dyn RemoteLyricsProvider>>,
    pub cache: Arc<UniversalLyricsCache>,
    pub health: Arc<ProviderHealthTracker>,
    pub musicbrainz: Option<Arc<MusicBrainzISRCEnricher>>,
    pub enrich_isrc: bool,
    pub offline_only: bool,
    pub bypass_cache: bool,
}

impl UniversalLyricsEngine {
    pub fn new(
        providers: Vec<Arc<dyn RemoteLyricsProvider>>,
        cache: Arc<UniversalLyricsCache>,
        health: Arc<ProviderHealthTracker>,
        musicbrainz: Option<Arc<MusicBrainzISRCEnricher>>,
        enrich_isrc: bool,
        offline_only: bool,
        bypass_cache: bool,
    ) -> Self {
        Self {
            providers,
            cache,
            health,
            musicbrainz,
            enrich_isrc,
            offline_only,
            bypass_cache,
        }
    }

    /// Builds the standard Afterglow provider stack reusing shared cache, HTTP client,
    /// rate limiter, and circuit breaker instances.
    pub fn with_standard_providers(
        config: &ProviderStackConfig,
        cache: Arc<UniversalLyricsCache>,
        health: Arc<ProviderHealthTracker>,
        http_client: Arc<HttpRetryClient>,
        cider_transport: Arc<dyn CiderPostTransport>,
        rate_limiter: Arc<ProviderRateLimiter>,
    ) -> Self {
        let providers: Vec<Arc<dyn RemoteLyricsProvider>> = vec![
            Arc::new(CiderLocalProvider::new(
                config.cider_app_token.clone(),
                cider_transport,
            )),
            Arc::new(LRCLIBRemoteProvider::new(
                config.lrclib_enabled,
                http_client.clone(),
                Arc::clone(&rate_limiter),
            )),
            Arc::new(MusixmatchAPIProvider::new(
                config.musixmatch_api_key.clone(),
                http_client.clone(),
            )),
            Arc::new(LyricsOvhProvider::new(
                config.lyrics_ovh_enabled,
                http_client.clone(),
                Arc::clone(&rate_limiter),
            )),
        ];
        let musicbrainz = Arc::new(MusicBrainzISRCEnricher::new(
            Arc::clone(&cache),
            http_client,
            rate_limiter,
        ));
        Self::new(
            providers,
            cache,
            health,
            Some(musicbrainz),
            if config.offline_only {
                false
            } else {
                config.enrich_isrc
            },
            config.offline_only,
            config.bypass_cache,
        )
    }

    /// Mirrors Swift `UniversalLyricsEngine.resolve(for:localCandidate:)`.
    pub async fn resolve(
        &self,
        track: &RetrievalTrack,
        local_candidate: Option<LyricDocument>,
        cancel: Option<&watch::Receiver<bool>>,
    ) -> UniversalLyricsResult {
        let mut attempted: Vec<String> = Vec::new();
        let mut notes: Vec<String> = Vec::new();
        let mut trace_attempts: Vec<ProviderQueryAttempt> = Vec::new();
        let mut cache_status = if self.bypass_cache {
            "Bypassed".to_string()
        } else {
            "Miss".to_string()
        };
        let track_id = track.to_track_identity();
        let track_identity = track.identity();
        let genre = track.track_genre.as_deref();

        // A. Local candidate scoring & word-timed short-circuit
        if let Some(local) = &local_candidate {
            attempted.push("local".to_string());
            let query = track.to_search_query();
            let score = score_confidence(&query, local, genre);
            trace_attempts.push(ProviderQueryAttempt::new(
                "local",
                "Local / Embedded",
                "Local match",
                format!("{} / {}", track.title, track.artist),
                None,
                1,
                Some(local.source_name.clone()),
                None,
                Some(score.total),
                format!("Hit ({})", timing_label(local.timing)),
                0.0,
            ));
            if local.timing == LyricTiming::Word {
                let has_isrc = local.isrc.is_some() || track.isrc.is_some();
                return UniversalLyricsResult {
                    document: Some(local.clone()),
                    instrumental: false,
                    diagnostics: UniversalLyricsDiagnostics {
                        attempted_providers: attempted,
                        winning_provider: Some("local".to_string()),
                        resolved_isrc: local.isrc.clone().or_else(|| track.isrc.clone()),
                        isrc_source: if has_isrc {
                            "MusicKit / Local"
                        } else {
                            "Unavailable"
                        }
                        .to_string(),
                        from_cache: false,
                        cache_status: "Local hit (word-synced)".to_string(),
                        confidence: Some(score.total),
                        confidence_summary: Some(score.summary()),
                        attempts: trace_attempts,
                        failure_reason: None,
                        notes: vec!["Matched local word-timed lyrics".to_string()],
                    },
                };
            }
        }

        // B. Initial ISRC resolution from track metadata and shared cache
        let mut resolved_isrc = normalize_isrc(track.isrc.as_deref());
        let mut isrc_source = if resolved_isrc.is_some() {
            "MusicKit".to_string()
        } else {
            "Unavailable".to_string()
        };
        if resolved_isrc.is_none() {
            if let Some(cached_isrc) = self.cache.lookup_isrc(&track_identity) {
                resolved_isrc = Some(cached_isrc);
                isrc_source = "Cached (MusicBrainz)".to_string();
            }
        }

        // C. Filter enabled providers and sort by descending priority (stable sort preserves order)
        let mut ordered: Vec<&Arc<dyn RemoteLyricsProvider>> =
            self.providers.iter().filter(|p| p.is_enabled()).collect();
        ordered.sort_by(|a, b| b.priority().cmp(&a.priority()));

        // D. Pre-loop word-synchronized cache scan (before MusicBrainz)
        if !self.bypass_cache {
            for provider in &ordered {
                let identity_key =
                    UniversalLyricsCache::cache_key(provider.provider_id(), &track_id, None);
                let isrc_key = resolved_isrc
                    .as_deref()
                    .map(|isrc| format!("{}|isrc:{isrc}", provider.provider_id()));
                let mut cached = isrc_key
                    .as_deref()
                    .and_then(|key| self.cache.lookup(key, now_apple_secs()));
                if cached.is_none() {
                    cached = self.cache.lookup(&identity_key, now_apple_secs());
                }
                if let Some(entry) = cached {
                    if let Some(doc) = entry.document {
                        if doc.timing == LyricTiming::Word {
                            attempted.push(provider.provider_id().to_string());
                            if should_replace(local_candidate.as_ref(), &doc) {
                                trace_attempts.push(ProviderQueryAttempt::new(
                                    provider.provider_id(),
                                    provider.display_name(),
                                    "Cache",
                                    resolved_isrc
                                        .clone()
                                        .unwrap_or_else(|| track_identity.clone()),
                                    None,
                                    1,
                                    Some(doc.title.clone()),
                                    Some(doc.artist.clone()),
                                    Some(entry.confidence),
                                    "Cache hit (word)",
                                    0.0,
                                ));
                                notes.push("Cache hit".to_string());
                                return UniversalLyricsResult {
                                    document: Some(doc),
                                    instrumental: false,
                                    diagnostics: UniversalLyricsDiagnostics {
                                        attempted_providers: attempted,
                                        winning_provider: Some(provider.provider_id().to_string()),
                                        resolved_isrc: entry.resolved_isrc.or(resolved_isrc),
                                        isrc_source,
                                        from_cache: true,
                                        cache_status: format!(
                                            "Hit ({}, word-synced)",
                                            provider.display_name()
                                        ),
                                        confidence: Some(entry.confidence),
                                        confidence_summary: Some(format!(
                                            "Cached · {}",
                                            provider.display_name()
                                        )),
                                        attempts: trace_attempts,
                                        failure_reason: None,
                                        notes,
                                    },
                                };
                            }
                        }
                    }
                }
            }
        }

        // E. MusicBrainz ISRC enrichment when ISRC is absent and online
        if resolved_isrc.is_none()
            && self.enrich_isrc
            && !self.offline_only
            && !is_cancelled(cancel)
        {
            if let Some(mb) = &self.musicbrainz {
                let mb_res = mb.resolve_isrc_with_trace(track, cancel).await;
                if let Some(attempt) = mb_res.attempt {
                    trace_attempts.push(attempt);
                }
                if !is_cancelled(cancel) {
                    if let Some(mb_isrc) = mb_res.isrc {
                        notes.push(format!("Resolved ISRC {mb_isrc}"));
                        resolved_isrc = Some(mb_isrc);
                        isrc_source = "MusicBrainz".to_string();
                    }
                }
            }
        }

        let query = LyricsSearchQuery {
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            duration: (track.duration > 0.0).then_some(track.duration),
            isrc: resolved_isrc.clone(),
        };

        let mut best_doc = local_candidate;
        let mut best_provider: Option<String> = best_doc.as_ref().map(|_| "local".to_string());
        let initial_score = best_doc
            .as_ref()
            .map(|doc| score_confidence(&query, doc, genre));
        let mut best_confidence = initial_score.as_ref().map(|s| s.total);
        let mut best_summary = initial_score.map(|s| s.summary());
        let mut won_from_cache = false;
        let mut saw_negative_cache = false;
        let mut saw_transient_error: Option<String> = None;

        // F–M. Main provider loop
        for provider in &ordered {
            if is_cancelled(cancel) {
                break;
            }
            if let Some(current) = &best_doc {
                if current.timing != LyricTiming::Plain && !provider.supports_synchronized_lyrics()
                {
                    notes.push(format!(
                        "{}: skipped (synced lyrics already found)",
                        provider.display_name()
                    ));
                    continue;
                }
            }

            attempted.push(provider.provider_id().to_string());
            let identity_key =
                UniversalLyricsCache::cache_key(provider.provider_id(), &track_id, None);
            let primary_key = UniversalLyricsCache::cache_key(
                provider.provider_id(),
                &track_id,
                resolved_isrc.as_deref(),
            );

            // G. Provider-specific cache lookup (primary key -> identity fallback)
            if !self.bypass_cache {
                let mut cached = self.cache.lookup(&primary_key, now_apple_secs());
                if cached.is_none() && primary_key != identity_key {
                    cached = self.cache.lookup(&identity_key, now_apple_secs());
                }
                if let Some(entry) = cached {
                    if entry.instrumental && best_doc.is_none() {
                        notes.push("Cache hit (instrumental)".to_string());
                        return UniversalLyricsResult {
                            document: None,
                            instrumental: true,
                            diagnostics: UniversalLyricsDiagnostics {
                                attempted_providers: attempted,
                                winning_provider: Some(provider.provider_id().to_string()),
                                resolved_isrc,
                                isrc_source,
                                from_cache: true,
                                cache_status: "Hit (instrumental)".to_string(),
                                confidence: Some(1.0),
                                confidence_summary: Some("Instrumental".to_string()),
                                attempts: trace_attempts,
                                failure_reason: Some("Track marked instrumental".to_string()),
                                notes,
                            },
                        };
                    }
                    if let Some(doc) = entry.document {
                        let t_label = timing_label(doc.timing);
                        cache_status = format!("Hit ({}, {t_label})", provider.display_name());
                        trace_attempts.push(ProviderQueryAttempt::new(
                            provider.provider_id(),
                            provider.display_name(),
                            "Cache",
                            resolved_isrc
                                .clone()
                                .unwrap_or_else(|| track_identity.clone()),
                            None,
                            1,
                            Some(doc.title.clone()),
                            Some(doc.artist.clone()),
                            Some(entry.confidence),
                            format!("Cache hit ({t_label})"),
                            0.0,
                        ));
                        if should_replace(best_doc.as_ref(), &doc) {
                            best_doc = Some(doc);
                            best_provider = Some(provider.provider_id().to_string());
                            best_confidence = Some(entry.confidence);
                            best_summary = Some(format!("Cached · {}", provider.display_name()));
                            won_from_cache = true;
                        }
                        if best_doc
                            .as_ref()
                            .is_some_and(|d| d.timing == LyricTiming::Word)
                        {
                            break;
                        }
                        continue;
                    }
                    saw_negative_cache = true;
                    cache_status = format!("Negative cache hit ({})", provider.display_name());
                    trace_attempts.push(ProviderQueryAttempt::new(
                        provider.provider_id(),
                        provider.display_name(),
                        "Negative cache",
                        track_identity.clone(),
                        None,
                        0,
                        None,
                        None,
                        None,
                        "Cached miss (1h TTL)",
                        0.0,
                    ));
                    continue;
                }
            }

            // H. Offline handling
            if self.offline_only {
                continue;
            }

            // I. Circuit breaker check
            if self.health.should_skip(provider.provider_id()) {
                notes.push(format!(
                    "{}: temporarily paused after failures",
                    provider.display_name()
                ));
                trace_attempts.push(ProviderQueryAttempt::new(
                    provider.provider_id(),
                    provider.display_name(),
                    "Circuit breaker",
                    "-",
                    None,
                    0,
                    None,
                    None,
                    None,
                    "Cooldown active",
                    0.0,
                ));
                continue;
            }

            // J. Provider execution
            let started_at = Instant::now();
            let trace_result = provider
                .fetch_with_trace(track, &query, genre, cancel)
                .await;
            let latency_ms = started_at.elapsed().as_secs_f64() * 1000.0;
            trace_attempts.extend(trace_result.attempts);

            // Guard cancellation immediately after provider returns: never record health failure
            // or write positive/negative cache entries on a cancelled lookup.
            if is_cancelled(cancel) {
                break;
            }

            // K–M. Result evaluation, health tracking, and dual-key cache writes
            match trace_result.outcome {
                ProviderFetchOutcome::Hit {
                    document,
                    confidence,
                    provider_id,
                    breakdown,
                } => {
                    self.health
                        .record_success(&provider_id, provider.display_name(), latency_ms);
                    let entry = CacheEntry {
                        document: Some(document.clone()),
                        instrumental: false,
                        provider_id: provider_id.clone(),
                        confidence,
                        cached_at: now_apple_secs(),
                        resolved_isrc: resolved_isrc.clone(),
                    };
                    self.store_dual_key(&primary_key, &identity_key, entry);
                    if should_replace(best_doc.as_ref(), &document) {
                        best_doc = Some(document);
                        best_provider = Some(provider_id);
                        best_confidence = Some(confidence);
                        best_summary = Some(breakdown.summary());
                        won_from_cache = false;
                    }
                    if best_doc
                        .as_ref()
                        .is_some_and(|d| d.timing == LyricTiming::Word)
                    {
                        return UniversalLyricsResult {
                            document: best_doc,
                            instrumental: false,
                            diagnostics: UniversalLyricsDiagnostics {
                                attempted_providers: attempted,
                                winning_provider: best_provider,
                                resolved_isrc,
                                isrc_source,
                                from_cache: won_from_cache,
                                cache_status,
                                confidence: best_confidence,
                                confidence_summary: best_summary,
                                attempts: trace_attempts,
                                failure_reason: None,
                                notes,
                            },
                        };
                    }
                }
                ProviderFetchOutcome::Instrumental { provider_id } => {
                    self.health
                        .record_success(&provider_id, provider.display_name(), latency_ms);
                    let entry = CacheEntry {
                        document: None,
                        instrumental: true,
                        provider_id: provider_id.clone(),
                        confidence: 1.0,
                        cached_at: now_apple_secs(),
                        resolved_isrc: resolved_isrc.clone(),
                    };
                    self.store_dual_key(&primary_key, &identity_key, entry);
                    if best_doc.is_none() {
                        return UniversalLyricsResult {
                            document: None,
                            instrumental: true,
                            diagnostics: UniversalLyricsDiagnostics {
                                attempted_providers: attempted,
                                winning_provider: Some(provider_id),
                                resolved_isrc,
                                isrc_source,
                                from_cache: false,
                                cache_status,
                                confidence: Some(1.0),
                                confidence_summary: Some("Instrumental".to_string()),
                                attempts: trace_attempts,
                                failure_reason: Some("Track marked instrumental".to_string()),
                                notes,
                            },
                        };
                    }
                }
                ProviderFetchOutcome::NotFound => {
                    self.health.record_success(
                        provider.provider_id(),
                        provider.display_name(),
                        latency_ms,
                    );
                    let entry = CacheEntry {
                        document: None,
                        instrumental: false,
                        provider_id: provider.provider_id().to_string(),
                        confidence: 0.0,
                        cached_at: now_apple_secs(),
                        resolved_isrc: resolved_isrc.clone(),
                    };
                    self.store_dual_key(&primary_key, &identity_key, entry);
                    notes.push(format!("{}: not found", provider.display_name()));
                }
                ProviderFetchOutcome::TransientError(message) => {
                    saw_transient_error = Some(message.clone());
                    self.health.record_failure(
                        provider.provider_id(),
                        provider.display_name(),
                        latency_ms,
                        true,
                    );
                    notes.push(format!("{}: {message}", provider.display_name()));
                }
            }
        }

        // N. Final failure reason precedence (matches Swift UniversalLyricsEngine.swift:966-978)
        let failure_reason = if let Some(doc) = &best_doc {
            if doc.timing == LyricTiming::Plain {
                Some(
                    "No synchronized timestamps available (displaying unsynchronized lyrics)"
                        .to_string(),
                )
            } else {
                None
            }
        } else if self.offline_only {
            Some("Offline-only mode enabled and no cached lyrics found".to_string())
        } else if let Some(err) = saw_transient_error {
            Some(format!("Provider error: {err}"))
        } else if saw_negative_cache {
            Some(
                "Previously returned no match (cached miss; click Clear Cache & Retry to re-query)"
                    .to_string(),
            )
        } else if ordered.is_empty() {
            Some("No remote lyrics providers enabled".to_string())
        } else {
            Some(format!(
                "No matching lyrics found across {}",
                attempted.join(", ")
            ))
        };

        UniversalLyricsResult {
            document: best_doc,
            instrumental: false,
            diagnostics: UniversalLyricsDiagnostics {
                attempted_providers: attempted,
                winning_provider: best_provider,
                resolved_isrc,
                isrc_source,
                from_cache: won_from_cache,
                cache_status,
                confidence: best_confidence,
                confidence_summary: best_summary,
                attempts: trace_attempts,
                failure_reason,
                notes,
            },
        }
    }

    fn store_dual_key(&self, primary_key: &str, identity_key: &str, entry: CacheEntry) {
        self.cache.store(primary_key, entry.clone());
        if primary_key != identity_key {
            self.cache.store(identity_key, entry);
        }
    }
}

/// Thread-safe equivalent of Swift `actor LyricsManager` (`LyricsManager.swift:556-586`).
/// Deduplicates concurrent in-flight lookups with the same key unless `bypass_cache` is true.
pub struct LyricsManager {
    cache: Arc<UniversalLyricsCache>,
    health: Arc<ProviderHealthTracker>,
    musicbrainz: Option<Arc<MusicBrainzISRCEnricher>>,
    in_flight: AsyncMutex<HashMap<String, watch::Receiver<Option<UniversalLyricsResult>>>>,
}

impl LyricsManager {
    pub fn new(
        cache: Arc<UniversalLyricsCache>,
        health: Arc<ProviderHealthTracker>,
        musicbrainz: Option<Arc<MusicBrainzISRCEnricher>>,
    ) -> Self {
        Self {
            cache,
            health,
            musicbrainz,
            in_flight: AsyncMutex::new(HashMap::new()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn resolve(
        &self,
        track: &RetrievalTrack,
        local_candidate: Option<LyricDocument>,
        providers: Vec<Arc<dyn RemoteLyricsProvider>>,
        enrich_isrc: bool,
        offline_only: bool,
        bypass_cache: bool,
        cancel: Option<&watch::Receiver<bool>>,
    ) -> UniversalLyricsResult {
        let local_tag = local_candidate
            .as_ref()
            .map(|d| timing_label(d.timing))
            .unwrap_or("none");
        let key = format!(
            "{}|{}|{}|{}|{}|{}",
            track.identity(),
            track.isrc.as_deref().unwrap_or(""),
            track.duration.round() as i64,
            local_tag,
            offline_only,
            bypass_cache
        );

        let tx = if !bypass_cache {
            let mut map = self.in_flight.lock().await;
            if let Some(mut existing_rx) = map.get(&key).cloned() {
                drop(map);
                loop {
                    if let Some(res) = existing_rx.borrow().clone() {
                        return res;
                    }
                    if existing_rx.changed().await.is_err() {
                        break;
                    }
                }
                // Leader dropped without sending (e.g. cancelled externally); fall through.
                let (new_tx, new_rx) = watch::channel(None);
                self.in_flight.lock().await.insert(key.clone(), new_rx);
                Some(new_tx)
            } else {
                let (new_tx, new_rx) = watch::channel(None);
                map.insert(key.clone(), new_rx);
                Some(new_tx)
            }
        } else {
            None
        };

        let engine = UniversalLyricsEngine::new(
            providers,
            Arc::clone(&self.cache),
            Arc::clone(&self.health),
            self.musicbrainz.clone(),
            if offline_only { false } else { enrich_isrc },
            offline_only,
            bypass_cache,
        );
        let result = engine.resolve(track, local_candidate, cancel).await;

        if let Some(tx) = tx {
            self.in_flight.lock().await.remove(&key);
            let _ = tx.send(Some(result.clone()));
        }
        result
    }

    pub fn health_snapshot(
        &self,
        providers: &[Arc<dyn RemoteLyricsProvider>],
    ) -> Vec<ProviderHealthSnapshot> {
        let specs: Vec<(&str, &str, bool)> = providers
            .iter()
            .map(|p| (p.provider_id(), p.display_name(), p.is_enabled()))
            .collect();
        self.health.snapshot(&specs)
    }
}

fn should_replace(current: Option<&LyricDocument>, candidate: &LyricDocument) -> bool {
    match current {
        Some(existing) => timing_rank(candidate.timing) > timing_rank(existing.timing),
        None => true,
    }
}

const fn timing_rank(timing: LyricTiming) -> u8 {
    match timing {
        LyricTiming::Word => 3,
        LyricTiming::Line => 2,
        LyricTiming::Plain => 1,
    }
}

const fn timing_label(timing: LyricTiming) -> &'static str {
    match timing {
        LyricTiming::Word => "word",
        LyricTiming::Line => "line",
        LyricTiming::Plain => "plain",
    }
}

#[cfg(test)]
mod credential_debug_security_tests {
    use super::*;

    #[test]
    fn debug_reports_configuration_not_credential_values() {
        let config = ProviderStackConfig {
            musixmatch_api_key: "synthetic-key".into(),
            cider_app_token: "synthetic-token".into(),
            ..Default::default()
        };
        let debug = format!("{config:?}");
        assert!(!debug.contains("synthetic-key"));
        assert!(!debug.contains("synthetic-token"));
        assert!(debug.contains("musixmatch_configured: true"));
        assert!(debug.contains("cider_configured: true"));
    }
}
