use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use afterglow_core::cache::UniversalLyricsCache;
use afterglow_core::http::{HttpResponse, RetryConfig};
use afterglow_core::providers::musicbrainz::{
    MusicBrainzISRCEnricher, MUSICBRAINZ_DURATION_TOLERANCE_MS, MUSICBRAINZ_MAX_RETRIES,
    MUSICBRAINZ_NEGATIVE_TTL_SECS, MUSICBRAINZ_PROVIDER_ID, MUSICBRAINZ_RATE_LIMIT,
    MUSICBRAINZ_TIMEOUT, MUSICBRAINZ_USER_AGENT,
};
use afterglow_core::providers::{BoxFuture, HttpGetTransport, RetrievalTrack};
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

fn temp_cache(tag: &str) -> (PathBuf, Arc<UniversalLyricsCache>) {
    let dir = std::env::temp_dir().join(format!("afterglow_mb_{tag}_{}", Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("create temp dir");
    let cache = Arc::new(UniversalLyricsCache::new(dir.join("lyrics_cache_v2.json")));
    (dir, cache)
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

fn sample_track(title: &str, artist: &str, duration: f64) -> RetrievalTrack {
    RetrievalTrack {
        title: title.into(),
        artist: artist.into(),
        duration,
        ..RetrievalTrack::default()
    }
}

#[tokio::test]
async fn musicbrainz_extracts_valid_isrc_reuses_positive_cache_and_verifies_request() {
    assert_eq!(MUSICBRAINZ_MAX_RETRIES, 0);
    assert_eq!(MUSICBRAINZ_TIMEOUT, Duration::from_secs(4));
    assert_eq!(MUSICBRAINZ_RATE_LIMIT, Duration::from_millis(1050));
    assert_eq!(MUSICBRAINZ_NEGATIVE_TTL_SECS, 21_600.0);
    assert_eq!(MUSICBRAINZ_DURATION_TOLERANCE_MS, 6000.0);

    let (dir, cache) = temp_cache("valid");
    let payload = serde_json::json!({
        "recordings": [
            { "length": 180000.0, "isrcs": ["us-abc-26-00001", "USZZZ0000000"] }
        ]
    })
    .to_string();
    let transport = MockTransport::new(vec![json_ok(&payload)], status_resp(404));
    let enricher = MusicBrainzISRCEnricher::new(
        Arc::clone(&cache),
        transport.clone(),
        Arc::new(ProviderRateLimiter::new()),
    );

    let track = sample_track("Midnight City (Remastered 2011)", "A. R. Rahman", 180.0);
    let res = enricher
        .resolve_isrc_with_trace_at(&track, None, 100.0)
        .await;
    assert_eq!(res.isrc.as_deref(), Some("USABC2600001"));
    assert!(!res.is_transient_error);
    let attempt = res.attempt.expect("attempt logged");
    assert_eq!(attempt.provider_id, MUSICBRAINZ_PROVIDER_ID);
    assert_eq!(attempt.outcome, "Resolved ISRC");
    assert_eq!(attempt.http_status, Some(200));
    assert_eq!(attempt.result_count, 1);

    let reqs = transport.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].user_agent, MUSICBRAINZ_USER_AGENT);
    assert_eq!(reqs[0].max_retries, 0);
    assert_eq!(reqs[0].timeout, Duration::from_secs(4));
    assert!(reqs[0]
        .url
        .starts_with("https://musicbrainz.org/ws/2/recording/?"));
    assert!(reqs[0].url.contains("inc=isrcs"));
    assert!(reqs[0].url.contains("fmt=json"));
    assert!(reqs[0].url.contains("limit=3"));
    // Clean title + first artist variant without "." ("AR Rahman")
    assert!(reqs[0]
        .url
        .contains("recording%3A%22Midnight%20City%22%20AND%20artist%3A%22AR%20Rahman%22"));

    // Positive cache hit reuses shared UniversalLyricsCache without new HTTP request
    let cached = enricher
        .resolve_isrc_with_trace_at(&track, None, 101.0)
        .await;
    assert_eq!(cached.isrc.as_deref(), Some("USABC2600001"));
    assert_eq!(
        cached.attempt.as_ref().map(|a| a.outcome.as_str()),
        Some("Cached ISRC")
    );
    assert_eq!(
        cache.lookup_isrc(&track.identity()).as_deref(),
        Some("USABC2600001")
    );
    assert_eq!(transport.requests().len(), 1);

    // Existing track ISRC short-circuits without cache lookup or HTTP call
    let mut with_isrc = sample_track("Other", "Other Artist", 120.0);
    with_isrc.isrc = Some("gb-xyz-25-99999".into());
    let direct = enricher
        .resolve_isrc_with_trace_at(&with_isrc, None, 102.0)
        .await;
    assert_eq!(direct.isrc.as_deref(), Some("GBXYZ2599999"));
    assert!(direct.attempt.is_none());
    assert_eq!(transport.requests().len(), 1);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn musicbrainz_duration_boundaries_and_multiple_recordings() {
    let (dir, cache) = temp_cache("duration");

    // Multiple recordings: first lacks ISRC, second is outside tolerance (+6001 ms),
    // third is exactly +6000 ms (accepted!).
    let plus_exact = serde_json::json!({
        "recordings": [
            { "length": 180000.0 },
            { "length": 186001.0, "isrcs": ["USTOOOLD0001"] },
            { "length": 186000.0, "isrcs": ["USEXACTPLUS1"] }
        ]
    })
    .to_string();
    // Exactly -6000 ms (accepted!)
    let minus_exact = serde_json::json!({
        "recordings": [
            { "length": 173999.0, "isrcs": ["USTOOSHORT01"] },
            { "length": 174000.0, "isrcs": ["USEXACTMINUS"] }
        ]
    })
    .to_string();
    // All recordings outside tolerance -> No matching ISRC (not transient)
    let mismatch = serde_json::json!({
        "recordings": [
            { "length": 186001.0, "isrcs": ["USNOPE000001"] },
            { "length": 173999.0, "isrcs": ["USNOPE000002"] }
        ]
    })
    .to_string();

    let transport = MockTransport::new(
        vec![
            json_ok(&plus_exact),
            json_ok(&minus_exact),
            json_ok(&mismatch),
        ],
        status_resp(404),
    );
    let enricher =
        MusicBrainzISRCEnricher::new(cache, transport, Arc::new(ProviderRateLimiter::new()));

    let t1 = sample_track("Plus Six", "Artist A", 180.0);
    let r1 = enricher.resolve_isrc_with_trace_at(&t1, None, 100.0).await;
    assert_eq!(r1.isrc.as_deref(), Some("USEXACTPLUS1"));
    assert_eq!(r1.attempt.as_ref().map(|a| a.result_count), Some(3));

    let t2 = sample_track("Minus Six", "Artist B", 180.0);
    let r2 = enricher.resolve_isrc_with_trace_at(&t2, None, 100.0).await;
    assert_eq!(r2.isrc.as_deref(), Some("USEXACTMINUS"));

    let t3 = sample_track("Too Far", "Artist C", 180.0);
    let r3 = enricher.resolve_isrc_with_trace_at(&t3, None, 100.0).await;
    assert!(r3.isrc.is_none());
    assert!(!r3.is_transient_error);
    assert_eq!(
        r3.attempt.as_ref().map(|a| a.outcome.as_str()),
        Some("No matching ISRC")
    );

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn musicbrainz_negative_cache_expires_at_six_hours_and_skips_transient() {
    let (dir, cache) = temp_cache("negcache");
    let empty = serde_json::json!({ "recordings": [] }).to_string();
    let hit = serde_json::json!({
        "recordings": [{ "isrcs": ["USRECOVER001"] }]
    })
    .to_string();

    let transport = MockTransport::new(
        vec![
            status_resp(503),
            network_err(),
            json_ok(&empty),
            json_ok(&hit),
        ],
        json_ok(&empty),
    );
    let enricher = MusicBrainzISRCEnricher::new(
        cache,
        transport.clone(),
        Arc::new(ProviderRateLimiter::new()),
    );

    let track = sample_track("Signal", "Demo", 0.0);

    // 1. 503 is transient and MUST NOT populate negative cache
    let r503 = enricher
        .resolve_isrc_with_trace_at(&track, None, 1000.0)
        .await;
    assert!(r503.isrc.is_none());
    assert!(r503.is_transient_error);
    assert_eq!(
        r503.attempt.as_ref().map(|a| a.outcome.as_str()),
        Some("Rate limited (503)")
    );

    // 2. Network error is transient and MUST NOT populate negative cache
    let rnet = enricher
        .resolve_isrc_with_trace_at(&track, None, 1001.0)
        .await;
    assert!(rnet.isrc.is_none());
    assert!(rnet.is_transient_error);
    assert_eq!(
        rnet.attempt.as_ref().map(|a| a.outcome.as_str()),
        Some("Network timeout")
    );

    // 3. Ordinary empty recordings result IS cached negatively (non-transient)
    let rmiss = enricher
        .resolve_isrc_with_trace_at(&track, None, 1002.0)
        .await;
    assert!(rmiss.isrc.is_none());
    assert!(!rmiss.is_transient_error);
    assert_eq!(
        rmiss.attempt.as_ref().map(|a| a.outcome.as_str()),
        Some("No matching ISRC")
    );
    assert_eq!(transport.requests().len(), 3);

    // 4. Just before 6 hours (elapsed = 21599.9s): skipped via negative cache
    let rskip = enricher
        .resolve_isrc_with_trace_at(&track, None, 1002.0 + MUSICBRAINZ_NEGATIVE_TTL_SECS - 0.1)
        .await;
    assert!(rskip.isrc.is_none());
    assert!(!rskip.is_transient_error);
    assert_eq!(
        rskip.attempt.as_ref().map(|a| a.outcome.as_str()),
        Some("Skipped (recent miss)")
    );
    assert_eq!(transport.requests().len(), 3);

    // 5. At exactly 6 hours (elapsed == 21600.0s): negative cache expired, re-queries and resolves
    let rexp = enricher
        .resolve_isrc_with_trace_at(&track, None, 1002.0 + MUSICBRAINZ_NEGATIVE_TTL_SECS)
        .await;
    assert_eq!(rexp.isrc.as_deref(), Some("USRECOVER001"));
    assert!(!rexp.is_transient_error);
    assert_eq!(transport.requests().len(), 4);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn musicbrainz_handles_missing_isrc_invalid_json_telugu_cancel_and_rate_limit() {
    let (dir, cache) = temp_cache("misc");

    // 1. Telugu metadata transliterates base title, strips subtitle, and keeps primary artist
    let te_hit = serde_json::json!({
        "recordings": [{ "isrcs": ["INTELUGU0001"] }]
    })
    .to_string();
    let t_te = MockTransport::new(vec![json_ok(&te_hit)], status_resp(404));
    let limiter = Arc::new(ProviderRateLimiter::new());
    let e_te = MusicBrainzISRCEnricher::new(Arc::clone(&cache), t_te.clone(), Arc::clone(&limiter));
    let te_track = sample_track(
        "సామజవరగమన (From Ala Vaikunthapurramuloo)",
        "Sid Sriram",
        220.0,
    );
    let te_res = e_te.resolve_isrc_with_trace_at(&te_track, None, 50.0).await;
    assert_eq!(te_res.isrc.as_deref(), Some("INTELUGU0001"));
    let te_url = &t_te.requests()[0].url;
    assert!(te_url.contains("recording%3A%22saamajavaragamana%22"));
    assert!(te_url.contains("artist%3A%22Sid%20Sriram%22"));

    // 2. Two consecutive lookups for different uncached tracks observe >= ~1.05s rate limit
    let empty_payload = serde_json::json!({ "recordings": [] }).to_string();
    let t_rl = MockTransport::new(
        vec![json_ok("{bad json"), json_ok(&empty_payload)],
        status_resp(404),
    );
    let e_rl = MusicBrainzISRCEnricher::new(Arc::clone(&cache), t_rl.clone(), limiter);
    let r_bad = e_rl
        .resolve_isrc_with_trace_at(
            &sample_track("Bad Json Track", "Artist X", 120.0),
            None,
            60.0,
        )
        .await;
    assert!(!r_bad.is_transient_error);
    assert_eq!(
        r_bad.attempt.as_ref().map(|a| a.outcome.as_str()),
        Some("No ISRC")
    );
    let r_empty = e_rl
        .resolve_isrc_with_trace_at(&sample_track("Empty Track", "Artist Y", 120.0), None, 61.0)
        .await;
    assert!(!r_empty.is_transient_error);
    assert_eq!(
        r_empty.attempt.as_ref().map(|a| a.outcome.as_str()),
        Some("No matching ISRC")
    );
    let rl_reqs = t_rl.requests();
    assert_eq!(rl_reqs.len(), 2);
    assert!(
        rl_reqs[1].at.duration_since(rl_reqs[0].at) >= Duration::from_millis(1000),
        "expected MusicBrainz rate limit (~1.05s), got {:?}",
        rl_reqs[1].at.duration_since(rl_reqs[0].at)
    );

    // 3. Pre-cancelled skips HTTP request and returns (None, None, false)
    let (_tx, rx) = watch::channel(true);
    let t_cancel = MockTransport::new(vec![], network_err());
    let e_cancel = MusicBrainzISRCEnricher::new(
        Arc::clone(&cache),
        t_cancel.clone(),
        Arc::new(ProviderRateLimiter::new()),
    );
    let c_res = e_cancel
        .resolve_isrc_with_trace_at(
            &sample_track("Cancelled", "Artist Z", 100.0),
            Some(&rx),
            70.0,
        )
        .await;
    assert!(c_res.isrc.is_none());
    assert!(c_res.attempt.is_none());
    assert!(!c_res.is_transient_error);
    assert!(t_cancel.requests().is_empty());

    // 4. Empty title or artist returns (None, None, false) without HTTP call
    let empty_meta = e_cancel
        .resolve_isrc_with_trace_at(&sample_track("", "Artist Z", 100.0), None, 70.0)
        .await;
    assert!(empty_meta.isrc.is_none());
    assert!(empty_meta.attempt.is_none());
    assert!(!empty_meta.is_transient_error);

    // 5. Missing `isrcs` field returns No matching ISRC (not transient)
    let no_isrc_json = serde_json::json!({
        "recordings": [{ "length": 180000.0 }]
    })
    .to_string();
    let t_no = MockTransport::new(vec![json_ok(&no_isrc_json)], status_resp(404));
    let e_no = MusicBrainzISRCEnricher::new(cache, t_no, Arc::new(ProviderRateLimiter::new()));
    let no_res = e_no
        .resolve_isrc_with_trace_at(
            &sample_track("No ISRC Track", "Artist W", 180.0),
            None,
            80.0,
        )
        .await;
    assert!(no_res.isrc.is_none());
    assert!(!no_res.is_transient_error);
    assert_eq!(
        no_res.attempt.as_ref().map(|a| a.outcome.as_str()),
        Some("No matching ISRC")
    );

    let _ = fs::remove_dir_all(&dir);
}
