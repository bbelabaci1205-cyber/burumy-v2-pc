// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Hands wake-ups to our push gateway (server/push-gateway, same machine or
//! private network). The bytes are what the phone set; today the app sets the
//! gateway's Matrix-style notify body ({"notification":{"devices":[{app_id,
//! pushkey}]}}), so the gateway needs no change. The gateway sends an EMPTY
//! push: no sender, no chat, no text.
//!
//! Sealed wakes (step 11): phones seal the bytes to the wake opener's key, so
//! this server stores and forwards only ciphertext. The opener (bin
//! `burumy-wake-opener`, `serve_opener` below) holds the key, opens and
//! passes the plain body to the gateway. Run it as its own service and point
//! BURUMY_PUSH_GATEWAY_ADDR of this server at it.
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// POST one wake to the gateway at `addr` (host:port, plain HTTP on a private
/// address). Returns the HTTP status.
pub async fn post_wake(addr: &str, body: &[u8]) -> std::io::Result<u16> {
    let mut s = tokio::net::TcpStream::connect(addr).await?;
    let head = format!(
        "POST /_matrix/push/v1/notify HTTP/1.1\r\nHost: {addr}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        if body.starts_with(burumy_mls_proto::WAKE_MAGIC) { "application/octet-stream" } else { "application/json" },
        body.len()
    );
    s.write_all(head.as_bytes()).await?;
    s.write_all(body).await?;
    let mut buf = vec![0u8; 512];
    let n = tokio::time::timeout(std::time::Duration::from_secs(10), s.read(&mut buf)).await.map_err(|_| std::io::ErrorKind::TimedOut)??;
    let line = String::from_utf8_lossy(&buf[..n]);
    Ok(line.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0))
}

/// Forever: every half second, send waiting wake-ups.
pub async fn run(ds: std::sync::Arc<crate::Ds>, addr: String) {
    loop {
        for w in ds.take_wakes() {
            if let Err(e) = post_wake(&addr, &w).await {
                eprintln!("wake: gateway unreachable: {e}");
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
}

// ---- wake opener ----

use burumy_mls_proto::{WAKE_INFO, WAKE_MAGIC};

pub use crate::opkey::OpKey as WakeKey;

impl crate::opkey::OpKey {
    /// The plain wake body inside a sealed wake.
    pub fn open_wake(&self, blob: &[u8]) -> Option<Vec<u8>> {
        self.open(WAKE_MAGIC, WAKE_INFO, blob)
    }
}

/// The opener as a service: takes wakes from the delivery server, opens the
/// sealed ones and hands the plain body to the gateway at `upstream`. Plain
/// (unsealed) wakes pass only if `allow_plain` (old app versions).
pub async fn serve_opener(l: tokio::net::TcpListener, key: WakeKey, upstream: String, allow_plain: bool) -> std::io::Result<()> {
    use axum::{body::Bytes, extract::State, http::StatusCode, routing::post};
    let st = std::sync::Arc::new((key, upstream, allow_plain));
    type St = State<std::sync::Arc<(WakeKey, String, bool)>>;
    async fn notify(State(st): St, body: Bytes) -> StatusCode {
        let (key, upstream, allow_plain) = &*st;
        let plain = if body.starts_with(burumy_mls_proto::WAKE_MAGIC) {
            match key.open_wake(&body) {
                Some(p) => p,
                None => return StatusCode::BAD_REQUEST,
            }
        } else if *allow_plain {
            body.to_vec()
        } else {
            return StatusCode::BAD_REQUEST;
        };
        match post_wake(upstream, &plain).await {
            Ok(c) => StatusCode::from_u16(c).unwrap_or(StatusCode::BAD_GATEWAY),
            Err(_) => StatusCode::BAD_GATEWAY,
        }
    }
    let app = axum::Router::new().route("/_matrix/push/v1/notify", post(notify)).with_state(st);
    axum::serve(l, app).await
}
