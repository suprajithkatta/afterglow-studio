use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use afterglow_core::cache::{now_apple_secs, CacheEntry, UniversalLyricsCache};
use afterglow_core::circuit_breaker::ProviderHealthTracker;
use afterglow_core::http::{HttpResponse, HttpRetryClient, RetryConfig};
use afterglow_core::matcher::{score_confidence, LyricsSearchQuery, LyricsSearchResult};
use afterglow_core::models::{LyricDocument, LyricLine, LyricTiming, LyricWord, PlayerChoice};
use afterglow_core::providers::cider::{CiderLocalProvider, CiderPostResponse, CiderPostTransport};
use afterglow_core::providers::engine::{
    open_shared_cache_with_migration, LyricsManager, ProviderStackConfig, UniversalLyricsEngine,
};
use afterglow_core::providers::lrclib::LRCLIBRemoteProvider;
use afterglow_core::providers::lyrics_ovh::LyricsOvhProvider;
use afterglow_core::providers::musicbrainz::MusicBrainzISRCEnricher;
use afterglow_core::providers::musixmatch::MusixmatchAPIProvider;
use afterglow_core::providers::{
    BoxFuture, HttpGetTransport, ProviderFetchOutcome, RemoteLyricsProvider, RetrievalTrack,
};
use afterglow_core::rate_limiter::ProviderRateLimiter;
use tokio::sync::watch;
use uuid::Uuid;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("afterglow_eng_{tag}_{}", Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn make_doc(title: &str, artist: &str, source: &str, timing: LyricTiming) -> LyricDocument {
    let words = if timing == LyricTiming::Word {
        vec![LyricWord {
            id: Uuid::new_v4(),
            text: "hi".into(),
            start: 1.0,
            end: Some(2.0),
        }]
    } else {
        Vec::new()
    };
    LyricDocument {
        id: Uuid::new_v4(),
        title: title.into(),
        artist: artist.into(),
        source_name: source.into(),
        lines: vec![LyricLine {
            id: Uuid::new_v4(),
            start: 1.0,
            text: "hi".into(),
            words,
        }],
        timing,
        album: None,
        duration: Some(180.0),
        track_identifier: None,
        isrc: None,
    }
}

fn sample_track(title: &str, artist: &str, isrc: Option<&str>) -> RetrievalTrack {
    RetrievalTrack {
        player: PlayerChoice::Spotify,
        title: title.into(),
        artist: artist.into(),
        album: String::new(),
        duration: 180.0,
        track_identifier: None,
        isrc: isrc.map(str::to_string),
        track_genre: None,
    }
}

struct MockProvider {
    id: &'static str,
    name: &'static str,
    priority: i32,
    synced: bool,
    enabled: bool,
    outcome: Mutex<Option<ProviderFetchOutcome>>,
    fallback: ProviderFetchOutcome,
    calls: AtomicUsize,
    cancel_on_call: Option<watch::Sender<bool>>,
}

impl MockProvider {
    fn new(
        id: &'static str,
        name: &'static str,
        priority: i32,
        synced: bool,
        enabled: bool,
        outcome: ProviderFetchOutcome,
    ) -> Arc<Self> {
        Arc::new(Self {
            id,
            name,
            priority,
            synced,
            enabled,
            outcome: Mutex::new(Some(outcome)),
            fallback: ProviderFetchOutcome::NotFound,
            calls: AtomicUsize::new(0),
            cancel_on_call: None,
        })
    }

    fn with_cancel_trigger(
        id: &'static str,
        name: &'static str,
        priority: i32,
        outcome: ProviderFetchOutcome,
        tx: watch::Sender<bool>,
    ) -> Arc<Self> {
        Arc::new(Self {
            id,
            name,
            priority,
            synced: true,
            enabled: true,
            outcome: Mutex::new(Some(outcome)),
            fallback: ProviderFetchOutcome::NotFound,
            calls: AtomicUsize::new(0),
            cancel_on_call: Some(tx),
        })
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl RemoteLyricsProvider for MockProvider {
    fn provider_id(&self) -> &'static str {
        self.id
    }

    fn display_name(&self) -> &'static str {
        self.name
    }

    fn priority(&self) -> i32 {
        self.priority
    }

    fn supports_synchronized_lyrics(&self) -> bool {
        self.synced
    }

    fn is_enabled(&self) -> bool {
        self.enabled
    }

    fn fetch<'a>(
        &'a self,
        _track: &'a RetrievalTrack,
        _query: &'a LyricsSearchQuery,
        _cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, ProviderFetchOutcome> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if let Some(tx) = &self.cancel_on_call {
            let _ = tx.send(true);
        }
        let outcome = self
            .outcome
            .lock()
            .unwrap()
            .take()
            .unwrap_or_else(|| self.fallback.clone());
        Box::pin(async move { outcome })
    }

    fn search<'a>(
        &'a self,
        _query: &'a LyricsSearchQuery,
        _cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, Vec<LyricsSearchResult>> {
        Box::pin(async { Vec::new() })
    }
}

struct MockGet {
    requests: Mutex<Vec<String>>,
    responses: Mutex<VecDeque<HttpResponse>>,
    fallback: HttpResponse,
}

impl MockGet {
    fn new(responses: Vec<HttpResponse>, fallback: HttpResponse) -> Arc<Self> {
        Arc::new(Self {
            requests: Mutex::new(Vec::new()),
            responses: Mutex::new(VecDeque::from(responses)),
            fallback,
        })
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

impl HttpGetTransport for MockGet {
    fn get<'a>(
        &'a self,
        url: &'a str,
        _user_agent: &'a str,
        _config: &'a RetryConfig,
        _cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, HttpResponse> {
        self.requests.lock().unwrap().push(url.to_string());
        let resp = self
            .responses
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| self.fallback.clone());
        Box::pin(async move { resp })
    }
}

struct NoopCider;

impl CiderPostTransport for NoopCider {
    fn post_json<'a>(
        &'a self,
        _url: &'a str,
        _app_token: &'a str,
        _json_body: &'a str,
        _timeout: Duration,
        _cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, CiderPostResponse> {
        Box::pin(async {
            CiderPostResponse {
                status_code: None,
                body: None,
            }
        })
    }
}

fn hit_outcome(
    provider_id: &str,
    doc: LyricDocument,
    track: &RetrievalTrack,
) -> ProviderFetchOutcome {
    let breakdown = score_confidence(&track.to_search_query(), &doc, track.track_genre.as_deref());
    let confidence = breakdown.total;
    ProviderFetchOutcome::Hit {
        document: doc,
        confidence,
        provider_id: provider_id.to_string(),
        breakdown,
    }
}

#[tokio::test]
async fn engine_preserves_standard_priority_order_skips_disabled_and_upgrades_timing() {
    let dir = temp_dir("order");
    let cache = Arc::new(UniversalLyricsCache::new(dir.join("lyrics_cache_v2.json")));
    let health = Arc::new(ProviderHealthTracker::new());

    // Confirm standard stack constructs providers in exact Swift priority order (110 -> 100 -> 90 -> 70)
    let std_engine = UniversalLyricsEngine::with_standard_providers(
        &ProviderStackConfig {
            cider_app_token: "tok".into(),
            musixmatch_api_key: "key".into(),
            ..ProviderStackConfig::default()
        },
        Arc::clone(&cache),
        Arc::clone(&health),
        Arc::new(HttpRetryClient::new().unwrap()),
        Arc::new(NoopCider),
        Arc::new(ProviderRateLimiter::new()),
    );
    let ids_priorities: Vec<(&str, i32)> = std_engine
        .providers
        .iter()
        .map(|p| (p.provider_id(), p.priority()))
        .collect();
    assert_eq!(
        ids_priorities,
        vec![
            ("cider", 110),
            ("lrclib", 100),
            ("musixmatch", 90),
            ("lyrics.ovh", 70),
        ]
    );

    // Ports Swift TestMain.swift:260-273: transient failure fallback + line -> word upgrade
    let track = sample_track("Fallback Song", "Demo Artist", Some("TEST-ISRC-999"));
    let local_line = make_doc(
        "Fallback Song",
        "Demo Artist",
        "local.lrc",
        LyricTiming::Line,
    );
    let word_doc = make_doc(
        "Fallback Song",
        "Demo Artist",
        "mock-word",
        LyricTiming::Word,
    );
    let p_disabled = MockProvider::new(
        "disabled",
        "Disabled",
        200,
        true,
        false,
        ProviderFetchOutcome::NotFound,
    );
    let p_fail = MockProvider::new(
        "mock-fail",
        "Mock Fail",
        120,
        true,
        true,
        ProviderFetchOutcome::TransientError("simulated 503".into()),
    );
    let p_word = MockProvider::new(
        "mock-word",
        "Mock Word",
        100,
        true,
        true,
        hit_outcome("mock-word", word_doc, &track),
    );
    let p_unsynced = MockProvider::new(
        "musixmatch",
        "Musixmatch API",
        90,
        false,
        true,
        ProviderFetchOutcome::NotFound,
    );
    let p_low = MockProvider::new(
        "lyrics.ovh",
        "Lyrics.ovh",
        70,
        false,
        true,
        ProviderFetchOutcome::NotFound,
    );

    let engine = UniversalLyricsEngine::new(
        vec![
            p_low.clone(),
            p_unsynced.clone(),
            p_word.clone(),
            p_fail.clone(),
            p_disabled.clone(),
        ],
        Arc::clone(&cache),
        Arc::clone(&health),
        None,
        false,
        false,
        false,
    );
    let res = engine.resolve(&track, Some(local_line), None).await;
    assert_eq!(
        res.document.as_ref().map(|d| d.timing),
        Some(LyricTiming::Word)
    );
    assert_eq!(
        res.diagnostics.attempted_providers,
        vec!["local", "mock-fail", "mock-word"]
    );
    assert_eq!(
        res.diagnostics.winning_provider.as_deref(),
        Some("mock-word")
    );
    assert_eq!(p_disabled.calls(), 0);
    assert_eq!(p_unsynced.calls(), 0);
    assert_eq!(p_low.calls(), 0);

    // Local word-timed short-circuits immediately with zero provider calls
    let local_word = make_doc(
        "Fallback Song",
        "Demo Artist",
        "local.ttml",
        LyricTiming::Word,
    );
    let local_res = engine.resolve(&track, Some(local_word), None).await;
    assert_eq!(
        local_res.diagnostics.winning_provider.as_deref(),
        Some("local")
    );
    assert_eq!(
        local_res.diagnostics.cache_status,
        "Local hit (word-synced)"
    );
    assert_eq!(p_fail.calls(), 1); // unchanged

    // Unsynced provider skipped when line-synced local candidate is already present
    let only_unsynced = UniversalLyricsEngine::new(
        vec![p_unsynced.clone()],
        cache,
        health,
        None,
        false,
        false,
        false,
    );
    let line_only = make_doc("Song", "Artist", "local.lrc", LyricTiming::Line);
    let skip_res = only_unsynced
        .resolve(&sample_track("Song", "Artist", None), Some(line_only), None)
        .await;
    assert_eq!(
        skip_res.diagnostics.winning_provider.as_deref(),
        Some("local")
    );
    assert!(skip_res
        .diagnostics
        .notes
        .iter()
        .any(|n| n.contains("skipped (synced lyrics already found)")));
    assert_eq!(p_unsynced.calls(), 0);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn engine_handles_isrc_enrichment_pre_loop_word_cache_and_offline_mode() {
    let dir = temp_dir("isrc_cache");
    let cache = Arc::new(UniversalLyricsCache::new(dir.join("lyrics_cache_v2.json")));
    let health = Arc::new(ProviderHealthTracker::new());

    let mb_json = serde_json::json!({
        "recordings": [{ "length": 180000.0, "isrcs": ["USMB00000001"] }]
    })
    .to_string();
    let mb_get = MockGet::new(
        vec![HttpResponse {
            data: Some(mb_json.into_bytes()),
            status_code: Some(200),
            failed_network: false,
            retry_after: None,
        }],
        HttpResponse {
            data: None,
            status_code: Some(404),
            failed_network: false,
            retry_after: None,
        },
    );
    let mb = Arc::new(MusicBrainzISRCEnricher::new(
        Arc::clone(&cache),
        mb_get.clone(),
        Arc::new(ProviderRateLimiter::new()),
    ));

    let track = sample_track("Enriched Track", "Demo Artist", None);
    let line_doc = make_doc("Enriched Track", "Demo Artist", "lrclib", LyricTiming::Line);
    let p_line = MockProvider::new(
        "lrclib",
        "LRCLIB",
        100,
        true,
        true,
        hit_outcome("lrclib", line_doc, &track),
    );
    let engine = UniversalLyricsEngine::new(
        vec![p_line.clone()],
        Arc::clone(&cache),
        Arc::clone(&health),
        Some(Arc::clone(&mb)),
        true,
        false,
        false,
    );

    // 1. MusicBrainz runs when ISRC absent & online, and dual-key cache stores both ISRC & identity keys
    let res = engine.resolve(&track, None, None).await;
    assert_eq!(
        res.diagnostics.resolved_isrc.as_deref(),
        Some("USMB00000001")
    );
    assert_eq!(res.diagnostics.isrc_source, "MusicBrainz");
    assert_eq!(mb_get.requests().len(), 1);
    assert!(cache
        .lookup("lrclib|isrc:USMB00000001", now_apple_secs())
        .is_some());
    let id_key = UniversalLyricsCache::cache_key("lrclib", &track.to_track_identity(), None);
    assert!(cache.lookup(&id_key, now_apple_secs()).is_some());

    // 2. Offline mode serves cached hit without calling providers or MusicBrainz
    let offline_engine = UniversalLyricsEngine::new(
        vec![p_line.clone()],
        Arc::clone(&cache),
        Arc::clone(&health),
        Some(Arc::clone(&mb)),
        true,
        true,
        false,
    );
    let off_res = offline_engine.resolve(&track, None, None).await;
    assert!(off_res.diagnostics.from_cache);
    assert_eq!(off_res.diagnostics.isrc_source, "Cached (MusicBrainz)");
    assert_eq!(p_line.calls(), 1);
    assert_eq!(mb_get.requests().len(), 1);

    // 3. Offline miss returns exact Swift failure reason and skips MusicBrainz
    let uncached = sample_track("Uncached Song", "Nobody", None);
    let off_miss = offline_engine.resolve(&uncached, None, None).await;
    assert!(off_miss.document.is_none());
    assert_eq!(
        off_miss.diagnostics.failure_reason.as_deref(),
        Some("Offline-only mode enabled and no cached lyrics found")
    );
    assert_eq!(mb_get.requests().len(), 1);

    // 4. Pre-loop word-sync cache hit short-circuits BEFORE MusicBrainz
    let word_track = sample_track("Word Cached", "Demo Artist", None);
    let word_doc = make_doc("Word Cached", "Demo Artist", "cider", LyricTiming::Word);
    let w_key = UniversalLyricsCache::cache_key("cider", &word_track.to_track_identity(), None);
    cache.store(
        &w_key,
        CacheEntry {
            document: Some(word_doc),
            instrumental: false,
            provider_id: "cider".into(),
            confidence: 0.96,
            cached_at: now_apple_secs(),
            resolved_isrc: None,
        },
    );
    let p_cider = MockProvider::new(
        "cider",
        "Cider Local API",
        110,
        true,
        true,
        ProviderFetchOutcome::NotFound,
    );
    let word_engine = UniversalLyricsEngine::new(
        vec![p_cider.clone()],
        cache,
        health,
        Some(mb),
        true,
        false,
        false,
    );
    let w_res = word_engine.resolve(&word_track, None, None).await;
    assert!(w_res.diagnostics.from_cache);
    assert_eq!(
        w_res.diagnostics.cache_status,
        "Hit (Cider Local API, word-synced)"
    );
    assert_eq!(p_cider.calls(), 0);
    assert_eq!(mb_get.requests().len(), 1); // MusicBrainz NOT called!

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn engine_circuit_breaker_negative_cache_instrumental_and_cancellation() {
    let dir = temp_dir("cb_cancel");
    let cache = Arc::new(UniversalLyricsCache::new(dir.join("lyrics_cache_v2.json")));
    let health = Arc::new(ProviderHealthTracker::new());

    // 1. NotFound counts as success for health and writes negative cache; TransientError does NOT negative-cache
    let t_nf = sample_track("Missing", "Artist", None);
    let p_nf = MockProvider::new(
        "lrclib",
        "LRCLIB",
        100,
        true,
        true,
        ProviderFetchOutcome::NotFound,
    );
    let e_nf = UniversalLyricsEngine::new(
        vec![p_nf.clone()],
        Arc::clone(&cache),
        Arc::clone(&health),
        None,
        false,
        false,
        false,
    );
    let r1 = e_nf.resolve(&t_nf, None, None).await;
    assert!(r1.document.is_none());
    assert!(!health.should_skip("lrclib"));
    let r2 = e_nf.resolve(&t_nf, None, None).await;
    assert_eq!(r2.diagnostics.cache_status, "Negative cache hit (LRCLIB)");
    assert_eq!(
        r2.diagnostics.failure_reason.as_deref(),
        Some("Previously returned no match (cached miss; click Clear Cache & Retry to re-query)")
    );
    assert_eq!(p_nf.calls(), 1);

    // 2. Three consecutive transient failures open breaker; open breaker logs "Cooldown active"; recovery after 45s
    let now = now_apple_secs();
    for i in 0..3 {
        let t = sample_track(&format!("Fail {i}"), "Artist", None);
        let p = MockProvider::new(
            "flaky",
            "Flaky",
            100,
            true,
            true,
            ProviderFetchOutcome::TransientError("boom".into()),
        );
        let e = UniversalLyricsEngine::new(
            vec![p.clone()],
            Arc::clone(&cache),
            Arc::clone(&health),
            None,
            false,
            false,
            false,
        );
        let res = e.resolve(&t, None, None).await;
        assert_eq!(
            res.diagnostics.failure_reason.as_deref(),
            Some("Provider error: boom")
        );
        let key = UniversalLyricsCache::cache_key("flaky", &t.to_track_identity(), None);
        assert!(cache.lookup(&key, now).is_none());
    }
    assert!(health.should_skip("flaky"));

    let p_skipped = MockProvider::new(
        "flaky",
        "Flaky",
        100,
        true,
        true,
        ProviderFetchOutcome::NotFound,
    );
    let e_skipped = UniversalLyricsEngine::new(
        vec![p_skipped.clone()],
        Arc::clone(&cache),
        Arc::clone(&health),
        None,
        false,
        false,
        false,
    );
    let skip_res = e_skipped
        .resolve(&sample_track("While Open", "Artist", None), None, None)
        .await;
    assert_eq!(p_skipped.calls(), 0);
    assert!(skip_res
        .diagnostics
        .attempts
        .iter()
        .any(|a| a.query_kind == "Circuit breaker" && a.outcome == "Cooldown active"));

    // Cooldown expired (> 45s ago) recovers directly to closed
    let h2 = Arc::new(ProviderHealthTracker::new());
    let past = now_apple_secs() - 46.0;
    h2.record_failure_at("recover", "Recover", 10.0, true, past);
    h2.record_failure_at("recover", "Recover", 10.0, true, past);
    h2.record_failure_at("recover", "Recover", 10.0, true, past);
    let p_rec = MockProvider::new(
        "recover",
        "Recover",
        100,
        true,
        true,
        ProviderFetchOutcome::NotFound,
    );
    let e_rec = UniversalLyricsEngine::new(
        vec![p_rec.clone()],
        Arc::clone(&cache),
        h2,
        None,
        false,
        false,
        false,
    );
    let _ = e_rec
        .resolve(&sample_track("Recovered", "Artist", None), None, None)
        .await;
    assert_eq!(p_rec.calls(), 1);

    // 3. Instrumental short-circuits when best_doc is None and caches instrumental hit
    let t_inst = sample_track("Pure Inst", "Artist", None);
    let p_inst = MockProvider::new(
        "lrclib",
        "LRCLIB",
        100,
        true,
        true,
        ProviderFetchOutcome::Instrumental {
            provider_id: "lrclib".into(),
        },
    );
    let e_inst = UniversalLyricsEngine::new(
        vec![p_inst.clone()],
        Arc::clone(&cache),
        Arc::clone(&health),
        None,
        false,
        false,
        false,
    );
    let i_res = e_inst.resolve(&t_inst, None, None).await;
    assert!(i_res.instrumental);
    assert!(!i_res.diagnostics.from_cache);
    let i_cached = e_inst.resolve(&t_inst, None, None).await;
    assert!(i_cached.instrumental);
    assert!(i_cached.diagnostics.from_cache);
    assert_eq!(p_inst.calls(), 1);

    // 4. Cancellation triggered during provider execution MUST NOT record health failure or write cache
    let (tx, rx) = watch::channel(false);
    let t_cancel = sample_track("Cancelled Track", "Artist", None);
    let p_cancel = MockProvider::with_cancel_trigger(
        "cancel-p",
        "Cancel P",
        100,
        ProviderFetchOutcome::TransientError("should be ignored".into()),
        tx,
    );
    let p_after = MockProvider::new(
        "after-p",
        "After P",
        70,
        false,
        true,
        ProviderFetchOutcome::NotFound,
    );
    let e_cancel = UniversalLyricsEngine::new(
        vec![p_cancel.clone(), p_after.clone()],
        Arc::clone(&cache),
        Arc::clone(&health),
        None,
        false,
        false,
        false,
    );
    let c_res = e_cancel.resolve(&t_cancel, None, Some(&rx)).await;
    assert!(c_res.document.is_none());
    assert_eq!(p_after.calls(), 0);
    let snap = health.snapshot(&[("cancel-p", "Cancel P", true)]);
    assert_eq!(snap[0].total_failures, 0);
    assert_eq!(snap[0].total_requests, 0);
    let c_key = UniversalLyricsCache::cache_key("cancel-p", &t_cancel.to_track_identity(), None);
    assert!(cache.lookup(&c_key, now_apple_secs()).is_none());

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn migration_guard_and_lyrics_manager_in_flight_dedup() {
    let dir = temp_dir("migration");
    let v3_path = dir.join("lyrics_cache_v2.json");
    let legacy_path = dir.join("lrclib_cache.json");

    // 1. When v3 file does NOT exist, legacy lrclib_cache.json IS migrated
    let legacy_payload = serde_json::json!({
        "old artist|old song|180": {
            "record": {
                "id": 7,
                "trackName": "Old Song",
                "artistName": "Old Artist",
                "plainLyrics": "legacy line"
            },
            "instrumental": false,
            "cachedAt": now_apple_secs()
        }
    });
    fs::write(&legacy_path, serde_json::to_vec(&legacy_payload).unwrap()).unwrap();

    let cache1 = open_shared_cache_with_migration(&v3_path, &legacy_path);
    let hit = cache1
        .lookup("lrclib|old artist|old song|180", now_apple_secs())
        .expect("legacy entry migrated");
    assert_eq!(hit.document.as_ref().unwrap().lines[0].text, "legacy line");

    // 2. Store a NEWER entry in v3 under the same key; re-opening MUST NOT overwrite it from legacy
    let newer_doc = make_doc("Old Song", "Old Artist", "newer", LyricTiming::Word);
    cache1.store(
        "lrclib|old artist|old song|180",
        CacheEntry {
            document: Some(newer_doc),
            instrumental: false,
            provider_id: "lrclib".into(),
            confidence: 0.99,
            cached_at: now_apple_secs(),
            resolved_isrc: None,
        },
    );
    drop(cache1);

    let cache2 = open_shared_cache_with_migration(&v3_path, &legacy_path);
    let preserved = cache2
        .lookup("lrclib|old artist|old song|180", now_apple_secs())
        .expect("newer v3 entry preserved");
    assert_eq!(
        preserved.document.as_ref().unwrap().timing,
        LyricTiming::Word
    );
    assert_eq!(preserved.confidence, 0.99);

    // 3. LyricsManager deduplicates concurrent identical requests
    let health = Arc::new(ProviderHealthTracker::new());
    let mgr = Arc::new(LyricsManager::new(cache2, health, None));
    let track = sample_track("Concurrent Song", "Artist", None);
    let doc = make_doc("Concurrent Song", "Artist", "lrclib", LyricTiming::Line);
    let provider = MockProvider::new(
        "lrclib",
        "LRCLIB",
        100,
        true,
        true,
        hit_outcome("lrclib", doc, &track),
    );

    let (r1, r2) = tokio::join!(
        mgr.resolve(
            &track,
            None,
            vec![provider.clone()],
            false,
            false,
            false,
            None
        ),
        mgr.resolve(
            &track,
            None,
            vec![provider.clone()],
            false,
            false,
            false,
            None
        )
    );
    assert_eq!(
        r1.document.as_ref().map(|d| d.timing),
        Some(LyricTiming::Line)
    );
    assert_eq!(
        r2.document.as_ref().map(|d| d.timing),
        Some(LyricTiming::Line)
    );
    assert_eq!(provider.calls(), 1);
    assert_eq!(mgr.health_snapshot(&[provider]).len(), 1);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn v3_payload_validation_rejects_incomplete_or_malformed_and_migrates_legacy() {
    let legacy_payload = serde_json::json!({
        "old artist|old song|180": {
            "record": {
                "id": 9,
                "trackName": "Old Song",
                "artistName": "Old Artist",
                "plainLyrics": "migrated line"
            },
            "instrumental": false,
            "cachedAt": now_apple_secs()
        }
    });

    // Incomplete or malformed v3 payloads must trigger legacy migration
    for (label, invalid_v3) in [
        ("empty_object", r#"{}"#),
        ("missing_entries", r#"{"schemaVersion":3,"isrcMap":{}}"#),
        ("missing_isrc_map", r#"{"schemaVersion":3,"entries":{}}"#),
        ("malformed_json", r#"{not valid json"#),
    ] {
        let dir = temp_dir(label);
        let v3_path = dir.join("lyrics_cache_v2.json");
        let legacy_path = dir.join("lrclib_cache.json");
        fs::write(&v3_path, invalid_v3).unwrap();
        fs::write(&legacy_path, serde_json::to_vec(&legacy_payload).unwrap()).unwrap();

        let cache = open_shared_cache_with_migration(&v3_path, &legacy_path);
        let migrated = cache
            .lookup("lrclib|old artist|old song|180", now_apple_secs())
            .unwrap_or_else(|| panic!("expected legacy migration for {label}"));
        assert_eq!(
            migrated.document.as_ref().unwrap().lines[0].text,
            "migrated line"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    // Valid v3 payload (both entries and isrcMap present) must NOT trigger legacy overwrite
    let dir = temp_dir("valid_v3_no_overwrite");
    let v3_path = dir.join("lyrics_cache_v2.json");
    let legacy_path = dir.join("lrclib_cache.json");
    let valid_v3 = serde_json::json!({
        "schemaVersion": 3,
        "entries": {},
        "isrcMap": {}
    });
    fs::write(&v3_path, serde_json::to_vec(&valid_v3).unwrap()).unwrap();
    fs::write(&legacy_path, serde_json::to_vec(&legacy_payload).unwrap()).unwrap();

    let cache = open_shared_cache_with_migration(&v3_path, &legacy_path);
    assert!(
        cache
            .lookup("lrclib|old artist|old song|180", now_apple_secs())
            .is_none(),
        "valid empty v3 cache must not import legacy entries"
    );
    let _ = fs::remove_dir_all(&dir);
}

struct MockCider {
    requests: Mutex<Vec<String>>,
    responses: Mutex<VecDeque<CiderPostResponse>>,
}

impl MockCider {
    fn new(responses: Vec<CiderPostResponse>) -> Arc<Self> {
        Arc::new(Self {
            requests: Mutex::new(Vec::new()),
            responses: Mutex::new(VecDeque::from(responses)),
        })
    }
}

impl CiderPostTransport for MockCider {
    fn post_json<'a>(
        &'a self,
        _url: &'a str,
        _app_token: &'a str,
        json_body: &'a str,
        _timeout: Duration,
        _cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, CiderPostResponse> {
        self.requests.lock().unwrap().push(json_body.to_string());
        let resp = self
            .responses
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(CiderPostResponse {
                status_code: Some(404),
                body: None,
            });
        Box::pin(async move { resp })
    }
}

fn ok_resp(body: String) -> HttpResponse {
    HttpResponse {
        data: Some(body.into_bytes()),
        status_code: Some(200),
        failed_network: false,
        retry_after: None,
    }
}

fn status_404() -> HttpResponse {
    HttpResponse {
        data: None,
        status_code: Some(404),
        failed_network: false,
        retry_after: None,
    }
}

#[tokio::test]
async fn real_providers_integrate_through_universal_lyrics_engine() {
    let dir = temp_dir("real_providers");
    let cache = Arc::new(UniversalLyricsCache::new(dir.join("lyrics_cache_v2.json")));
    let health = Arc::new(ProviderHealthTracker::new());
    let limiter = Arc::new(ProviderRateLimiter::new());

    // 1. Real CiderLocalProvider word-sync TTML hit wins first (priority 110)
    let syllable_ttml = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div><p begin="00:01.000" end="00:02.000"><span begin="00:01.000" end="00:02.000">Hello</span></p></div></body></tt>"#;
    let cider_transport = MockCider::new(vec![
        CiderPostResponse {
            status_code: Some(200),
            body: Some(br#"{"data":{"data":[{"id":"us"}]}}"#.to_vec()),
        },
        CiderPostResponse {
            status_code: Some(200),
            body: Some(br#"{"data":{"results":{"songs":{"data":[{"id":"123"}]}}}}"#.to_vec()),
        },
        CiderPostResponse {
            status_code: Some(200),
            body: Some(
                serde_json::json!({ "data": { "data": [{ "attributes": { "ttml": syllable_ttml } }] } })
                    .to_string()
                    .into_bytes(),
            ),
        },
    ]);
    let cider = Arc::new(CiderLocalProvider::new(
        "cider-tok",
        cider_transport.clone(),
    ));
    let lrclib_noop = Arc::new(LRCLIBRemoteProvider::new(
        true,
        MockGet::new(vec![], status_404()),
        Arc::clone(&limiter),
    ));
    let e_cider = UniversalLyricsEngine::new(
        vec![lrclib_noop, cider],
        Arc::clone(&cache),
        Arc::clone(&health),
        None,
        false,
        false,
        false,
    );
    let t_cider = sample_track("Cider Song", "Artist A", Some("USCIDER00001"));
    let r_cider = e_cider.resolve(&t_cider, None, None).await;
    assert_eq!(
        r_cider.diagnostics.winning_provider.as_deref(),
        Some("cider")
    );
    assert_eq!(
        r_cider.document.as_ref().map(|d| d.timing),
        Some(LyricTiming::Word)
    );
    assert_eq!(r_cider.document.as_ref().unwrap().source_name, "Cider TTML");

    // 2. Real MusicBrainz enrichment + real LRCLIB synced hit (priority 100)
    let mb_payload = serde_json::json!({
        "recordings": [{ "length": 180000.0, "isrcs": ["USREALMB0001"] }]
    })
    .to_string();
    let lrclib_payload = serde_json::json!({
        "id": 55,
        "trackName": "LRCLIB Song",
        "artistName": "Artist B",
        "duration": 180.0,
        "syncedLyrics": "[00:01.00]synced line"
    })
    .to_string();
    let mb_get = MockGet::new(vec![ok_resp(mb_payload)], status_404());
    let lrclib_get = MockGet::new(vec![ok_resp(lrclib_payload)], status_404());
    let mb = Arc::new(MusicBrainzISRCEnricher::new(
        Arc::clone(&cache),
        mb_get.clone(),
        Arc::clone(&limiter),
    ));
    let lrclib = Arc::new(LRCLIBRemoteProvider::new(
        true,
        lrclib_get.clone(),
        Arc::clone(&limiter),
    ));
    let e_lrc = UniversalLyricsEngine::new(
        vec![lrclib],
        Arc::clone(&cache),
        Arc::clone(&health),
        Some(mb),
        true,
        false,
        false,
    );
    let t_lrc = sample_track("LRCLIB Song", "Artist B", None);
    let r_lrc = e_lrc.resolve(&t_lrc, None, None).await;
    assert_eq!(
        r_lrc.diagnostics.winning_provider.as_deref(),
        Some("lrclib")
    );
    assert_eq!(r_lrc.diagnostics.isrc_source, "MusicBrainz");
    assert_eq!(
        r_lrc.diagnostics.resolved_isrc.as_deref(),
        Some("USREALMB0001")
    );
    assert_eq!(
        r_lrc.document.as_ref().map(|d| d.timing),
        Some(LyricTiming::Line)
    );
    // Line-synced /api/get hit is NOT word-synced, so LRCLIB faithfully searches variants for an upgrade
    assert_eq!(mb_get.requests().len(), 1);
    assert!(lrclib_get.requests().len() > 1);
    assert!(lrclib_get.requests()[0].starts_with("https://lrclib.net/api/get?"));
    assert!(lrclib_get.requests()[1].starts_with("https://lrclib.net/api/search?"));

    // 3. Real Musixmatch plain hit (priority 90)
    let mx_payload = serde_json::json!({
        "message": {
            "header": { "status_code": 200 },
            "body": { "lyrics": { "lyrics_body": "mx line one\n*******" } }
        }
    })
    .to_string();
    let mx_get = MockGet::new(vec![ok_resp(mx_payload)], status_404());
    let mx = Arc::new(MusixmatchAPIProvider::new("mx-key", mx_get.clone()));
    let e_mx = UniversalLyricsEngine::new(
        vec![mx],
        Arc::clone(&cache),
        Arc::clone(&health),
        None,
        false,
        false,
        false,
    );
    let t_mx = sample_track("MX Song", "Artist C", Some("USMX00000001"));
    let r_mx = e_mx.resolve(&t_mx, None, None).await;
    assert_eq!(
        r_mx.diagnostics.winning_provider.as_deref(),
        Some("musixmatch")
    );
    assert_eq!(
        r_mx.document.as_ref().unwrap().source_name,
        "Musixmatch API"
    );
    assert_eq!(mx_get.requests().len(), 1);

    // 4. Real Lyrics.ovh plain hit (priority 70)
    let ovh_payload = serde_json::json!({
        "lyrics": "Paroles de la chanson OVH\novh line one"
    })
    .to_string();
    let ovh_get = MockGet::new(vec![ok_resp(ovh_payload)], status_404());
    let ovh = Arc::new(LyricsOvhProvider::new(true, ovh_get.clone(), limiter));
    let e_ovh = UniversalLyricsEngine::new(vec![ovh], cache, health, None, false, false, false);
    let t_ovh = sample_track("OVH Song", "Artist D", Some("USOVH0000001"));
    let r_ovh = e_ovh.resolve(&t_ovh, None, None).await;
    assert_eq!(
        r_ovh.diagnostics.winning_provider.as_deref(),
        Some("lyrics.ovh")
    );
    assert_eq!(
        r_ovh.document.as_ref().unwrap().source_name,
        "Lyrics.ovh (unsynced)"
    );
    assert_eq!(
        r_ovh.document.as_ref().unwrap().lines[0].text,
        "ovh line one"
    );
    assert_eq!(ovh_get.requests().len(), 1);

    let _ = fs::remove_dir_all(&dir);
}
