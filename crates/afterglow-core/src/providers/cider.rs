use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tokio::sync::watch;

use crate::http::{read_bounded_response, MAX_PROVIDER_RESPONSE_BYTES};
use crate::matcher::{score_confidence, LyricsSearchQuery, LyricsSearchResult};
use crate::models::PlayerChoice;
use crate::parsers::{parse_ttml, ParseMetadata};

use super::{
    is_cancelled, url_encode_query_value, BoxFuture, ProviderFetchOutcome, RemoteLyricsProvider,
    RetrievalTrack,
};

pub const CIDER_PROVIDER_ID: &str = "cider";
pub const CIDER_DISPLAY_NAME: &str = "Cider Local API";
pub const CIDER_SOURCE_NAME: &str = "Cider TTML";
pub const CIDER_PRIORITY: i32 = 110;
pub const CIDER_ENDPOINT_URL: &str = "http://127.0.0.1:10767/api/v1/amapi/run-v3";
pub const CIDER_TIMEOUT: Duration = Duration::from_secs(4);
pub const CIDER_MAX_RETRIES: usize = 0;

/// Response from a single Cider local loopback POST request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CiderPostResponse {
    pub status_code: Option<u16>,
    pub body: Option<Vec<u8>>,
}

/// Scoped injectable POST transport abstraction for Cider's loopback endpoint.
/// Keeps accepted Subsystem 5 `http.rs` (GET-only) completely untouched.
pub trait CiderPostTransport: Send + Sync {
    fn post_json<'a>(
        &'a self,
        url: &'a str,
        app_token: &'a str,
        json_body: &'a str,
        timeout: Duration,
        cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, CiderPostResponse>;
}

/// Default `reqwest`-backed POST transport for `http://127.0.0.1:10767/api/v1/amapi/run-v3`.
#[derive(Clone)]
pub struct ReqwestCiderTransport {
    client: reqwest::Client,
}

impl ReqwestCiderTransport {
    pub fn new() -> Result<Self, reqwest::Error> {
        // Never proxy a locally configured app token or follow a redirect away
        // from the explicitly supported local Cider service.
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self { client })
    }
}

impl CiderPostTransport for ReqwestCiderTransport {
    fn post_json<'a>(
        &'a self,
        url: &'a str,
        app_token: &'a str,
        json_body: &'a str,
        timeout: Duration,
        cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, CiderPostResponse> {
        let client = self.client.clone();
        let url = url.to_string();
        let token = app_token.to_string();
        let body = json_body.to_string();
        Box::pin(async move {
            if is_cancelled(cancel) || url != CIDER_ENDPOINT_URL {
                return CiderPostResponse {
                    status_code: None,
                    body: None,
                };
            }
            let Ok(mut token_header) = reqwest::header::HeaderValue::from_str(&token) else {
                return CiderPostResponse {
                    status_code: None,
                    body: None,
                };
            };
            token_header.set_sensitive(true);
            let req = client
                .post(&url)
                .timeout(timeout)
                .header("apptoken", token_header)
                .header("content-type", "application/json")
                .body(body);
            let Ok(response) = req.send().await else {
                return CiderPostResponse {
                    status_code: None,
                    body: None,
                };
            };
            let status_code = Some(response.status().as_u16());
            let body = read_bounded_response(response, MAX_PROVIDER_RESPONSE_BYTES)
                .await
                .ok();
            CiderPostResponse { status_code, body }
        })
    }
}

/// Mirrors Swift `CiderLocalProvider` in `UniversalLyricsEngine.swift:602-694`.
///
/// Notes:
/// - Loopback POST only (`http://127.0.0.1:10767/api/v1/amapi/run-v3`), 4s timeout, no retries.
/// - Does NOT use `ProviderRateLimiter` (matching Swift).
/// - Maps all HTTP errors, network errors, malformed JSON, empty responses, and missing fields
///   to `ProviderFetchOutcome::NotFound` (never `TransientError`).
/// - Uses default `supports_synchronized_lyrics() -> true` and default `fetch_with_trace()`
///   (never exposes `app_token`).
pub struct CiderLocalProvider {
    app_token: String,
    transport: Arc<dyn CiderPostTransport>,
}

impl CiderLocalProvider {
    pub fn new(app_token: impl Into<String>, transport: Arc<dyn CiderPostTransport>) -> Self {
        Self {
            app_token: app_token.into(),
            transport,
        }
    }

    async fn storefront(
        &self,
        token: &str,
        cancel: Option<&watch::Receiver<bool>>,
    ) -> Option<String> {
        let json = self.amapi("/v1/me/storefront", token, cancel).await?;
        json.get("data")
            .and_then(|d| d.get("data"))
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|item| item.get("id"))
            .and_then(Value::as_str)
            .map(str::to_string)
    }

    async fn catalog_id(
        &self,
        title: &str,
        artist: &str,
        storefront: &str,
        token: &str,
        cancel: Option<&watch::Receiver<bool>>,
    ) -> Option<String> {
        let term = format!("{title} {artist}");
        let query = format!("term={}&types=songs&limit=1", url_encode_query_value(&term));
        let path = format!("/v1/catalog/{storefront}/search?{query}");
        let json = self.amapi(&path, token, cancel).await?;
        json.get("data")
            .and_then(|d| d.get("results"))
            .and_then(|r| r.get("songs"))
            .and_then(|s| s.get("data"))
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|item| item.get("id"))
            .and_then(Value::as_str)
            .map(str::to_string)
    }

    async fn amapi(
        &self,
        path: &str,
        token: &str,
        cancel: Option<&watch::Receiver<bool>>,
    ) -> Option<Value> {
        if is_cancelled(cancel) {
            return None;
        }
        let body = serde_json::json!({ "path": path }).to_string();
        let resp = self
            .transport
            .post_json(CIDER_ENDPOINT_URL, token, &body, CIDER_TIMEOUT, cancel)
            .await;
        if resp.status_code != Some(200) {
            return None;
        }
        let bytes = resp.body?;
        let value = serde_json::from_slice::<Value>(&bytes).ok()?;
        value.is_object().then_some(value)
    }
}

impl RemoteLyricsProvider for CiderLocalProvider {
    fn provider_id(&self) -> &'static str {
        CIDER_PROVIDER_ID
    }

    fn display_name(&self) -> &'static str {
        CIDER_DISPLAY_NAME
    }

    fn priority(&self) -> i32 {
        CIDER_PRIORITY
    }

    fn is_enabled(&self) -> bool {
        !self.app_token.trim().is_empty()
    }

    fn fetch<'a>(
        &'a self,
        track: &'a RetrievalTrack,
        query: &'a LyricsSearchQuery,
        cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, ProviderFetchOutcome> {
        Box::pin(async move {
            let token = self.app_token.trim();
            if token.is_empty() || is_cancelled(cancel) {
                return ProviderFetchOutcome::NotFound;
            }
            let Some(storefront) = self.storefront(token, cancel).await else {
                return ProviderFetchOutcome::NotFound;
            };
            let Some(song_id) = self
                .catalog_id(&query.title, &query.artist, &storefront, token, cancel)
                .await
            else {
                return ProviderFetchOutcome::NotFound;
            };

            for kind in ["syllable-lyrics", "lyrics"] {
                if is_cancelled(cancel) {
                    return ProviderFetchOutcome::NotFound;
                }
                let path = format!("/v1/catalog/{storefront}/songs/{song_id}/{kind}");
                let Some(json) = self.amapi(&path, token, cancel).await else {
                    continue;
                };
                let Some(ttml) = find_string("ttml", &json) else {
                    continue;
                };
                let meta = ParseMetadata {
                    title: &track.title,
                    artist: &track.artist,
                    source_name: CIDER_SOURCE_NAME,
                    album: (!track.album.is_empty()).then_some(track.album.as_str()),
                    duration: (track.duration > 0.0).then_some(track.duration),
                    track_identifier: track.track_identifier.as_deref(),
                    isrc: query.isrc.as_deref(),
                };
                let doc = parse_ttml(ttml, &meta);
                if !doc.lines.is_empty() {
                    let breakdown = score_confidence(query, &doc, None);
                    let confidence = breakdown.total;
                    return ProviderFetchOutcome::Hit {
                        document: doc,
                        confidence,
                        provider_id: CIDER_PROVIDER_ID.to_string(),
                        breakdown,
                    };
                }
            }
            ProviderFetchOutcome::NotFound
        })
    }

    fn search<'a>(
        &'a self,
        query: &'a LyricsSearchQuery,
        cancel: Option<&'a watch::Receiver<bool>>,
    ) -> BoxFuture<'a, Vec<LyricsSearchResult>> {
        Box::pin(async move {
            if !self.is_enabled() {
                return Vec::new();
            }
            let dummy = RetrievalTrack {
                player: PlayerChoice::Automatic,
                title: query.title.clone(),
                artist: query.artist.clone(),
                album: query.album.clone(),
                duration: query.duration.unwrap_or(0.0),
                track_identifier: None,
                isrc: query.isrc.clone(),
                track_genre: None,
            };
            if let ProviderFetchOutcome::Hit {
                document,
                confidence,
                ..
            } = self.fetch(&dummy, query, cancel).await
            {
                return vec![LyricsSearchResult {
                    document,
                    provider_name: CIDER_DISPLAY_NAME.to_string(),
                    confidence,
                }];
            }
            Vec::new()
        })
    }
}

/// Recursively searches JSON objects and arrays for the first string value stored under `key`
/// (mirrors Swift `CiderLocalProvider.findString(key:in:)`).
fn find_string<'a>(key: &str, value: &'a Value) -> Option<&'a str> {
    match value {
        Value::Object(map) => {
            if let Some(found) = map.get(key).and_then(Value::as_str) {
                return Some(found);
            }
            for child in map.values() {
                if let Some(found) = find_string(key, child) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(items) => {
            for child in items {
                if let Some(found) = find_string(key, child) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

#[cfg(test)]
mod security_tests {
    use super::*;

    #[tokio::test]
    async fn rejects_non_cider_destination_before_io() {
        let transport = ReqwestCiderTransport::new().unwrap();
        let response = transport
            .post_json(
                "http://127.0.0.1:1/unapproved",
                "synthetic-test-token",
                "{}",
                Duration::from_millis(50),
                None,
            )
            .await;
        assert_eq!(response.status_code, None);
        assert_eq!(response.body, None);
    }

    #[tokio::test]
    async fn local_redirect_is_not_followed() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = Vec::new();
            let mut chunk = [0; 256];
            while request.len() < 4096 && !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = stream.read(&mut chunk).unwrap();
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&chunk[..n]);
            }
            assert!(String::from_utf8_lossy(&request).contains("synthetic-test-token"));
            stream.write_all(format!("HTTP/1.1 307 Temporary Redirect\r\nLocation: http://{address}/unapproved\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).unwrap();
        });
        // The test uses the same private client on a random loopback port so
        // it cannot conflict with an installed Cider service.
        let transport = ReqwestCiderTransport::new().unwrap();
        let response = transport
            .client
            .post(format!("http://{address}/fixture"))
            .timeout(Duration::from_secs(2))
            .header("apptoken", "synthetic-test-token")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status().as_u16(), 307);
        server.join().unwrap();
    }
}
