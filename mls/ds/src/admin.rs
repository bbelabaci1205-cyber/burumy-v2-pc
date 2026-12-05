// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! 운영자 관리 페이지 (new engine): the web server around `oppage` (the
//! page itself, which also runs in the browser for the preview's 연습판).
//!
//! Sign-in: operator name + operator key + 6-digit phone code (ops.rs).
//! Run: `burumy-reports serve` (README in ds/src/bin/reports.rs). It
//! listens on 127.0.0.1 only by default; reach it through an SSH tunnel or
//! a private network (Tailscale) — never a public address.
use std::sync::Arc;

use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};

use crate::{Ds, now_secs, oppage};

pub use crate::oppage::{OpCfg as AdminCfg, esc, when};

type St = State<(Arc<Ds>, Arc<AdminCfg>)>;

/// Forms are small; anything bigger is refused before it is read.
const MAX_BODY: usize = 64 * 1024;

pub fn router(ds: Arc<Ds>, cfg: Arc<AdminCfg>) -> Router {
    Router::new().fallback(serve).layer(axum::extract::DefaultBodyLimit::max(MAX_BODY)).with_state((ds, cfg))
}

async fn serve(State((ds, cfg)): St, method: Method, uri: Uri, h: HeaderMap, body: Bytes) -> Response {
    let path = uri.path_and_query().map(|p| p.as_str().to_string()).unwrap_or_else(|| "/".into());
    let host = h.get(header::HOST).and_then(|v| v.to_str().ok()).map(str::to_string);
    let cookie = h.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).collect::<Vec<_>>().join("; ");
    let is_login = method == Method::POST && path == "/login";
    let r = tokio::task::spawn_blocking(move || {
        let req = oppage::Req { method: method.as_str(), path: &path, host: host.as_deref(), cookie: Some(&cookie), body: &body, now: now_secs() };
        oppage::handle(&ds, &cfg, &req)
    })
    .await;
    let Ok(r) = r else { return StatusCode::INTERNAL_SERVER_ERROR.into_response() };
    // Wrong log-ins answer slowly (one more brake on guessing).
    if is_login && r.set_cookie.is_none() {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    let mut res = (StatusCode::from_u16(r.status).unwrap_or(StatusCode::OK), r.body).into_response();
    let hs = res.headers_mut();
    for (k, v) in oppage::HEADERS {
        hs.insert(*k, HeaderValue::from_static(v));
    }
    if let Some(l) = r.location.and_then(|l| HeaderValue::from_str(&l).ok()) {
        hs.insert(header::LOCATION, l);
    }
    if let Some(c) = r.set_cookie.and_then(|c| HeaderValue::from_str(&c).ok()) {
        hs.insert(header::SET_COOKIE, c);
    }
    res
}

/// The trust service over HTTP with the operator key (TRUST_URL,
/// TRUST_OPERATOR_KEY). Called from the page's worker thread.
pub struct HttpTrust {
    url: String,
    key: String,
    client: reqwest::Client,
    rt: tokio::runtime::Handle,
}

impl HttpTrust {
    /// Call inside the tokio runtime.
    pub fn new(url: &str, key: &str) -> Self {
        HttpTrust {
            url: url.trim_end_matches('/').to_string(),
            key: key.to_string(),
            client: reqwest::Client::builder().timeout(std::time::Duration::from_secs(10)).build().expect("client"),
            rt: tokio::runtime::Handle::current(),
        }
    }
    fn call(&self, req: reqwest::RequestBuilder) -> Result<serde_json::Value, String> {
        self.rt.block_on(async {
            let r = req.header("x-operator-key", &self.key).send().await.map_err(|e| e.to_string())?;
            if !r.status().is_success() {
                return Err(format!("status {}", r.status()));
            }
            let b = r.bytes().await.map_err(|e| e.to_string())?;
            Ok(serde_json::from_slice(&b).unwrap_or(serde_json::Value::Null))
        })
    }
}

impl oppage::TrustLink for HttpTrust {
    fn get(&self, path: &str) -> Result<serde_json::Value, String> {
        self.call(self.client.get(format!("{}{path}", self.url)))
    }
    fn post(&self, path: &str, body: &serde_json::Value) -> Result<serde_json::Value, String> {
        self.call(self.client.post(format!("{}{path}", self.url)).json(body))
    }
}
