use std::future::Future;
use std::time::Duration;

use tokio::sync::watch;

/// Mirrors Swift `HTTPRetryClient.get(...)` return tuple `(data, statusCode, failedNetwork)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub data: Option<Vec<u8>>,
    pub status_code: Option<u16>,
    pub failed_network: bool,
    pub retry_after: Option<String>,
}

/// Request options matching Swift `HTTPRetryClient.get` defaults (`maxRetries: 2, timeout: 10s`).
#[derive(Debug, Clone)]
pub struct RetryConfig {
    pub max_retries: usize,
    pub timeout: Duration,
}

impl Default for RetryConfig {
    fn default() -> Self {
        Self {
            max_retries: 2,
            timeout: Duration::from_secs(10),
        }
    }
}

/// Returns true for HTTP status codes retried by Swift `HTTPRetryClient` (`429` or `500..=599`).
pub const fn is_retryable_status(status: u16) -> bool {
    status == 429 || (status >= 500 && status <= 599)
}

/// Mirrors Swift backoff calculation for HTTP retryable status codes:
/// `min(4.0, retryAfter ?? (0.35 * 2^attempt))`.
pub fn retry_delay_for_status(attempt: usize, retry_after_header: Option<&str>) -> Duration {
    let parsed_retry_after = retry_after_header
        .map(str::trim)
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|v| v.is_finite());
    let raw = parsed_retry_after.unwrap_or_else(|| 0.35 * 2.0_f64.powi(attempt as i32));
    let clamped = raw.clamp(0.0, 4.0);
    Duration::from_millis((clamped * 1000.0) as u64)
}

/// Mirrors Swift backoff calculation for transient network failures:
/// `0.35 * 2^attempt`.
pub fn retry_delay_for_network_error(attempt: usize) -> Duration {
    let secs = (0.35 * 2.0_f64.powi(attempt as i32)).max(0.0);
    Duration::from_millis((secs * 1000.0) as u64)
}

/// Executes retry logic using caller-supplied transport and sleep functions
/// so tests run deterministically without real sleeps or external network access.
pub async fn get_with_transport<T, TFut, S, SFut>(
    config: &RetryConfig,
    cancel: Option<&watch::Receiver<bool>>,
    mut transport: T,
    mut sleep_fn: S,
) -> HttpResponse
where
    T: FnMut(Duration) -> TFut,
    TFut: Future<Output = Result<HttpResponse, ()>>,
    S: FnMut(Duration) -> SFut,
    SFut: Future<Output = ()>,
{
    let is_cancelled = |rx: Option<&watch::Receiver<bool>>| rx.is_some_and(|r| *r.borrow());
    let mut attempt: usize = 0;

    loop {
        if is_cancelled(cancel) {
            return HttpResponse {
                data: None,
                status_code: None,
                failed_network: false,
                retry_after: None,
            };
        }

        match transport(config.timeout).await {
            Ok(resp) => {
                if let Some(status) = resp.status_code {
                    if is_retryable_status(status)
                        && attempt < config.max_retries
                        && !is_cancelled(cancel)
                    {
                        let delay = retry_delay_for_status(attempt, resp.retry_after.as_deref());
                        attempt += 1;
                        sleep_fn(delay).await;
                        continue;
                    }
                }
                return resp;
            }
            Err(()) => {
                if is_cancelled(cancel) {
                    return HttpResponse {
                        data: None,
                        status_code: None,
                        failed_network: false,
                        retry_after: None,
                    };
                }
                if attempt < config.max_retries {
                    let delay = retry_delay_for_network_error(attempt);
                    attempt += 1;
                    sleep_fn(delay).await;
                    continue;
                }
                return HttpResponse {
                    data: None,
                    status_code: None,
                    failed_network: true,
                    retry_after: None,
                };
            }
        }
    }
}

/// Real `reqwest`-backed HTTP client mirroring Swift `HTTPRetryClient`.
#[derive(Clone)]
pub struct HttpRetryClient {
    client: reqwest::Client,
}

// Provider URLs carry listening metadata and sometimes authentication query
// parameters. Follow only bounded same-origin HTTPS redirects.
fn same_https_origin(origin: &reqwest::Url, destination: &reqwest::Url) -> bool {
    origin.scheme() == "https"
        && destination.scheme() == "https"
        && origin.host() == destination.host()
        && origin.port_or_known_default() == destination.port_or_known_default()
        && destination.username().is_empty()
        && destination.password().is_none()
}

/// Provider JSON/TTML is small. Bound even chunked responses before parsing,
/// independently of Content-Length or the remote server's behavior.
pub(crate) const MAX_PROVIDER_RESPONSE_BYTES: usize = 8 * 1024 * 1024;

pub(crate) async fn read_bounded_response(
    mut response: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, ()> {
    if response
        .content_length()
        .is_some_and(|length| length > limit as u64)
    {
        return Err(());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| ())? {
        if chunk.len() > limit.saturating_sub(body.len()) {
            return Err(());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

impl HttpRetryClient {
    pub fn new() -> Result<Self, reqwest::Error> {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() < 5
                    && attempt
                        .previous()
                        .first()
                        .is_some_and(|origin| same_https_origin(origin, attempt.url()))
                {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            }))
            .build()?;
        Ok(Self { client })
    }

    pub async fn get(
        &self,
        url: &str,
        user_agent: &str,
        config: &RetryConfig,
        cancel: Option<&watch::Receiver<bool>>,
    ) -> HttpResponse {
        get_with_transport(
            config,
            cancel,
            |timeout| {
                let client = self.client.clone();
                let url = url.to_string();
                let ua = user_agent.to_string();
                async move {
                    let req = client
                        .get(&url)
                        .timeout(timeout)
                        .header(reqwest::header::USER_AGENT, ua)
                        .header(reqwest::header::ACCEPT, "application/json");
                    let response = req.send().await.map_err(|_| ())?;
                    let status_code = Some(response.status().as_u16());
                    let retry_after = response
                        .headers()
                        .get(reqwest::header::RETRY_AFTER)
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_string);
                    let bytes =
                        read_bounded_response(response, MAX_PROVIDER_RESPONSE_BYTES).await?;
                    Ok(HttpResponse {
                        data: Some(bytes),
                        status_code,
                        failed_network: false,
                        retry_after,
                    })
                }
            },
            tokio::time::sleep,
        )
        .await
    }
}

#[cfg(test)]
mod redirect_security_tests {
    use super::*;

    #[test]
    fn only_same_https_origin_redirects_are_permitted() {
        let origin =
            reqwest::Url::parse("https://provider.invalid/request?apikey=synthetic").unwrap();
        for allowed in [
            "https://provider.invalid/other",
            "https://provider.invalid:443/other",
        ] {
            assert!(same_https_origin(
                &origin,
                &reqwest::Url::parse(allowed).unwrap()
            ));
        }
        for disallowed in [
            "http://provider.invalid/other",
            "https://other.invalid/other",
            "https://provider.invalid:444/other",
            "https://user@provider.invalid/other",
            "https://provider.invalid.other.invalid/other",
        ] {
            assert!(!same_https_origin(
                &origin,
                &reqwest::Url::parse(disallowed).unwrap()
            ));
        }
    }
}

#[cfg(test)]
mod response_size_tests {
    use super::*;
    use std::io::{Read, Write};

    async fn response_with_wire_body(wire: &'static [u8], limit: usize) -> Result<Vec<u8>, ()> {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            socket
                .set_write_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = Vec::new();
            let mut buffer = [0; 256];
            while request.len() < 4096 && !request.ends_with(b"\r\n\r\n") {
                let n = socket.read(&mut buffer).unwrap_or(0);
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..n]);
            }
            let _ = socket.write_all(wire);
        });
        let response = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap()
            .get(format!("http://{address}/fixture"))
            .send()
            .await
            .unwrap();
        let result = read_bounded_response(response, limit).await;
        server.join().unwrap();
        result
    }

    #[tokio::test]
    async fn declared_size_is_bounded_before_buffering() {
        let ok = response_with_wire_body(
            b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\n1234",
            4,
        )
        .await;
        assert_eq!(ok.unwrap(), b"1234");
        let oversized = response_with_wire_body(
            b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\nConnection: close\r\n\r\n123456789",
            8,
        )
        .await;
        assert!(oversized.is_err());
    }

    #[tokio::test]
    async fn chunked_response_cannot_bypass_the_limit() {
        let wire = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n3\r\nabc\r\n3\r\ndef\r\n0\r\n\r\n";
        assert_eq!(response_with_wire_body(wire, 6).await.unwrap(), b"abcdef");
        assert!(response_with_wire_body(wire, 5).await.is_err());
    }
}
