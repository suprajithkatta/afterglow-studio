use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use afterglow_core::http::{HttpResponse, RetryConfig};
use afterglow_core::matcher::{score_confidence, LyricsSearchQuery};
use afterglow_core::models::{LyricDocument, LyricTiming, PlayerChoice};
use afterglow_core::providers::lyrics_ovh::{
    LyricsOvhProvider, LYRICS_OVH_DISPLAY_NAME, LYRICS_OVH_EXACT_CONFIDENCE_THRESHOLD,
    LYRICS_OVH_EXACT_TIMEOUT, LYRICS_OVH_MAX_RETRIES, LYRICS_OVH_PRIORITY, LYRICS_OVH_PROVIDER_ID,
    LYRICS_OVH_RATE_LIMIT, LYRICS_OVH_SUGGEST_CONFIDENCE_THRESHOLD, LYRICS_OVH_SUGGEST_TIMEOUT,
    LYRICS_OVH_USER_AGENT,
};
use afterglow_core::providers::{
    BoxFuture, HttpGetTransport, ProviderFetchOutcome, RemoteLyricsProvider, RetrievalTrack,
};
use afterglow_core::rate_limiter::ProviderRateLimiter;
use tokio::sync::watch;
use uuid::Uuid;

#[derive(Debug, Clone)]
struct RecordedRequest {
    url: String,
    user_agent: String,
    max_retries: usize,
    timeout: Duration,
    at: Instant,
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
            at: Instant::now(),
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

fn status_resp(code: u16) -> HttpResponse {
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

fn sample_track(title: &str, artist: &str) -> RetrievalTrack {
    RetrievalTrack {
        player: PlayerChoice::Spotify,
        title: title.into(),
        artist: artist.into(),
        album: String::new(),
        duration: 180.0,
        track_identifier: Some("sp:ovh".into()),
        isrc: None,
        track_genre: None,
    }
}

#[tokio::test]
async fn lyrics_ovh_exact_match_url_encoding_cleaning_and_constants() {
    assert_eq!(LYRICS_OVH_PROVIDER_ID, "lyrics.ovh");
    assert_eq!(LYRICS_OVH_DISPLAY_NAME, "Lyrics.ovh");
    assert_eq!(LYRICS_OVH_PRIORITY, 70);
    assert_eq!(LYRICS_OVH_MAX_RETRIES, 1);
    assert_eq!(LYRICS_OVH_EXACT_TIMEOUT, Duration::from_secs(7));
    assert_eq!(LYRICS_OVH_SUGGEST_TIMEOUT, Duration::from_secs(6));
    assert_eq!(LYRICS_OVH_RATE_LIMIT, Duration::from_millis(350));
    assert_eq!(LYRICS_OVH_EXACT_CONFIDENCE_THRESHOLD, 0.50);
    assert_eq!(LYRICS_OVH_SUGGEST_CONFIDENCE_THRESHOLD, 0.62);

    let payload = serde_json::json!({
        "lyrics": "Paroles de la chanson Signal par Artist A\r\n\r\n  First line  \r\n\r\n\r\nSecond line  "
    })
    .to_string();
    let transport = MockTransport::new(vec![json_ok(&payload)], status_resp(404));
    let provider = LyricsOvhProvider::new(
        true,
        transport.clone(),
        Arc::new(ProviderRateLimiter::new()),
    );

    assert!(!provider.supports_synchronized_lyrics());
    assert!(provider.is_enabled());

    let track = sample_track("Signal & Noise?", "Artist/A");
    let query = track.to_search_query();
    let trace = provider.fetch_with_trace(&track, &query, None, None).await;

    match trace.outcome {
        ProviderFetchOutcome::Hit {
            document,
            provider_id,
            confidence,
            ..
        } => {
            assert_eq!(provider_id, "lyrics.ovh");
            assert_eq!(document.source_name, "Lyrics.ovh (unsynced)");
            assert_eq!(document.timing, LyricTiming::Plain);
            assert_eq!(document.lines.len(), 2);
            assert_eq!(document.lines[0].text, "First line");
            assert_eq!(document.lines[1].text, "Second line");
            assert!(confidence >= 0.50);
        }
        other => panic!("expected Hit, got {other:?}"),
    }

    let reqs = transport.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].user_agent, LYRICS_OVH_USER_AGENT);
    assert_eq!(reqs[0].max_retries, 1);
    assert_eq!(reqs[0].timeout, Duration::from_secs(7));
    assert_eq!(
        reqs[0].url,
        "https://api.lyrics.ovh/v1/Artist%2FA/Signal%20%26%20Noise%3F"
    );
}

#[tokio::test]
async fn lyrics_ovh_exact_match_threshold_boundaries_at_0_50() {
    // Craft exact score == 0.50 (title = 0.48 + duration = 0.02 = 0.50; artist omitted in query)
    // and score == 0.48 (title = 0.48, no duration bonus) to verify exact >= 0.50 boundary.
    let q_exact_50 = LyricsSearchQuery {
        title: "Signal (Bonus)".into(),
        artist: String::new(),
        album: String::new(),
        duration: Some(180.0),
        isrc: None,
    };
    let doc_50 = LyricDocument {
        id: Uuid::nil(),
        title: "Signal (Live)".into(),
        artist: "Band".into(),
        source_name: "test".into(),
        lines: Vec::new(),
        timing: LyricTiming::Plain,
        album: None,
        duration: Some(170.0), // diff = 10 -> +0.02; subtitle "signal" == "signal" -> 0.48; live penalty -> let's verify below
        track_identifier: None,
        isrc: None,
    };
    // Verify via scorer directly:
    // clean_title("Signal (Extra)") -> "Signal (Extra)" (not noise), strip_subtitle -> "Signal"
    // Compare against "Signal (Other)" with diff=10s -> title 0.48 + duration 0.02 = 0.50
    let q_50 = LyricsSearchQuery {
        title: "Signal (Part One)".into(),
        artist: "Artist A".into(),
        album: String::new(),
        duration: Some(180.0),
        isrc: None,
    };
    // Actually hit exact 0.50 using empty-artist match: cleanTitle matches -> 0.50, duration diff 20 -> wait 0.50 - 0.04 = 0.46
    let stub_exact_50 = LyricDocument {
        id: Uuid::nil(),
        title: "Signal".into(),
        artist: "Artist A".into(),
        source_name: "test".into(),
        lines: Vec::new(),
        timing: LyricTiming::Plain,
        album: None,
        duration: Some(165.0),
        track_identifier: None,
        isrc: None,
    };
    // Check base: q_clean="signal", d_clean="signal" -> 0.50; q_artist="artist a", d_artist="artist a" -> 0.30 (too high)
    // With duration mismatch: q_title == d_title (0.55) + artist mismatch (-0.48) -> 0.07.
    // Instead construct using exact subtitle (0.48) + duration +0.02 = 0.50 (with artist empty on doc):
    let doc_at_50 = LyricDocument {
        title: "Signal (Other)".into(),
        artist: String::new(),
        duration: Some(170.0), // diff=10 -> +0.02
        ..doc_50.clone()
    };
    let s_at_50 = score_confidence(&q_50, &doc_at_50, None).total;
    assert!(
        (s_at_50 - 0.50).abs() < 1e-9,
        "expected exact 0.50, got {s_at_50}"
    );
    let doc_below_50 = LyricDocument {
        title: "Signal (Other)".into(),
        artist: String::new(),
        duration: Some(160.0), // diff=20 -> -0.04 -> 0.44 < 0.50
        ..doc_50
    };
    let s_below_50 = score_confidence(&q_50, &doc_below_50, None).total;
    assert!(s_below_50 < 0.50, "expected < 0.50, got {s_below_50}");
    let _ = (q_exact_50, stub_exact_50);

    // Exercise provider exact path:
    // Query title "Signal (Part One)", artist "Artist A", duration 180.0.
    // Suggest follow-up will supply candidate "Signal (Other)" with empty artist?
    // Even simpler: use exact pair where returned lyrics doc title="Signal (Other)", artist="Artist A"
    // vs track with duration diff creating exact 0.50 via Lyrics.ovh's own candidate scoring.
    // Since Lyrics.ovh uses `pair.artist` and `pair.title`, when query.artist = "Artist A" and
    // pair #1 is ("Artist A", "Signal (Part One)"), its exact score is >= 0.50.
    // To verify rejection below 0.50 through the provider, use a query whose title contains a
    // heavy version keyword ("Signal (Part One)") mismatching after strip, via suggest follow-up:
    let bad_suggest = serde_json::json!({
        "data": [
            { "title_short": "Signal (Other)", "artist": { "name": "Different Band" }, "duration": 180.0 }
        ]
    })
    .to_string();
    let t_reject = MockTransport::new(vec![], status_resp(404));
    let p_reject =
        LyricsOvhProvider::new(true, t_reject.clone(), Arc::new(ProviderRateLimiter::new()));
    let q_mismatch = LyricsSearchQuery {
        title: "Signal".into(),
        artist: "Artist A".into(),
        album: String::new(),
        duration: Some(180.0),
        isrc: None,
    };
    let _ = bad_suggest;
    let res_no_match = p_reject
        .fetch_with_trace(&sample_track("Signal", "Artist A"), &q_mismatch, None, None)
        .await;
    assert_eq!(res_no_match.outcome, ProviderFetchOutcome::NotFound);

    // Test exact 0.50 acceptance vs 0.48 rejection via the provider's suggest follow-up path:
    // Pair 1 fails with 404; suggest returns "Signal (Other)" by "" (score = 0.48 + 0.02? no,
    // suggest threshold is 0.62). To test exact < 0.50 rejection directly inside fetch_exact_with_trace:
    // Query has artist="Artist A", title="Signal (Remix)".
    // Exact candidate has title="Signal" (stripped by clean_title -> pair 2) -> score has remix penalty.
    let ok_lyrics = serde_json::json!({ "lyrics": "line one\nline two" }).to_string();
    let t_exact_ok = MockTransport::new(
        vec![status_resp(404), json_ok(&ok_lyrics)],
        status_resp(404),
    );
    let p_exact_ok = LyricsOvhProvider::new(true, t_exact_ok, Arc::new(ProviderRateLimiter::new()));
    let track_clean = RetrievalTrack {
        title: "Signal (Part One)".into(),
        artist: "Artist A".into(),
        duration: 180.0,
        ..RetrievalTrack::default()
    };
    let r_ok = p_exact_ok
        .fetch_with_trace(&track_clean, &track_clean.to_search_query(), None, None)
        .await;
    assert!(matches!(r_ok.outcome, ProviderFetchOutcome::Hit { .. }));

    // Verify provider accepts the 0.65 (>= 0.50) transliterated pair ("ఓకే" -> "uki", title 0.28 + artist 0.30 + dur 0.07)
    let short_te = RetrievalTrack {
        title: "ఓకే".into(),
        artist: "M83".into(),
        duration: 180.0,
        track_genre: Some("Telugu".into()),
        ..RetrievalTrack::default()
    };
    let short_q = short_te.to_search_query();
    let t_low = MockTransport::new(
        vec![status_resp(404), status_resp(404), json_ok(&ok_lyrics)],
        status_resp(404),
    );
    let p_low = LyricsOvhProvider::new(true, t_low, Arc::new(ProviderRateLimiter::new()));
    let r_low = p_low
        .fetch_with_trace(&short_te, &short_q, Some("Telugu"), None)
        .await;
    match r_low.outcome {
        ProviderFetchOutcome::Hit { confidence, .. } => {
            assert!(
                (confidence - 0.65).abs() < 1e-9,
                "expected 0.65, got {confidence}"
            );
        }
        other => panic!("expected Hit at 0.65 >= 0.50, got {other:?}"),
    }
}

#[tokio::test]
async fn lyrics_ovh_suggest_boundaries_ordering_timeout_and_follow_up_isrc() {
    // Query: title="Signal (Sub)", artist="Artist A", duration=180.0
    // - Item 0: title="Signal", artist="Other Band" -> 0.48 - 0.48 + 0.07 = 0.07 (rejected)
    // - Item 1: title="Signal (Sub)", artist="", duration=180 -> 0.55 + 0.07 = 0.62 (EXACT 0.62 -> accepted!)
    // - Item 2: title="Signal (Sub)", artist="", duration=170 -> 0.55 + 0.02 = 0.57 (< 0.62 -> rejected)
    let suggest_exact_62 = serde_json::json!({
        "data": [
            { "title_short": "Signal", "artist": { "name": "Other Band" }, "duration": 180.0 },
            { "title_short": "Signal (Sub)", "artist": { "name": "" }, "duration": 180.0, "isrc": "US6200000001" },
            { "title_short": "Signal (Sub)", "artist": { "name": "" }, "duration": 170.0 }
        ]
    })
    .to_string();
    let follow_up_ok = serde_json::json!({ "lyrics": "Found via suggest" }).to_string();

    let track = sample_track("Signal (Sub)", "Artist A");
    let query = track.to_search_query();

    // Verify exact 0.62 score via scorer
    let stub_62 = LyricDocument {
        id: Uuid::nil(),
        title: "Signal (Sub)".into(),
        artist: String::new(),
        source_name: "suggest".into(),
        lines: Vec::new(),
        timing: LyricTiming::Plain,
        album: None,
        duration: Some(180.0),
        track_identifier: None,
        isrc: None,
    };
    assert!((score_confidence(&query, &stub_62, None).total - 0.62).abs() < 1e-9);

    // Pair 1 ("Artist A"/"Signal (Sub)") -> 404;
    // Pair 2 ("Artist A"/"Signal") -> 404;
    // Pair 3 ("Artist"/"Signal") -> 404 (artist variant from TrackTextNormalizer.artistVariants);
    // Suggest (6s timeout) -> matches item 1 (0.92 > 0.85);
    // Suggest follow-up (7s timeout) -> Hit with suggestion's ISRC!
    let suggest_ranked = serde_json::json!({
        "data": [
            { "title_short": "Signal", "artist": { "name": "Artist A" }, "duration": 180.0, "isrc": "USFIRST00001" },
            { "title_short": "Signal (Sub)", "artist": { "name": "Artist A" }, "duration": 180.0, "isrc": "USBEST000002" },
            { "title_short": "Other", "artist": { "name": "Wrong" }, "duration": 180.0 }
        ]
    })
    .to_string();

    let transport = MockTransport::new(
        vec![
            status_resp(404),
            status_resp(404),
            status_resp(404),
            json_ok(&suggest_ranked),
            json_ok(&follow_up_ok),
        ],
        status_resp(404),
    );
    let provider = LyricsOvhProvider::new(
        true,
        transport.clone(),
        Arc::new(ProviderRateLimiter::new()),
    );
    let trace = provider.fetch_with_trace(&track, &query, None, None).await;
    match trace.outcome {
        ProviderFetchOutcome::Hit { document, .. } => {
            assert_eq!(document.isrc.as_deref(), Some("USBEST000002"));
            assert_eq!(document.lines[0].text, "Found via suggest");
        }
        other => panic!("expected suggest Hit, got {other:?}"),
    }

    let reqs = transport.requests();
    assert_eq!(reqs.len(), 5);
    assert_eq!(reqs[2].timeout, Duration::from_secs(7));
    assert!(reqs[2]
        .url
        .starts_with("https://api.lyrics.ovh/v1/Artist/Signal"));
    assert_eq!(reqs[3].timeout, Duration::from_secs(6));
    assert!(reqs[3]
        .url
        .starts_with("https://api.lyrics.ovh/suggest/Signal%20Artist%20A"));
    assert_eq!(reqs[4].timeout, Duration::from_secs(7));
    assert!(reqs[4]
        .url
        .starts_with("https://api.lyrics.ovh/v1/Artist%20A/Signal%20%28Sub%29"));

    // Verify just below 0.62 (0.57) produces "No confident suggestion"
    let suggest_below_62 = serde_json::json!({
        "data": [
            { "title_short": "Signal (Sub)", "artist": { "name": "" }, "duration": 170.0 }
        ]
    })
    .to_string();
    let t_sub = MockTransport::new(
        vec![
            status_resp(404),
            status_resp(404),
            status_resp(404),
            json_ok(&suggest_below_62),
        ],
        status_resp(404),
    );
    let p_sub = LyricsOvhProvider::new(true, t_sub, Arc::new(ProviderRateLimiter::new()));
    let sub_trace = p_sub.fetch_with_trace(&track, &query, None, None).await;
    assert_eq!(sub_trace.outcome, ProviderFetchOutcome::NotFound);
    assert_eq!(
        sub_trace.attempts.last().map(|a| a.outcome.as_str()),
        Some("No confident suggestion")
    );

    // Exact 0.62 boundary logs "Suggestion matched" (not "No confident suggestion")
    let t_eq = MockTransport::new(
        vec![
            status_resp(404),
            status_resp(404),
            status_resp(404),
            json_ok(&suggest_exact_62),
        ],
        status_resp(404),
    );
    let p_eq = LyricsOvhProvider::new(true, t_eq, Arc::new(ProviderRateLimiter::new()));
    let eq_trace = p_eq.fetch_with_trace(&track, &query, None, None).await;
    assert!(eq_trace
        .attempts
        .iter()
        .any(|a| a.query_kind == "Suggest" && a.outcome == "Suggestion matched"));
}

#[tokio::test]
async fn lyrics_ovh_handles_telugu_errors_empty_malformed_cancel_disabled_and_rate_limit() {
    // 1. Telugu title tries original + transliterated + spelling variant and observes 350ms spacing
    let te_track = RetrievalTrack {
        title: "సామజవరగమన".into(),
        artist: "Sid Sriram".into(),
        duration: 220.0,
        track_genre: Some("Telugu".into()),
        ..RetrievalTrack::default()
    };
    let t_te = MockTransport::new(
        vec![
            status_resp(404),
            json_ok("{\"lyrics\":\"   \"}"),
            json_ok("{bad json"),
            json_ok("{\"other\":true}"),
        ],
        status_resp(404),
    );
    let p_te = LyricsOvhProvider::new(true, t_te.clone(), Arc::new(ProviderRateLimiter::new()));
    let te_trace = p_te
        .fetch_with_trace(&te_track, &te_track.to_search_query(), Some("Telugu"), None)
        .await;
    assert_eq!(te_trace.outcome, ProviderFetchOutcome::NotFound);
    let te_reqs = t_te.requests();
    assert!(te_reqs.len() >= 3);
    assert!(te_reqs[0].url.contains("%E0%B0%B8"));
    assert!(te_reqs[1].url.contains("saamajavaragamana"));
    assert!(
        te_reqs[1].at.duration_since(te_reqs[0].at) >= Duration::from_millis(320),
        "expected ~350ms rate limit, got {:?}",
        te_reqs[1].at.duration_since(te_reqs[0].at)
    );
    assert!(te_reqs.last().unwrap().url.contains("/suggest/"));

    // 2. Network failures on all attempts surface TransientError("Lyrics.ovh network error")
    let t_net = MockTransport::new(vec![], network_err());
    let p_net = LyricsOvhProvider::new(true, t_net, Arc::new(ProviderRateLimiter::new()));
    let net_trace = p_net
        .fetch_with_trace(
            &sample_track("Song", "Artist"),
            &sample_track("Song", "Artist").to_search_query(),
            None,
            None,
        )
        .await;
    assert_eq!(
        net_trace.outcome,
        ProviderFetchOutcome::TransientError("Lyrics.ovh network error".to_string())
    );

    // 3. Disabled provider makes zero HTTP calls
    let t_off = MockTransport::new(vec![], network_err());
    let p_off = LyricsOvhProvider::new(false, t_off.clone(), Arc::new(ProviderRateLimiter::new()));
    assert!(!p_off.is_enabled());
    let off_trace = p_off
        .fetch_with_trace(
            &sample_track("Song", "Artist"),
            &sample_track("Song", "Artist").to_search_query(),
            None,
            None,
        )
        .await;
    assert_eq!(off_trace.outcome, ProviderFetchOutcome::NotFound);
    assert!(off_trace.attempts.is_empty());
    assert!(t_off.requests().is_empty());

    // 4. Pre-cancelled watch channel avoids HTTP calls and returns NotFound
    let (_tx, rx) = watch::channel(true);
    let t_cancel = MockTransport::new(vec![], network_err());
    let p_cancel =
        LyricsOvhProvider::new(true, t_cancel.clone(), Arc::new(ProviderRateLimiter::new()));
    let c_trace = p_cancel
        .fetch_with_trace(
            &sample_track("Song", "Artist"),
            &sample_track("Song", "Artist").to_search_query(),
            None,
            Some(&rx),
        )
        .await;
    assert_eq!(c_trace.outcome, ProviderFetchOutcome::NotFound);
    assert!(t_cancel.requests().is_empty());

    // 5. search() returns "(unsynced)" provider_name on Hit
    let ok_payload = serde_json::json!({ "lyrics": "Hello world" }).to_string();
    let t_search = MockTransport::new(vec![json_ok(&ok_payload)], status_resp(404));
    let p_search = LyricsOvhProvider::new(true, t_search, Arc::new(ProviderRateLimiter::new()));
    let results = p_search
        .search(&sample_track("Signal", "Artist A").to_search_query(), None)
        .await;
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].provider_name, "Lyrics.ovh (unsynced)");
}
