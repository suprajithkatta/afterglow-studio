use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use afterglow_core::http::{HttpResponse, RetryConfig};
use afterglow_core::matcher::LyricsSearchQuery;
use afterglow_core::models::{LyricTiming, PlayerChoice};
use afterglow_core::providers::lrclib::{
    LRCLIBLyricsProvider, LRCLIBMetadata, LRCLIBRecord, LRCLIBRecordConverter,
    LRCLIBRemoteProvider, LegacyLRCLIBCacheEntry, LRCLIB_DISPLAY_NAME,
    LRCLIB_FETCH_CONFIDENCE_THRESHOLD, LRCLIB_MAX_RETRIES, LRCLIB_PRIORITY, LRCLIB_PROVIDER_ID,
    LRCLIB_RATE_LIMIT, LRCLIB_SEARCH_CONFIDENCE_THRESHOLD, LRCLIB_TIMEOUT, LRCLIB_USER_AGENT,
};
use afterglow_core::providers::{
    BoxFuture, HttpGetTransport, ProviderFetchOutcome, RemoteLyricsProvider, RetrievalTrack,
};
use afterglow_core::rate_limiter::ProviderRateLimiter;
use tokio::sync::watch;

#[derive(Debug, Clone)]
struct RecordedRequest {
    url: String,
    user_agent: String,
    max_retries: usize,
    timeout: Duration,
}

struct MockTransport {
    requests: Mutex<Vec<RecordedRequest>>,
    responses: Mutex<VecDeque<HttpResponse>>,
    fallback: HttpResponse,
}

impl MockTransport {
    fn new(responses: Vec<HttpResponse>, fallback: HttpResponse) -> Arc<Self> {
        Arc::new(Self {
            requests: Mutex::new(Vec::new()),
            responses: Mutex::new(VecDeque::from(responses)),
            fallback,
        })
    }

    fn requests(&self) -> Vec<RecordedRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl HttpGetTransport for MockTransport {
    fn get<'a>(
        &'a self,
        url: &'a str,
        user_agent: &'a str,
        config: &'a RetryConfig,
        _cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, HttpResponse> {
        self.requests.lock().unwrap().push(RecordedRequest {
            url: url.to_string(),
            user_agent: user_agent.to_string(),
            max_retries: config.max_retries,
            timeout: config.timeout,
        });
        let resp = self
            .responses
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| self.fallback.clone());
        Box::pin(async move { resp })
    }
}

fn json_ok(body: &str) -> HttpResponse {
    HttpResponse {
        data: Some(body.as_bytes().to_vec()),
        status_code: Some(200),
        failed_network: false,
        retry_after: None,
    }
}

fn http_status(code: u16) -> HttpResponse {
    HttpResponse {
        data: None,
        status_code: Some(code),
        failed_network: false,
        retry_after: None,
    }
}

fn network_err() -> HttpResponse {
    HttpResponse {
        data: None,
        status_code: None,
        failed_network: true,
        retry_after: None,
    }
}

const SAMPLE_LYRICSFILE_YAML: &str = r#"version: "1.0"
lines:
- text: "hello world"
  start_ms: 1000
  end_ms: 3000
  words:
  - text: "hel"
    start_ms: 1000
    end_ms: 1300
  - text: "lo "
    start_ms: 1300
    end_ms: 1600
  - text: "world"
    start_ms: 1700
    end_ms: 2500
"#;

#[test]
fn lrclib_record_deserializes_full_minimal_and_legacy_cache_entry() {
    let full = r#"{
        "id": 42,
        "name": "Fallback Name",
        "trackName": "Midnight City",
        "artistName": "M83",
        "albumName": "Hurry Up, We're Dreaming",
        "duration": 243.5,
        "instrumental": false,
        "hasWordSync": true,
        "plainLyrics": "Waiting in a car",
        "syncedLyrics": "[00:01.00]Waiting in a car",
        "lyricsfile": "lines: []"
    }"#;
    let rec: LRCLIBRecord = serde_json::from_str(full).expect("deserialize full record");
    assert_eq!(rec.id, Some(42));
    assert_eq!(rec.track_name.as_deref(), Some("Midnight City"));
    assert_eq!(rec.artist_name.as_deref(), Some("M83"));
    assert_eq!(rec.has_word_sync, Some(true));

    // All fields optional
    let minimal: LRCLIBRecord = serde_json::from_str("{}").expect("deserialize empty record");
    assert_eq!(minimal, LRCLIBRecord::default());

    // Legacy LRCLIBCache.Entry schema representation
    let legacy_json = r#"{
        "record": { "id": 7, "trackName": "Old Song", "artistName": "Old Artist", "plainLyrics": "line" },
        "instrumental": false,
        "cachedAt": 800000000.5
    }"#;
    let legacy: LegacyLRCLIBCacheEntry =
        serde_json::from_str(legacy_json).expect("deserialize legacy entry");
    assert!(!legacy.instrumental);
    assert_eq!(legacy.cached_at, 800_000_000.5);
    assert_eq!(legacy.record.as_ref().and_then(|r| r.id), Some(7));
}

#[test]
fn lrclib_record_converter_preserves_precedence_and_source_naming() {
    let fallback = LyricsSearchQuery {
        title: "Fallback Title".into(),
        artist: "Fallback Artist".into(),
        album: String::new(),
        duration: Some(180.0),
        isrc: None,
    };

    // 1. lyricsfile YAML wins over syncedLyrics and plainLyrics
    let all_three = LRCLIBRecord {
        id: Some(101),
        track_name: Some("Signal".into()),
        artist_name: Some("Artist".into()),
        album_name: Some("  EP  ".into()),
        duration: Some(200.0),
        lyricsfile: Some(SAMPLE_LYRICSFILE_YAML.into()),
        synced_lyrics: Some("[00:01.00]synced line".into()),
        plain_lyrics: Some("plain line".into()),
        ..LRCLIBRecord::default()
    };
    let doc_yaml = LRCLIBRecordConverter::to_document(&all_three, &fallback, Some("trk-1"))
        .expect("yaml conversion");
    assert_eq!(doc_yaml.timing, LyricTiming::Word);
    assert_eq!(doc_yaml.source_name, "LRCLIB #101");
    assert_eq!(doc_yaml.album.as_deref(), Some("EP"));
    assert_eq!(doc_yaml.track_identifier.as_deref(), Some("trk-1"));
    assert_eq!(doc_yaml.lines[0].words.len(), 2);
    assert_eq!(doc_yaml.lines[0].words[0].text, "hello");
    assert_eq!(doc_yaml.lines[0].words[1].text, "world");

    // 2. Invalid lyricsfile falls through to syncedLyrics LRC
    let synced = LRCLIBRecord {
        id: None,
        name: Some("Name Fallback".into()),
        artist_name: Some("Artist".into()),
        lyricsfile: Some("not-valid-yaml: true".into()),
        synced_lyrics: Some("[00:05.00]first synced line".into()),
        plain_lyrics: Some("plain line".into()),
        ..LRCLIBRecord::default()
    };
    let doc_lrc =
        LRCLIBRecordConverter::to_document(&synced, &fallback, None).expect("lrc conversion");
    assert_eq!(doc_lrc.timing, LyricTiming::Line);
    assert_eq!(doc_lrc.source_name, "LRCLIB");
    assert_eq!(doc_lrc.title, "Name Fallback");

    // 3. Empty syncedLyrics falls through to plainLyrics
    let plain = LRCLIBRecord {
        synced_lyrics: Some("   \n  ".into()),
        plain_lyrics: Some("plain line one\nplain line two".into()),
        ..LRCLIBRecord::default()
    };
    let doc_plain =
        LRCLIBRecordConverter::to_document(&plain, &fallback, None).expect("plain conversion");
    assert_eq!(doc_plain.timing, LyricTiming::Plain);
    assert_eq!(doc_plain.title, "Fallback Title");
    assert_eq!(doc_plain.artist, "Fallback Artist");
    assert_eq!(doc_plain.duration, Some(180.0));
    assert_eq!(doc_plain.lines.len(), 2);

    // 4. Empty / whitespace-only record returns None
    assert!(
        LRCLIBRecordConverter::to_document(&LRCLIBRecord::default(), &fallback, None).is_none()
    );
}

#[test]
fn lrclib_metadata_cleaner_thresholds_and_telugu_ranking_match_swift() {
    assert_eq!(LRCLIB_FETCH_CONFIDENCE_THRESHOLD, 0.54);
    assert_eq!(LRCLIB_SEARCH_CONFIDENCE_THRESHOLD, 0.42);
    assert_eq!(LRCLIB_MAX_RETRIES, 2);
    assert_eq!(LRCLIB_TIMEOUT, Duration::from_secs(10));
    assert_eq!(LRCLIB_RATE_LIMIT, Duration::from_millis(200));
    assert_eq!(LRCLIB_PRIORITY, 100);
    assert_eq!(LRCLIB_PROVIDER_ID, "lrclib");
    assert_eq!(LRCLIB_DISPLAY_NAME, "LRCLIB");

    assert_eq!(
        LRCLIBMetadata::clean_title("Midnight City (Remastered 2011)"),
        "Midnight City"
    );
    assert_eq!(
        LRCLIBMetadata::primary_artist("Artist One, Artist Two feat. Guest"),
        "Artist One"
    );

    let query = LyricsSearchQuery {
        title: "Midnight City".into(),
        artist: "M83".into(),
        album: String::new(),
        duration: Some(243.0),
        isrc: None,
    };
    let good = LRCLIBRecord {
        id: Some(1),
        track_name: Some("Midnight City".into()),
        artist_name: Some("M83".into()),
        duration: Some(243.0),
        synced_lyrics: Some("[00:01.00]waiting".into()),
        ..LRCLIBRecord::default()
    };
    let bad = LRCLIBRecord {
        id: Some(2),
        track_name: Some("Midnight City".into()),
        artist_name: Some("Completely Different Band".into()),
        duration: Some(243.0),
        synced_lyrics: Some("[00:01.00]wrong".into()),
        ..LRCLIBRecord::default()
    };
    assert!(LRCLIBMetadata::is_acceptable_match(&query, &good, None));
    assert!(!LRCLIBMetadata::is_acceptable_match(&query, &bad, None));

    // Telugu bonus boosts native Telugu script over romanized for Telugu tracks
    let te_query = LyricsSearchQuery {
        title: "సామజవరగమన".into(),
        artist: "Sid Sriram".into(),
        album: String::new(),
        duration: Some(220.0),
        isrc: None,
    };
    let te_native = LRCLIBRecord {
        id: Some(10),
        track_name: Some("సామజవరగమన".into()),
        artist_name: Some("Sid Sriram".into()),
        duration: Some(220.0),
        synced_lyrics: Some("[00:01.00]నీ కాళ్ళను పట్టుకు".into()),
        ..LRCLIBRecord::default()
    };
    let te_latin = LRCLIBRecord {
        id: Some(11),
        track_name: Some("సామజవరగమన".into()),
        artist_name: Some("Sid Sriram".into()),
        duration: Some(220.0),
        synced_lyrics: Some("[00:01.00]nee kallanu pattuku".into()),
        ..LRCLIBRecord::default()
    };
    let diff = LRCLIBMetadata::ranking_score(&te_query, &te_native, Some("Telugu"))
        - LRCLIBMetadata::ranking_score(&te_query, &te_latin, Some("Telugu"));
    assert!(
        (diff - 0.08).abs() < 1e-9,
        "expected +0.08 Telugu bonus, got {diff}"
    );

    // Empty lyrics record gets base - 0.5 penalty
    let empty_text = LRCLIBRecord {
        id: Some(12),
        track_name: Some("Midnight City".into()),
        artist_name: Some("M83".into()),
        duration: Some(243.0),
        ..LRCLIBRecord::default()
    };
    let base = LRCLIBMetadata::score_record(&query, &empty_text, None);
    assert!(base >= 0.54);
    assert!((LRCLIBMetadata::ranking_score(&query, &empty_text, None) - (base - 0.5)).abs() < 1e-9);
}

#[tokio::test]
async fn lrclib_exact_and_cleaned_get_params_and_retry_config() {
    let exact_word_json = serde_json::json!({
        "id": 99,
        "trackName": "Midnight City (Remastered 2011)",
        "artistName": "M83, Guest",
        "albumName": "Hurry Up",
        "duration": 243.0,
        "hasWordSync": true,
        "lyricsfile": SAMPLE_LYRICSFILE_YAML
    })
    .to_string();

    let transport = MockTransport::new(
        vec![http_status(404), json_ok(&exact_word_json)],
        http_status(404),
    );
    let limiter = Arc::new(ProviderRateLimiter::new());
    let provider = LRCLIBLyricsProvider::new(transport.clone(), limiter);

    let track = RetrievalTrack {
        player: PlayerChoice::Spotify,
        title: "Midnight City (Remastered 2011)".into(),
        artist: "M83, Guest".into(),
        album: "Hurry Up".into(),
        duration: 243.4,
        track_identifier: Some("sp:1".into()),
        isrc: None,
        track_genre: None,
    };
    let outcome = provider.fetch_best(&track, None).await;
    assert_eq!(
        outcome.document.as_ref().map(|d| d.timing),
        Some(LyricTiming::Word)
    );
    assert!(!outcome.instrumental);
    assert!(!outcome.saw_network_failure);

    let reqs = transport.requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].user_agent, LRCLIB_USER_AGENT);
    assert_eq!(reqs[0].max_retries, 2);
    assert_eq!(reqs[0].timeout, Duration::from_secs(10));
    assert!(reqs[0].url.starts_with("https://lrclib.net/api/get?"));
    assert!(reqs[0]
        .url
        .contains("track_name=Midnight%20City%20%28Remastered%202011%29"));
    assert!(reqs[0].url.contains("artist_name=M83%2C%20Guest"));
    assert!(reqs[0].url.contains("album_name=Hurry%20Up"));
    assert!(reqs[0].url.contains("duration=243"));

    assert!(reqs[1].url.starts_with("https://lrclib.net/api/get?"));
    assert!(reqs[1].url.contains("track_name=Midnight%20City"));
    assert!(reqs[1].url.contains("artist_name=M83"));
    assert!(!reqs[1].url.contains("album_name="));
    assert!(!reqs[1].url.contains("duration="));
}

#[tokio::test]
async fn lrclib_search_preserves_telugu_variant_order_and_early_exit() {
    let native_word = serde_json::json!([{
        "id": 77,
        "trackName": "సామజవరగమన",
        "artistName": "Sid Sriram",
        "duration": 220.0,
        "hasWordSync": true,
        "lyricsfile": "lines:\n- text: \"సామజవరగమన\"\n  start_ms: 1000\n  words:\n  - text: \"సామజవరగమన\"\n    start_ms: 1000\n    end_ms: 2000\n"
    }])
    .to_string();

    // Exact /api/get returns 404; first /api/search returns empty; second returns Telugu word-sync (triggers early exit <= 3)
    let transport = MockTransport::new(
        vec![http_status(404), json_ok("[]"), json_ok(&native_word)],
        json_ok("[]"),
    );
    let limiter = Arc::new(ProviderRateLimiter::new());
    let remote = LRCLIBRemoteProvider::new(true, transport.clone(), limiter);

    let track = RetrievalTrack {
        title: "సామజవరగమన".into(),
        artist: "Sid Sriram".into(),
        duration: 220.0,
        track_genre: Some("Telugu".into()),
        isrc: Some("IN1234567890".into()),
        ..RetrievalTrack::default()
    };
    let query = track.to_search_query();
    let trace = remote
        .fetch_with_trace(&track, &query, track.track_genre.as_deref(), None)
        .await;

    match trace.outcome {
        ProviderFetchOutcome::Hit {
            document,
            provider_id,
            confidence,
            breakdown,
        } => {
            assert_eq!(provider_id, LRCLIB_PROVIDER_ID);
            assert_eq!(document.timing, LyricTiming::Word);
            assert_eq!(document.isrc.as_deref(), Some("IN1234567890"));
            assert!(breakdown.isrc_match);
            assert_eq!(confidence, 1.0);
        }
        other => panic!("expected Hit, got {other:?}"),
    }

    let reqs = transport.requests();
    assert!(
        reqs.len() >= 3 && reqs.len() <= 4,
        "expected early exit, got {} requests",
        reqs.len()
    );
    assert!(reqs[0].url.starts_with("https://lrclib.net/api/get?"));
    assert!(reqs[1].url.starts_with("https://lrclib.net/api/search?"));
    assert!(reqs[1].url.contains("track_name=%E0%B0%B8"));
    assert!(reqs[2].url.starts_with("https://lrclib.net/api/search?"));
}

#[tokio::test]
async fn lrclib_handles_instrumental_invalid_empty_and_network_failure() {
    // 1. Pure instrumental on /api/get returns Instrumental immediately
    let inst_json = serde_json::json!({
        "id": 5,
        "trackName": "Intro",
        "artistName": "Band",
        "duration": 60.0,
        "instrumental": true
    })
    .to_string();
    let t_inst = MockTransport::new(vec![json_ok(&inst_json)], http_status(404));
    let r_inst =
        LRCLIBRemoteProvider::new(true, t_inst.clone(), Arc::new(ProviderRateLimiter::new()));
    let track = RetrievalTrack {
        title: "Intro".into(),
        artist: "Band".into(),
        duration: 60.0,
        ..RetrievalTrack::default()
    };
    let trace = r_inst
        .fetch_with_trace(&track, &track.to_search_query(), None, None)
        .await;
    assert_eq!(
        trace.outcome,
        ProviderFetchOutcome::Instrumental {
            provider_id: LRCLIB_PROVIDER_ID.to_string()
        }
    );
    assert_eq!(t_inst.requests().len(), 1);

    // 2. Malformed JSON + empty search returns NotFound (not TransientError)
    let t_bad = MockTransport::new(vec![json_ok("{bad json")], json_ok("not-an-array"));
    let r_bad = LRCLIBRemoteProvider::new(true, t_bad, Arc::new(ProviderRateLimiter::new()));
    let trace_bad = r_bad
        .fetch_with_trace(&track, &track.to_search_query(), None, None)
        .await;
    assert_eq!(trace_bad.outcome, ProviderFetchOutcome::NotFound);

    // 3. All network failures return TransientError("LRCLIB network error")
    let t_net = MockTransport::new(vec![], network_err());
    let r_net = LRCLIBRemoteProvider::new(true, t_net, Arc::new(ProviderRateLimiter::new()));
    let trace_net = r_net
        .fetch_with_trace(&track, &track.to_search_query(), None, None)
        .await;
    assert_eq!(
        trace_net.outcome,
        ProviderFetchOutcome::TransientError("LRCLIB network error".to_string())
    );

    // 4. Pre-cancelled avoids any HTTP calls and returns NotFound (not TransientError)
    let (_tx, rx) = watch::channel(true);
    let t_cancel = MockTransport::new(vec![], network_err());
    let r_cancel =
        LRCLIBRemoteProvider::new(true, t_cancel.clone(), Arc::new(ProviderRateLimiter::new()));
    let trace_cancel = r_cancel
        .fetch_with_trace(&track, &track.to_search_query(), None, Some(&rx))
        .await;
    assert_eq!(trace_cancel.outcome, ProviderFetchOutcome::NotFound);
    assert!(t_cancel.requests().is_empty());
}

#[tokio::test]
async fn lrclib_search_uses_0_42_threshold_dedupes_ids_and_sorts_by_timing() {
    let payload = serde_json::json!([
        {
            "id": 1,
            "trackName": "Signal",
            "artistName": "Artist",
            "duration": 180.0,
            "plainLyrics": "plain only"
        },
        {
            "id": 1,
            "trackName": "Signal",
            "artistName": "Artist",
            "duration": 180.0,
            "plainLyrics": "duplicate id"
        },
        {
            "id": 2,
            "trackName": "Signal",
            "artistName": "Artist",
            "duration": 180.0,
            "syncedLyrics": "[00:01.00]synced"
        },
        {
            "id": 3,
            "trackName": "Signal",
            "artistName": "Unrelated Band",
            "duration": 180.0,
            "syncedLyrics": "[00:01.00]rejected"
        },
        {
            "id": 4,
            "trackName": "Signal",
            "artistName": "Artist",
            "duration": 180.0,
            "hasWordSync": true,
            "lyricsfile": SAMPLE_LYRICSFILE_YAML
        }
    ])
    .to_string();

    let transport = MockTransport::new(vec![json_ok(&payload)], json_ok("[]"));
    let provider = LRCLIBLyricsProvider::new(transport, Arc::new(ProviderRateLimiter::new()));
    let query = LyricsSearchQuery {
        title: "Signal".into(),
        artist: "Artist".into(),
        album: String::new(),
        duration: Some(180.0),
        isrc: None,
    };

    let results = provider.search(&query, None).await;
    assert_eq!(results.len(), 3);
    assert_eq!(results[0].document.source_name, "LRCLIB #4");
    assert_eq!(results[0].document.timing, LyricTiming::Word);
    assert_eq!(results[1].document.source_name, "LRCLIB #2");
    assert_eq!(results[1].document.timing, LyricTiming::Line);
    assert_eq!(results[2].document.source_name, "LRCLIB #1");
    assert_eq!(results[2].document.timing, LyricTiming::Plain);
}
