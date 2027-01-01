//! HTTP access to the LTX API, with the retry rules from https://docs.ltx.io/errors.
use crate::{config, Error, Result};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;
use ureq::http::{Request, Response};
use ureq::{Agent, Body};

const ATTEMPTS: u32 = 5;
const MAX_RETRY_AFTER: u64 = 120;

pub struct Client {
    /// For the API only: follows no redirects, so the key cannot travel.
    api: Agent,
    /// For signed storage URLs. Never sees the key.
    pub(crate) storage: Agent,
    base: String,
    key: String,
    /// The test server on this machine: short waits, plain http allowed.
    pub(crate) local: bool,
}

/// Agent settings shared by both agents.
fn agent(api: bool) -> Agent {
    // ring keeps the build free of aws-lc's C/CMake toolchain.
    #[allow(deprecated)]
    let crypto = Arc::new(rustls::crypto::ring::default_provider());
    let tls = ureq::tls::TlsConfig::builder()
        .unversioned_rustls_crypto_provider(crypto)
        .build();
    let b = Agent::config_builder()
        .tls_config(tls)
        .user_agent(concat!("reelq/", env!("CARGO_PKG_VERSION")))
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(120)));
    if api {
        b.max_redirects(0)
            .timeout_global(Some(Duration::from_secs(180)))
            .build()
            .into()
    } else {
        b.build().into()
    }
}

impl Client {
    pub fn new(base: String, key: String) -> Self {
        Client {
            api: agent(true),
            storage: agent(false),
            local: config::is_loopback(&base),
            base,
            key,
        }
    }

    /// Client for the configured API address and key.
    pub fn from_config() -> Result<Self> {
        let (key, _) = config::api_key()?.ok_or_else(|| {
            Error::Auth(
                "no API key: create one at https://console.ltx.io/, then run `reelq auth set` \
                 or set LTX_API_KEY"
                    .into(),
            )
        })?;
        Ok(Self::new(config::api_base()?, key))
    }

    pub fn get(&self, path: &str) -> Result<Value> {
        self.call("GET", path, None, None)
    }

    pub fn post(&self, path: &str) -> Result<Value> {
        self.call("POST", path, None, None)
    }

    pub fn patch(&self, path: &str, body: &Value) -> Result<Value> {
        self.call("PATCH", path, Some(body), None)
    }

    pub fn delete(&self, path: &str) -> Result<Value> {
        self.call("DELETE", path, None, None)
    }

    /// Submit a job. Every attempt sends the same key and the same bytes, so at most one job runs.
    pub fn submit(&self, path: &str, body: &Value, idempotency_key: &str) -> Result<Value> {
        self.call("POST", path, Some(body), Some(idempotency_key))
    }

    fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        idempotency_key: Option<&str>,
    ) -> Result<Value> {
        let url = format!("{}{path}", self.base);
        let body = body.map(Value::to_string).unwrap_or_default();
        let mut attempt = 1;
        loop {
            let mut req = Request::builder()
                .method(method)
                .uri(&url)
                .header("Authorization", format!("Bearer {}", self.key));
            if !body.is_empty() {
                req = req.header("Content-Type", "application/json");
            }
            if let Some(k) = idempotency_key {
                req = req.header("Idempotency-Key", k);
            }
            // An empty body must not announce a chunked one.
            let sent = if body.is_empty() {
                let req = req.body(()).map_err(|e| Error::Other(e.to_string()))?;
                self.api.run(req)
            } else {
                let req = req
                    .body(body.clone())
                    .map_err(|e| Error::Other(e.to_string()))?;
                self.api.run(req)
            };
            let (error, wait) = match sent.map_err(|e| Error::Network(e.to_string())) {
                Ok(resp) => match self.read(resp) {
                    Ok(v) => return Ok(v),
                    Err((e, wait)) => (e, wait),
                },
                Err(e) => (e, None),
            };
            if !retryable(&error) || attempt >= ATTEMPTS {
                return Err(error);
            }
            std::thread::sleep(self.backoff(attempt, wait));
            attempt += 1;
        }
    }

    /// Decode a response; failures carry the server's Retry-After.
    fn read(&self, mut resp: Response<Body>) -> std::result::Result<Value, (Error, Option<u64>)> {
        let status = resp.status().as_u16();
        let wait = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()?.trim().parse().ok());
        let text = resp
            .body_mut()
            .read_to_string()
            .map_err(|e| (Error::Network(e.to_string()), None))?;
        let json: Option<Value> = serde_json::from_str(&text).ok();
        if (200..300).contains(&status) {
            return match json {
                Some(v) => Ok(v),
                None if text.trim().is_empty() => Ok(Value::Null),
                None => Err((
                    Error::Network("the API sent an unreadable reply".into()),
                    None,
                )),
            };
        }
        let detail = |k: &str| {
            json.as_ref()
                .and_then(|v| v["error"][k].as_str())
                .map(str::to_string)
        };
        let message = detail("message").unwrap_or_else(|| format!("HTTP {status}"));
        let error = match status {
            401 => Error::Auth(format!("the API key was rejected: {message}")),
            402 => Error::Funds(message),
            _ => Error::Api {
                status,
                kind: detail("type").unwrap_or_else(|| "api_error".into()),
                message,
            },
        };
        Err((error, wait))
    }

    /// Exponential backoff with up to 50 % jitter, or what the server asked for.
    pub(crate) fn backoff(&self, attempt: u32, retry_after: Option<u64>) -> Duration {
        if self.local {
            return Duration::from_millis(5);
        }
        let base = match retry_after {
            Some(s) => s.min(MAX_RETRY_AFTER) as f64,
            None => f64::from(1u32 << attempt.min(5)),
        };
        Duration::from_secs_f64(base * (1.0 + fastrand::f64() * 0.5))
    }

    /// Pause between status checks: 5 to 6 seconds, as the API documentation asks.
    pub fn poll_delay(&self) -> Duration {
        if self.local {
            Duration::from_millis(20)
        } else {
            Duration::from_secs_f64(5.0 + fastrand::f64())
        }
    }

    /// Storage addresses must use TLS.
    pub(crate) fn check_storage_url(&self, url: &str) -> Result<()> {
        if url.starts_with("https://") || (self.local && config::is_loopback(url)) {
            Ok(())
        } else {
            Err(Error::Other(
                "LTX returned a file address without https".into(),
            ))
        }
    }
}

fn retryable(e: &Error) -> bool {
    match e {
        Error::Network(_) => true,
        Error::Api { status, .. } => *status == 429 || *status >= 500,
        _ => false,
    }
}

/// True when a failed submission certainly created no job.
pub fn rejected(e: &Error) -> bool {
    match e {
        Error::Auth(_) | Error::Funds(_) => true,
        Error::Api { status, .. } => (400..500).contains(status),
        _ => false,
    }
}
