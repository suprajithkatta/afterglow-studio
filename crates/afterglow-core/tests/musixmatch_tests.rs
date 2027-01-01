use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use afterglow_core::http::{HttpResponse, RetryConfig};
use afterglow_core::matcher::LyricsSearchQuery;
use afterglow_core::models::{LyricTiming, PlayerChoice};
use afterglow_core::providers::musixmatch::{
    MusixmatchAPIProvider, MUSIXMATCH_DISPLAY_NAME, MUSIXMATCH_MAX_RETRIES, MUSIXMATCH_PRIORITY,
    MUSIXMATCH_PROVIDER_ID, MUSIXMATCH_TIMEOUT, MUSIXMATCH_USER_AGENT,
};
use afterglow_core::providers::{
    BoxFuture, HttpGetTransport, ProviderFetchOutcome, RemoteLyricsProvider, RetrievalTrack,
};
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

fn sample_track(title: &str, artist: &str, isrc: Option<&str>) -> RetrievalTrack {
    RetrievalTrack {
        player: PlayerChoice::Spotify,
        title: title.into(),
        artist: artist.into(),
        album: "EP".into(),
        duration: 185.0,
        track_identifier: Some("sp:42".into()),
        isrc: isrc.map(str::to_string),
        track_genre: None,
    }
}

#[tokio::test]
async fn musixmatch_verifies_constants_request_url_retry_timeout_and_success() {
    assert_eq!(MUSIXMATCH_PROVIDER_ID, "musixmatch");
    assert_eq!(MUSIXMATCH_DISPLAY_NAME, "Musixmatch API");
    assert_eq!(MUSIXMATCH_PRIORITY, 90);
    assert_eq!(MUSIXMATCH_MAX_RETRIES, 1);
    assert_eq!(MUSIXMATCH_TIMEOUT, Duration::from_secs(8));
    assert_eq!(MUSIXMATCH_USER_AGENT, "Afterglow/1.0 (macOS lyrics studio)");

    let body = serde_json::json!({
        "message": {
            "header": { "status_code": 200 },
            "body": {
                "lyrics": {
                    "lyrics_body": "First line\r\nSecond line\r\n  ******* This Lyrics is NOT for Commercial use *******\r\n(1409612345)"
                }
            }
        }
    })
    .to_string();
    let transport = MockTransport::new(vec![json_ok(&body)], status_resp(404));
    let provider = MusixmatchAPIProvider::new("  test-secret-key  ", transport.clone());

    assert_eq!(provider.provider_id(), "musixmatch");
    assert_eq!(provider.display_name(), "Musixmatch API");
    assert_eq!(provider.priority(), 90);
    assert!(!provider.supports_synchronized_lyrics());
    assert!(provider.is_enabled());

    let track = sample_track("Signal & Noise", "Artist A", Some("us-abc-26-00001"));
    let query = track.to_search_query();
    let trace = provider.fetch_with_trace(&track, &query, None, None).await;

    // Default fetch_with_trace must not leak the API key into diagnostics
    assert_eq!(trace.attempts.len(), 1);
    assert!(!trace.attempts[0].query_string.contains("test-secret-key"));
    assert_eq!(trace.attempts[0].query_kind, "ISRC + metadata");
    assert_eq!(trace.attempts[0].outcome, "Hit (plain)");

    match trace.outcome {
        ProviderFetchOutcome::Hit {
            document,
            confidence,
            provider_id,
            breakdown,
        } => {
            assert_eq!(provider_id, "musixmatch");
            assert_eq!(document.timing, LyricTiming::Plain);
            assert_eq!(document.source_name, "Musixmatch API");
            assert_eq!(document.title, "Signal & Noise");
            assert_eq!(document.artist, "Artist A");
            assert_eq!(document.album.as_deref(), Some("EP"));
            assert_eq!(document.duration, Some(185.0));
            assert_eq!(document.track_identifier.as_deref(), Some("sp:42"));
            // Preserves raw query.isrc verbatim (matching Swift line 589)
            assert_eq!(document.isrc.as_deref(), Some("us-abc-26-00001"));
            assert!(breakdown.isrc_match);
            assert_eq!(confidence, 1.0);
            assert_eq!(document.lines.len(), 3);
            assert_eq!(document.lines[0].text, "First line");
            assert_eq!(document.lines[1].text, "Second line");
            assert_eq!(document.lines[2].text, "(1409612345)");
        }
        other => panic!("expected Hit, got {other:?}"),
    }

    let reqs = transport.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].user_agent, MUSIXMATCH_USER_AGENT);
    assert_eq!(reqs[0].max_retries, 1);
    assert_eq!(reqs[0].timeout, Duration::from_secs(8));
    assert_eq!(
        reqs[0].url,
        "https://api.musixmatch.com/ws/1.1/matcher.lyrics.get?apikey=test-secret-key&q_track=Signal%20%26%20Noise&q_artist=Artist%20A&track_isrc=USABC2600001"
    );
}

#[tokio::test]
async fn musixmatch_omits_track_isrc_when_absent_and_handles_telugu_metadata() {
    let body = serde_json::json!({
        "message": {
            "header": { "status_code": 200 },
            "body": {
                "lyrics": {
                    "lyrics_body": "సామజవరగమన\nనీ కాళ్ళను పట్టుకు\n*******"
                }
            }
        }
    })
    .to_string();
    let transport = MockTransport::new(vec![json_ok(&body)], status_resp(404));
    let provider = MusixmatchAPIProvider::new("key123", transport.clone());

    let query = LyricsSearchQuery {
        title: "సామజవరగమన".into(),
        artist: "Sid Sriram".into(),
        album: String::new(),
        duration: Some(220.0),
        isrc: None,
    };
    let results = provider.search(&query, None).await;
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].provider_name, "Musixmatch API");
    assert_eq!(results[0].document.timing, LyricTiming::Plain);
    assert_eq!(results[0].document.lines.len(), 2);
    assert_eq!(results[0].document.lines[0].text, "సామజవరగమన");
    assert!(results[0].document.album.is_none());

    let url = &transport.requests()[0].url;
    assert!(!url.contains("track_isrc="));
    assert!(url.contains("q_track=%E0%B0%B8"));
    assert!(url.contains("q_artist=Sid%20Sriram"));
}

#[tokio::test]
async fn musixmatch_handles_empty_missing_watermark_only_and_instrumental() {
    let watermark_only = serde_json::json!({
        "message": {
            "header": { "status_code": 200 },
            "body": {
                "lyrics": {
                    "lyrics_body": "This Lyrics is NOT for Commercial use\n   ******* end"
                }
            }
        }
    })
    .to_string();
    let empty_lyrics = serde_json::json!({
        "message": {
            "header": { "status_code": 200 },
            "body": { "lyrics": { "lyrics_body": "   \n\t  " } }
        }
    })
    .to_string();
    let missing_body_field = serde_json::json!({
        "message": { "header": { "status_code": 200 }, "body": {} }
    })
    .to_string();
    let inner_404 = serde_json::json!({
        "message": {
            "header": { "status_code": 404 },
            "body": []
        }
    })
    .to_string();
    // Swift MusixmatchAPIProvider does not inspect `instrumental`; empty body -> NotFound
    let instrumental_empty = serde_json::json!({
        "message": {
            "header": { "status_code": 200 },
            "body": { "lyrics": { "instrumental": 1, "lyrics_body": "" } }
        }
    })
    .to_string();
    let bad_status_type = serde_json::json!({
        "message": {
            "header": { "status_code": "200" },
            "body": { "lyrics": { "lyrics_body": "hello" } }
        }
    })
    .to_string();

    let transport = MockTransport::new(
        vec![
            json_ok(&watermark_only),
            json_ok(&empty_lyrics),
            json_ok(&missing_body_field),
            json_ok(&inner_404),
            json_ok(&instrumental_empty),
            json_ok(&bad_status_type),
        ],
        status_resp(404),
    );
    let provider = MusixmatchAPIProvider::new("key123", transport);
    let track = sample_track("Song", "Artist", None);
    let query = track.to_search_query();

    for case in 0..6 {
        let outcome = provider.fetch(&track, &query, None).await;
        assert_eq!(
            outcome,
            ProviderFetchOutcome::NotFound,
            "case {case} should return NotFound"
        );
    }
}

#[tokio::test]
async fn musixmatch_handles_malformed_http_errors_network_cancel_and_blank_key() {
    // 1. Blank API key disables provider and performs zero requests
    let t_disabled = MockTransport::new(vec![], network_err());
    let disabled = MusixmatchAPIProvider::new("   \n ", t_disabled.clone());
    assert!(!disabled.is_enabled());
    let track = sample_track("Song", "Artist", None);
    let query = track.to_search_query();
    assert_eq!(
        disabled.fetch(&track, &query, None).await,
        ProviderFetchOutcome::NotFound
    );
    assert!(disabled.search(&query, None).await.is_empty());
    assert!(t_disabled.requests().is_empty());

    // 2. Malformed JSON, HTTP 404, HTTP 500, and empty 200 body return NotFound (not TransientError)
    let t_errs = MockTransport::new(
        vec![
            json_ok("{not json"),
            status_resp(404),
            status_resp(500),
            HttpResponse {
                data: None,
                status_code: Some(200),
                failed_network: false,
                retry_after: None,
            },
            network_err(),
            // Cancelled-style response from HttpRetryClient (status None, failed_network false)
            HttpResponse {
                data: None,
                status_code: None,
                failed_network: false,
                retry_after: None,
            },
        ],
        status_resp(404),
    );
    let provider = MusixmatchAPIProvider::new("key123", t_errs.clone());

    assert_eq!(
        provider.fetch(&track, &query, None).await,
        ProviderFetchOutcome::NotFound
    );
    assert_eq!(
        provider.fetch(&track, &query, None).await,
        ProviderFetchOutcome::NotFound
    );
    assert_eq!(
        provider.fetch(&track, &query, None).await,
        ProviderFetchOutcome::NotFound
    );
    assert_eq!(
        provider.fetch(&track, &query, None).await,
        ProviderFetchOutcome::NotFound
    );
    assert_eq!(
        provider.fetch(&track, &query, None).await,
        ProviderFetchOutcome::TransientError("Musixmatch network error".to_string())
    );
    assert_eq!(
        provider.fetch(&track, &query, None).await,
        ProviderFetchOutcome::NotFound
    );

    // 3. Pre-cancelled watch channel avoids any HTTP request
    let (_tx, rx) = watch::channel(true);
    let before = t_errs.requests().len();
    assert_eq!(
        provider.fetch(&track, &query, Some(&rx)).await,
        ProviderFetchOutcome::NotFound
    );
    assert_eq!(t_errs.requests().len(), before);
}
