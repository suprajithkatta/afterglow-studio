use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use afterglow_core::matcher::LyricsSearchQuery;
use afterglow_core::models::{LyricTiming, PlayerChoice};
use afterglow_core::providers::cider::{
    CiderLocalProvider, CiderPostResponse, CiderPostTransport, CIDER_DISPLAY_NAME,
    CIDER_ENDPOINT_URL, CIDER_MAX_RETRIES, CIDER_PRIORITY, CIDER_PROVIDER_ID, CIDER_SOURCE_NAME,
    CIDER_TIMEOUT,
};
use afterglow_core::providers::{
    BoxFuture, ProviderFetchOutcome, RemoteLyricsProvider, RetrievalTrack,
};
use tokio::sync::watch;

#[derive(Debug, Clone)]
struct RecordedPost {
    url: String,
    app_token: String,
    json_body: String,
    timeout: Duration,
}

struct MockPostTransport {
    requests: Mutex<Vec<RecordedPost>>,
    responses: Mutex<VecDeque<CiderPostResponse>>,
    fallback: CiderPostResponse,
}

impl MockPostTransport {
    fn new(responses: Vec<CiderPostResponse>, fallback: CiderPostResponse) -> Arc<Self> {
        Arc::new(Self {
            requests: Mutex::new(Vec::new()),
            responses: Mutex::new(VecDeque::from(responses)),
            fallback,
        })
    }

    fn requests(&self) -> Vec<RecordedPost> {
        self.requests.lock().unwrap().clone()
    }
}

impl CiderPostTransport for MockPostTransport {
    fn post_json<'a>(
        &'a self,
        url: &'a str,
        app_token: &'a str,
        json_body: &'a str,
        timeout: Duration,
        _cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, CiderPostResponse> {
        self.requests.lock().unwrap().push(RecordedPost {
            url: url.to_string(),
            app_token: app_token.to_string(),
            json_body: json_body.to_string(),
            timeout,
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

fn json_ok(body: &str) -> CiderPostResponse {
    CiderPostResponse {
        status_code: Some(200),
        body: Some(body.as_bytes().to_vec()),
    }
}

fn status_err(code: u16) -> CiderPostResponse {
    CiderPostResponse {
        status_code: Some(code),
        body: None,
    }
}

fn network_err() -> CiderPostResponse {
    CiderPostResponse {
        status_code: None,
        body: None,
    }
}

fn storefront_json(storefront: &str) -> String {
    serde_json::json!({ "data": { "data": [{ "id": storefront }] } }).to_string()
}

fn search_json(song_id: &str) -> String {
    serde_json::json!({
        "data": { "results": { "songs": { "data": [{ "id": song_id }] } } }
    })
    .to_string()
}

const SYLLABLE_TTML: &str = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div><p begin="00:01.000" end="00:03.000"><span begin="00:01.000" end="00:01.500">Hel</span><span begin="00:01.500" end="00:02.000">lo </span><span begin="00:02.100" end="00:02.900">world</span></p></div></body></tt>"#;

const LINE_TTML: &str = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div><p begin="00:02.000" end="00:04.000">సామజవరగమన</p></div></body></tt>"#;

fn sample_track(title: &str, artist: &str, isrc: Option<&str>) -> RetrievalTrack {
    RetrievalTrack {
        player: PlayerChoice::Music,
        title: title.into(),
        artist: artist.into(),
        album: "Album".into(),
        duration: 210.0,
        track_identifier: Some("am:123".into()),
        isrc: isrc.map(str::to_string),
        track_genre: None,
    }
}

#[tokio::test]
async fn cider_verifies_loopback_post_request_body_timeout_no_retry_and_ttml_hit() {
    assert_eq!(CIDER_PROVIDER_ID, "cider");
    assert_eq!(CIDER_DISPLAY_NAME, "Cider Local API");
    assert_eq!(CIDER_SOURCE_NAME, "Cider TTML");
    assert_eq!(CIDER_PRIORITY, 110);
    assert_eq!(
        CIDER_ENDPOINT_URL,
        "http://127.0.0.1:10767/api/v1/amapi/run-v3"
    );
    assert_eq!(CIDER_TIMEOUT, Duration::from_secs(4));
    assert_eq!(CIDER_MAX_RETRIES, 0);

    let syllable_resp = serde_json::json!({
        "data": { "data": [{ "attributes": { "ttml": SYLLABLE_TTML } }] }
    })
    .to_string();
    let transport = MockPostTransport::new(
        vec![
            json_ok(&storefront_json("us")),
            json_ok(&search_json("999888")),
            json_ok(&syllable_resp),
        ],
        status_err(404),
    );
    let provider = CiderLocalProvider::new("  cider-secret-token  ", transport.clone());

    assert!(provider.supports_synchronized_lyrics());
    assert!(provider.is_enabled());
    assert_eq!(provider.priority(), 110);

    let track = sample_track("A+B Song", "Artist One", Some("US1234567890"));
    let query = track.to_search_query();
    let trace = provider.fetch_with_trace(&track, &query, None, None).await;

    // Default fetch_with_trace must not leak app token
    assert!(!trace.attempts[0]
        .query_string
        .contains("cider-secret-token"));
    assert_eq!(trace.attempts[0].outcome, "Hit (word)");

    match trace.outcome {
        ProviderFetchOutcome::Hit {
            document,
            provider_id,
            confidence,
            breakdown,
        } => {
            assert_eq!(provider_id, "cider");
            assert_eq!(document.source_name, "Cider TTML");
            assert_eq!(document.timing, LyricTiming::Word);
            assert_eq!(document.isrc.as_deref(), Some("US1234567890"));
            assert_eq!(document.album.as_deref(), Some("Album"));
            assert_eq!(document.track_identifier.as_deref(), Some("am:123"));
            assert!(breakdown.isrc_match);
            assert_eq!(confidence, 1.0);
            assert_eq!(document.lines.len(), 1);
            assert_eq!(document.lines[0].words.len(), 2);
            assert_eq!(document.lines[0].words[0].text, "Hello");
            assert_eq!(document.lines[0].words[1].text, "world");
        }
        other => panic!("expected Hit, got {other:?}"),
    }

    let reqs = transport.requests();
    assert_eq!(reqs.len(), 3);
    for req in &reqs {
        assert_eq!(req.url, "http://127.0.0.1:10767/api/v1/amapi/run-v3");
        assert_eq!(req.app_token, "cider-secret-token");
        assert_eq!(req.timeout, Duration::from_secs(4));
        // Strictly loopback — never external
        assert!(req.url.starts_with("http://127.0.0.1:10767/"));
    }
    assert_eq!(reqs[0].json_body, r#"{"path":"/v1/me/storefront"}"#);
    assert_eq!(
        reqs[1].json_body,
        r#"{"path":"/v1/catalog/us/search?term=A%2BB%20Song%20Artist%20One&types=songs&limit=1"}"#
    );
    assert_eq!(
        reqs[2].json_body,
        r#"{"path":"/v1/catalog/us/songs/999888/syllable-lyrics"}"#
    );
}

#[tokio::test]
async fn cider_falls_back_to_line_lyrics_and_handles_telugu_via_search() {
    let line_resp = serde_json::json!({
        "nested": [{ "ttml": LINE_TTML }]
    })
    .to_string();
    let transport = MockPostTransport::new(
        vec![
            json_ok(&storefront_json("in")),
            json_ok(&search_json("777")),
            // syllable-lyrics missing ttml -> falls back to lyrics
            json_ok("{}"),
            json_ok(&line_resp),
        ],
        status_err(404),
    );
    let provider = CiderLocalProvider::new("tok", transport.clone());
    let query = LyricsSearchQuery {
        title: "సామజవరగమన".into(),
        artist: "Sid Sriram".into(),
        album: String::new(),
        duration: Some(220.0),
        isrc: None,
    };

    let results = provider.search(&query, None).await;
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].provider_name, "Cider Local API");
    assert_eq!(results[0].document.source_name, "Cider TTML");
    assert_eq!(results[0].document.timing, LyricTiming::Line);
    assert_eq!(results[0].document.lines[0].text, "సామజవరగమన");

    let reqs = transport.requests();
    assert_eq!(reqs.len(), 4);
    assert!(reqs[1].json_body.contains("%E0%B0%B8"));
    assert_eq!(
        reqs[2].json_body,
        r#"{"path":"/v1/catalog/in/songs/777/syllable-lyrics"}"#
    );
    assert_eq!(
        reqs[3].json_body,
        r#"{"path":"/v1/catalog/in/songs/777/lyrics"}"#
    );
}

#[tokio::test]
async fn cider_maps_errors_empty_missing_malformed_instrumental_and_cancel_to_not_found() {
    let track = sample_track("Song", "Artist", None);
    let query = track.to_search_query();

    // 1. Blank token disables provider with 0 requests
    let t_off = MockPostTransport::new(vec![], network_err());
    let off = CiderLocalProvider::new("  \n ", t_off.clone());
    assert!(!off.is_enabled());
    assert_eq!(
        off.fetch(&track, &query, None).await,
        ProviderFetchOutcome::NotFound
    );
    assert!(off.search(&query, None).await.is_empty());
    assert!(t_off.requests().is_empty());

    // 2. HTTP error, network error, malformed JSON, and empty storefront all return NotFound with NO retry
    for resp in [
        status_err(500),
        status_err(404),
        network_err(),
        json_ok("{bad json"),
        json_ok("{}"),
        json_ok("[]"),
        CiderPostResponse {
            status_code: Some(200),
            body: None,
        },
    ] {
        let t = MockPostTransport::new(vec![resp], network_err());
        let p = CiderLocalProvider::new("tok", t.clone());
        assert_eq!(
            p.fetch(&track, &query, None).await,
            ProviderFetchOutcome::NotFound
        );
        // Strictly 1 request (no retries!)
        assert_eq!(t.requests().len(), 1);
    }

    // 3. Instrumental / empty TTML lines on both kinds return NotFound
    let empty_ttml = serde_json::json!({
        "data": { "ttml": "<tt><body><div></div></body></tt>", "instrumental": true }
    })
    .to_string();
    let t_inst = MockPostTransport::new(
        vec![
            json_ok(&storefront_json("us")),
            json_ok(&search_json("111")),
            json_ok(&empty_ttml),
            json_ok(&empty_ttml),
        ],
        status_err(404),
    );
    let p_inst = CiderLocalProvider::new("tok", t_inst.clone());
    assert_eq!(
        p_inst.fetch(&track, &query, None).await,
        ProviderFetchOutcome::NotFound
    );
    assert_eq!(t_inst.requests().len(), 4);

    // 4. Pre-cancelled watch channel avoids all HTTP requests
    let (_tx, rx) = watch::channel(true);
    let t_cancel = MockPostTransport::new(vec![], network_err());
    let p_cancel = CiderLocalProvider::new("tok", t_cancel.clone());
    assert_eq!(
        p_cancel.fetch(&track, &query, Some(&rx)).await,
        ProviderFetchOutcome::NotFound
    );
    assert!(t_cancel.requests().is_empty());
}
