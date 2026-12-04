// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! The relay's work (bin/relay.rs): one POST in, the same sealed bytes on
//! to the gateway, the sealed answer back. Only "message/ohttp-req" passes;
//! no client headers are copied (no X-Forwarded-For, cookies or agent).
use axum::{
    Router,
    body::Bytes,
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
    routing::post,
};

/// Biggest sealed call passed on (a media piece plus room to spare).
const MAX_CALL: usize = burumy_mls_proto::MAX_BLOB * 2 + 4096;

pub fn router(gateway: String) -> Router {
    let http = reqwest::Client::builder().timeout(std::time::Duration::from_secs(60)).build().expect("http client");
    Router::new()
        .route(
            "/",
            post(move |h: HeaderMap, body: Bytes| {
                let (http, gateway) = (http.clone(), gateway.clone());
                async move { pass(&http, &gateway, &h, body).await }
            }),
        )
        .layer(axum::extract::DefaultBodyLimit::max(MAX_CALL))
        .layer(axum::middleware::from_fn(cors))
}

pub async fn serve(l: tokio::net::TcpListener, gateway: String) -> std::io::Result<()> {
    axum::serve(l, router(gateway)).await
}

async fn pass(http: &reqwest::Client, gateway: &str, h: &HeaderMap, body: Bytes) -> axum::response::Response {
    if h.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()) != Some("message/ohttp-req") {
        return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response();
    }
    let Ok(r) = http.post(gateway).header("content-type", "message/ohttp-req").body(body).send().await else {
        return StatusCode::BAD_GATEWAY.into_response();
    };
    let status = r.status().as_u16();
    let Ok(back) = r.bytes().await else { return StatusCode::BAD_GATEWAY.into_response() };
    if status != 200 {
        return StatusCode::BAD_GATEWAY.into_response();
    }
    ([(header::CONTENT_TYPE, "message/ohttp-res")], back).into_response()
}

/// Browsers (the web app) call the relay from another site.
async fn cors(req: axum::extract::Request, next: axum::middleware::Next) -> axum::response::Response {
    use axum::http::{HeaderValue, Method};
    let pre = req.method() == Method::OPTIONS;
    let mut r = if pre { StatusCode::NO_CONTENT.into_response() } else { next.run(req).await };
    let h = r.headers_mut();
    h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    if pre {
        h.insert(header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static("POST"));
        h.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static("content-type"));
        h.insert(header::ACCESS_CONTROL_MAX_AGE, HeaderValue::from_static("86400"));
    }
    r
}
