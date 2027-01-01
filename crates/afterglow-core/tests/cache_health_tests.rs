use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use afterglow_core::cache::{
    unix_to_apple_secs, CacheEntry, UniversalLyricsCache, APPLE_REFERENCE_DATE_OFFSET_SECS,
    CURRENT_SCHEMA_VERSION, MAX_CACHE_ENTRIES, MAX_ISRC_ENTRIES, MISS_TTL_SECS,
    STANDARD_HIT_TTL_SECS, WORD_HIT_TTL_SECS,
};
use afterglow_core::circuit_breaker::{
    ProviderHealthTracker, COOLDOWN_DURATION_SECS, COOLDOWN_THRESHOLD,
};
use afterglow_core::http::{
    get_with_transport, is_retryable_status, retry_delay_for_network_error, retry_delay_for_status,
    HttpResponse, RetryConfig,
};
use afterglow_core::matcher::TrackIdentity;
use afterglow_core::models::{LyricDocument, LyricTiming};
use afterglow_core::rate_limiter::ProviderRateLimiter;
use serde_json::{json, Value};
use tokio::sync::watch;
use uuid::Uuid;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("afterglow_s5_{tag}_{}", Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn sample_doc(title: &str, timing: LyricTiming) -> LyricDocument {
    LyricDocument {
        id: Uuid::new_v4(),
        title: title.to_string(),
        artist: "Demo Artist".to_string(),
        source_name: "unit".to_string(),
        lines: Vec::new(),
        timing,
        album: None,
        duration: Some(180.0),
        track_identifier: None,
        isrc: None,
    }
}

#[test]
fn cache_keys_ttls_and_apple_reference_date_match_swift() {
    let track = TrackIdentity {
        title: "Signal".into(),
        artist: "Artist".into(),
        duration: 201.6,
        ..TrackIdentity::default()
    };
    assert_eq!(
        UniversalLyricsCache::cache_key("lrclib", &track, Some("us-abc-26-00001")),
        "lrclib|isrc:USABC2600001"
    );
    assert_eq!(
        UniversalLyricsCache::cache_key("lrclib", &track, None),
        "lrclib|artist|signal|202"
    );

    assert_eq!(APPLE_REFERENCE_DATE_OFFSET_SECS, 978_307_200.0);
    assert_eq!(unix_to_apple_secs(978_307_200.0), 0.0);

    let dir = temp_dir("ttl");
    let path = dir.join("lyrics_cache_v2.json");
    let cache = UniversalLyricsCache::new(&path);
    let base = 800_000_000.0;

    cache.store(
        "word",
        CacheEntry {
            document: Some(sample_doc("Word", LyricTiming::Word)),
            instrumental: false,
            provider_id: "lrclib".into(),
            confidence: 0.95,
            cached_at: base,
            resolved_isrc: Some("US1234567890".into()),
        },
    );
    cache.store(
        "line",
        CacheEntry {
            document: Some(sample_doc("Line", LyricTiming::Line)),
            instrumental: false,
            provider_id: "lrclib".into(),
            confidence: 0.90,
            cached_at: base,
            resolved_isrc: None,
        },
    );
    cache.store(
        "inst",
        CacheEntry {
            document: None,
            instrumental: true,
            provider_id: "lrclib".into(),
            confidence: 1.0,
            cached_at: base,
            resolved_isrc: None,
        },
    );
    cache.store(
        "miss",
        CacheEntry {
            document: None,
            instrumental: false,
            provider_id: "lrclib".into(),
            confidence: 0.0,
            cached_at: base,
            resolved_isrc: None,
        },
    );

    // Verify exact Swift JSON field names on disk
    let raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(raw["schemaVersion"], json!(CURRENT_SCHEMA_VERSION));
    assert_eq!(raw["entries"]["word"]["providerID"], json!("lrclib"));
    assert_eq!(
        raw["entries"]["word"]["resolvedISRC"],
        json!("US1234567890")
    );
    assert_eq!(raw["entries"]["word"]["cachedAt"], json!(base));
    assert!(raw.get("isrcMap").is_some());

    // Exact boundary: `elapsed == ttl` is still a HIT (Swift uses strict `>`).
    assert!(cache.lookup("miss", base + MISS_TTL_SECS).is_some());
    assert!(cache.lookup("miss", base + MISS_TTL_SECS + 0.001).is_none());

    assert!(cache.lookup("line", base + STANDARD_HIT_TTL_SECS).is_some());
    assert!(cache
        .lookup("line", base + STANDARD_HIT_TTL_SECS + 0.001)
        .is_none());

    assert!(cache.lookup("inst", base + STANDARD_HIT_TTL_SECS).is_some());
    assert!(cache
        .lookup("inst", base + STANDARD_HIT_TTL_SECS + 0.001)
        .is_none());

    assert!(cache.lookup("word", base + WORD_HIT_TTL_SECS).is_some());
    assert!(cache
        .lookup("word", base + WORD_HIT_TTL_SECS + 0.001)
        .is_none());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cache_migrates_v2_drops_misses_persists_atomically_and_evicts() {
    let dir = temp_dir("migrate_evict");
    let path = dir.join("lyrics_cache_v2.json");
    let legacy_path = dir.join("lrclib_cache.json");

    // Schema v2 (omitted schemaVersion) with a hit, an instrumental, and a negative miss
    let v2_json = json!({
        "entries": {
            "hit": {
                "document": {
                    "id": "00000000-0000-0000-0000-000000000001",
                    "title": "Keep",
                    "artist": "A",
                    "sourceName": "lrclib",
                    "lines": [],
                    "timing": "line"
                },
                "instrumental": false,
                "providerID": "lrclib",
                "confidence": 0.9,
                "cachedAt": 100.0
            },
            "inst": {
                "instrumental": true,
                "providerID": "lrclib",
                "confidence": 1.0,
                "cachedAt": 100.0
            },
            "miss": {
                "instrumental": false,
                "providerID": "lrclib",
                "confidence": 0.0,
                "cachedAt": 100.0
            }
        },
        "isrcMap": { "a|keep": "USAAA0000001" }
    });
    fs::write(&path, serde_json::to_vec(&v2_json).unwrap()).unwrap();

    let cache = UniversalLyricsCache::with_legacy_lrclib_path(&path, &legacy_path);
    assert!(cache.lookup("hit", 105.0).is_some());
    assert!(cache.lookup("inst", 105.0).is_some());
    assert!(cache.lookup("miss", 105.0).is_none());
    assert_eq!(cache.lookup_isrc("a|keep"), Some("USAAA0000001".into()));

    // Upgraded file must now carry schemaVersion 3 without "miss"
    let upgraded: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(upgraded["schemaVersion"], json!(3));
    assert!(upgraded["entries"].get("miss").is_none());

    // Legacy lrclib_cache.json migration hook
    let legacy = json!({
        "old artist|old song|180": { "instrumental": true, "cachedAt": 200.0 }
    });
    fs::write(&legacy_path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    let migrated = cache.migrate_legacy_entries(|_k, val| {
        let inst = val["instrumental"].as_bool().unwrap_or(false);
        let ts = val["cachedAt"].as_f64().unwrap_or(0.0);
        Some((None, inst, ts))
    });
    assert_eq!(migrated, 1);
    assert!(cache
        .lookup("lrclib|old artist|old song|180", 205.0)
        .is_some());

    // Overwrite & LRU eviction (> 320 entries, > 500 ISRC entries)
    cache.clear();
    assert!(!path.exists());
    assert!(!legacy_path.exists());
    for i in 0..(MAX_CACHE_ENTRIES + 5) {
        cache.store(
            format!("k{i}"),
            CacheEntry {
                document: Some(sample_doc(&format!("T{i}"), LyricTiming::Line)),
                instrumental: false,
                provider_id: "lrclib".into(),
                confidence: 0.9,
                cached_at: 1000.0 + i as f64,
                resolved_isrc: None,
            },
        );
    }
    assert_eq!(cache.stats().entry_count, MAX_CACHE_ENTRIES);
    // Oldest 5 evicted
    assert!(cache.lookup("k0", 1500.0).is_none());
    assert!(cache.lookup("k4", 1500.0).is_none());
    assert!(cache.lookup("k5", 1500.0).is_some());

    for i in 0..(MAX_ISRC_ENTRIES + 3) {
        cache.store_isrc(format!("id{i:04}"), &format!("US{i:010}"));
    }
    assert_eq!(cache.stats().isrc_count, MAX_ISRC_ENTRIES);

    // Reload from fresh instance confirms atomic disk persistence on Windows NTFS
    let reloaded = UniversalLyricsCache::new(&path);
    assert_eq!(reloaded.stats().entry_count, MAX_CACHE_ENTRIES);
    assert_eq!(reloaded.stats().isrc_count, MAX_ISRC_ENTRIES);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cache_handles_concurrent_reads_and_writes() {
    let dir = temp_dir("concurrent");
    let path = dir.join("lyrics_cache_v2.json");
    let cache = Arc::new(UniversalLyricsCache::new(&path));

    let mut handles = Vec::new();
    for t in 0..6 {
        let c = Arc::clone(&cache);
        handles.push(std::thread::spawn(move || {
            for i in 0..10 {
                let key = format!("t{t}_k{i}");
                c.store(
                    key.clone(),
                    CacheEntry {
                        document: Some(sample_doc(&key, LyricTiming::Line)),
                        instrumental: false,
                        provider_id: "lrclib".into(),
                        confidence: 0.9,
                        cached_at: 500.0 + i as f64,
                        resolved_isrc: None,
                    },
                );
                assert!(c.lookup(&key, 510.0).is_some());
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    assert_eq!(cache.stats().entry_count, 60);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn http_retry_handles_status_backoff_retry_after_network_and_cancel() {
    assert!(is_retryable_status(429));
    assert!(is_retryable_status(500));
    assert!(is_retryable_status(503));
    assert!(is_retryable_status(599));
    assert!(!is_retryable_status(200));
    assert!(!is_retryable_status(400));
    assert!(!is_retryable_status(401));
    assert!(!is_retryable_status(403));
    assert!(!is_retryable_status(404));

    assert_eq!(retry_delay_for_status(0, None), Duration::from_millis(350));
    assert_eq!(retry_delay_for_status(1, None), Duration::from_millis(700));
    assert_eq!(
        retry_delay_for_status(0, Some("2.5")),
        Duration::from_millis(2500)
    );
    assert_eq!(
        retry_delay_for_status(0, Some("99")),
        Duration::from_millis(4000)
    );
    assert_eq!(
        retry_delay_for_status(0, Some("-5")),
        Duration::from_millis(0)
    );
    assert_eq!(
        retry_delay_for_status(0, Some("invalid")),
        Duration::from_millis(350)
    );
    assert_eq!(retry_delay_for_network_error(0), Duration::from_millis(350));
    assert_eq!(retry_delay_for_network_error(1), Duration::from_millis(700));

    let cfg = RetryConfig {
        max_retries: 2,
        timeout: Duration::from_secs(5),
    };

    // Non-retryable 404 returns immediately with zero sleeps
    let attempts = AtomicUsize::new(0);
    let mut sleeps = Vec::new();
    let res = get_with_transport(
        &cfg,
        None,
        |_| {
            attempts.fetch_add(1, Ordering::SeqCst);
            async {
                Ok(HttpResponse {
                    data: Some(b"not found".to_vec()),
                    status_code: Some(404),
                    failed_network: false,
                    retry_after: None,
                })
            }
        },
        |d| {
            sleeps.push(d);
            async {}
        },
    )
    .await;
    assert_eq!(res.status_code, Some(404));
    assert!(!res.failed_network);
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert!(sleeps.is_empty());

    // 429 with Retry-After -> 503 -> 200
    let attempts2 = AtomicUsize::new(0);
    let mut sleeps2 = Vec::new();
    let res2 = get_with_transport(
        &cfg,
        None,
        |_| {
            let n = attempts2.fetch_add(1, Ordering::SeqCst);
            async move {
                match n {
                    0 => Ok(HttpResponse {
                        data: None,
                        status_code: Some(429),
                        failed_network: false,
                        retry_after: Some("1.2".into()),
                    }),
                    1 => Ok(HttpResponse {
                        data: None,
                        status_code: Some(503),
                        failed_network: false,
                        retry_after: None,
                    }),
                    _ => Ok(HttpResponse {
                        data: Some(b"ok".to_vec()),
                        status_code: Some(200),
                        failed_network: false,
                        retry_after: None,
                    }),
                }
            }
        },
        |d| {
            sleeps2.push(d);
            async {}
        },
    )
    .await;
    assert_eq!(res2.status_code, Some(200));
    assert_eq!(res2.data.as_deref(), Some(b"ok".as_slice()));
    assert_eq!(
        sleeps2,
        vec![Duration::from_millis(1200), Duration::from_millis(700)]
    );

    // Exhausted network failures return failed_network = true after 1 + max_retries attempts
    let net_attempts = AtomicUsize::new(0);
    let mut net_sleeps = Vec::new();
    let res3 = get_with_transport(
        &cfg,
        None,
        |_| {
            net_attempts.fetch_add(1, Ordering::SeqCst);
            async { Err(()) }
        },
        |d| {
            net_sleeps.push(d);
            async {}
        },
    )
    .await;
    assert!(res3.failed_network);
    assert!(res3.data.is_none());
    assert!(res3.status_code.is_none());
    assert_eq!(net_attempts.load(Ordering::SeqCst), 3);
    assert_eq!(
        net_sleeps,
        vec![Duration::from_millis(350), Duration::from_millis(700)]
    );

    // Pre-cancelled stops before making any attempt
    let (_tx, rx) = watch::channel(true);
    let cancel_attempts = AtomicUsize::new(0);
    let res4 = get_with_transport(
        &cfg,
        Some(&rx),
        |_| {
            cancel_attempts.fetch_add(1, Ordering::SeqCst);
            async { Err(()) }
        },
        |_| async {},
    )
    .await;
    assert!(!res4.failed_network);
    assert!(res4.status_code.is_none());
    assert_eq!(cancel_attempts.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn rate_limiter_isolates_providers_and_rounds_wait_up() {
    let limiter = ProviderRateLimiter::new();
    let mut last_secs = HashMap::new();
    let mut now = 10.0_f64;
    let mut slept = Vec::new();

    // First call for provider A: no wait
    limiter
        .wait_turn_with(
            "lrclib",
            0.20,
            &mut last_secs,
            || now,
            |d| {
                slept.push(d);
                async {}
            },
        )
        .await;
    assert!(slept.is_empty());

    // Second call for provider A after 0.05s: waits ceil(0.15 * 1000) = 150ms
    now = 10.05;
    limiter
        .wait_turn_with(
            "lrclib",
            0.20,
            &mut last_secs,
            || now,
            |d| {
                slept.push(d);
                async {}
            },
        )
        .await;
    assert_eq!(slept, vec![Duration::from_millis(150)]);

    // Unrelated provider B at the exact same timestamp: NOT throttled
    slept.clear();
    limiter
        .wait_turn_with(
            "lyrics.ovh",
            0.35,
            &mut last_secs,
            || now,
            |d| {
                slept.push(d);
                async {}
            },
        )
        .await;
    assert!(slept.is_empty());

    // After min_interval elapsed: reset boundary, no sleep
    now = 10.26;
    limiter
        .wait_turn_with(
            "lrclib",
            0.20,
            &mut last_secs,
            || now,
            |d| {
                slept.push(d);
                async {}
            },
        )
        .await;
    assert!(slept.is_empty());

    // Real zero interval returns immediately
    limiter.wait_turn("lrclib", Duration::ZERO).await;
}

#[test]
fn circuit_breaker_opens_ignores_non_transient_and_recovers_after_cooldown() {
    let tracker = ProviderHealthTracker::new();
    let t0 = 1000.0;

    // Non-transient failures never open the breaker
    for _ in 0..5 {
        tracker.record_failure_at("p1", "Provider 1", 10.0, false, t0);
    }
    assert!(!tracker.should_skip_at("p1", t0));
    let snap = tracker.snapshot_at(&[("p1", "Provider 1", true)], t0);
    assert!(snap[0].available);
    assert_eq!(snap[0].total_requests, 5);
    assert_eq!(snap[0].total_failures, 0);
    assert_eq!(snap[0].consecutive_failures, 0);
    assert!((snap[0].average_latency_ms - 10.0).abs() < 1e-9);

    // 2 transient failures stay closed; 3rd opens for 45s
    tracker.record_failure_at("p2", "Provider 2", 20.0, true, t0);
    tracker.record_failure_at("p2", "Provider 2", 30.0, true, t0);
    assert!(!tracker.should_skip_at("p2", t0));
    tracker.record_failure_at("p2", "Provider 2", 40.0, true, t0);
    assert_eq!(COOLDOWN_THRESHOLD, 3);
    assert!(tracker.should_skip_at("p2", t0 + 1.0));
    assert!(tracker.should_skip_at("p2", t0 + COOLDOWN_DURATION_SECS - 0.01));

    // Unrelated provider p1 unaffected
    assert!(!tracker.should_skip_at("p1", t0 + 1.0));

    // Cooldown expiry resets breaker directly to closed
    assert!(!tracker.should_skip_at("p2", t0 + COOLDOWN_DURATION_SECS));
    let after = tracker.snapshot_at(&[("p2", "Provider 2", true)], t0 + COOLDOWN_DURATION_SECS);
    assert!(after[0].available);
    assert_eq!(after[0].consecutive_failures, 0);
    assert!(after[0].cooling_down_until.is_none());

    // Success clears active cooldown immediately
    tracker.record_failure_at("p3", "P3", 10.0, true, t0);
    tracker.record_failure_at("p3", "P3", 10.0, true, t0);
    tracker.record_failure_at("p3", "P3", 10.0, true, t0);
    assert!(tracker.should_skip_at("p3", t0 + 5.0));
    tracker.record_success("p3", "P3", 15.0);
    assert!(!tracker.should_skip_at("p3", t0 + 5.0));

    // Concurrent updates maintain exact total_requests count
    let shared = Arc::new(ProviderHealthTracker::new());
    let mut handles = Vec::new();
    for _ in 0..4 {
        let s = Arc::clone(&shared);
        handles.push(std::thread::spawn(move || {
            for _ in 0..25 {
                s.record_success("conc", "Concurrent", 5.0);
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    let cs = shared.snapshot_at(&[("conc", "Concurrent", true)], t0);
    assert_eq!(cs[0].total_requests, 100);

    tracker.reset();
    let empty = tracker.snapshot_at(&[("p2", "Provider 2", true)], t0);
    assert_eq!(empty[0].total_requests, 0);
}
