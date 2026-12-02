// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Run: BURUMY_DS_ADDR=127.0.0.1:8790 BURUMY_DS_DB=/var/lib/burumy/ds.db [BURUMY_PUSH_GATEWAY_ADDR=127.0.0.1:8091] burumy-ds   (TLS goes in front: Caddy/nginx)
use std::sync::Arc;

#[tokio::main]
async fn main() {
    let addr = std::env::var("BURUMY_DS_ADDR").unwrap_or_else(|_| "127.0.0.1:8790".into());
    let l = tokio::net::TcpListener::bind(&addr).await.expect("bind");
    eprintln!("burumy-ds v0 on {addr}");
    let path = std::env::var("BURUMY_DS_DB").unwrap_or_else(|_| "burumy-ds.db".into());
    let ds = Arc::new(burumy_ds::Ds::open(std::path::Path::new(&path)).expect("database"));
    // Envelopes nobody picked up in 30 days are dropped (checked hourly).
    let d2 = ds.clone();
    tokio::spawn(async move {
        loop {
            let _ = d2.expire(30 * 24 * 3600);
            tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
        }
    });
    // Push wake-ups go to our gateway (BURUMY_PUSH_GATEWAY_ADDR, e.g. 127.0.0.1:8091).
    if let Ok(gw) = std::env::var("BURUMY_PUSH_GATEWAY_ADDR") {
        tokio::spawn(burumy_ds::wake::run(ds.clone(), gw));
    }
    axum::serve(l, burumy_ds::http::router(ds)).await.expect("serve");
}
