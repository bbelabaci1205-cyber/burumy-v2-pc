// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Oblivious HTTP relay (step 11), meant to be run by someone other than
//! the server's operator. It passes sealed calls on to the server's gateway
//! and sealed answers back, and keeps nothing: no logs, no addresses, and
//! it never tells the server where a call came from.
//! Run: BURUMY_RELAY_ADDR=127.0.0.1:8793 BURUMY_RELAY_GATEWAY=https://ds.example/v0/ohttp burumy-relay
#[tokio::main]
async fn main() {
    let addr = std::env::var("BURUMY_RELAY_ADDR").unwrap_or_else(|_| "127.0.0.1:8793".into());
    let gateway = std::env::var("BURUMY_RELAY_GATEWAY").expect("BURUMY_RELAY_GATEWAY");
    let l = tokio::net::TcpListener::bind(&addr).await.expect("bind");
    eprintln!("burumy-relay on {addr}");
    burumy_ds::relay::serve(l, gateway).await.expect("serve");
}
