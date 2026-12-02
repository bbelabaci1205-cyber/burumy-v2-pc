// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Wake opener (step 11): opens sealed wake-ups and passes them to the push
//! gateway, so the delivery server never holds push tokens in the clear.
//!
//! Make a key once:   burumy-wake-opener keygen /etc/burumy/wake.key
//!   (prints the public key for the app's build settings, BURUMY_WAKE_PUB)
//! Run:  BURUMY_WAKE_ADDR=127.0.0.1:8092 BURUMY_WAKE_KEY_FILE=/etc/burumy/wake.key
//!       BURUMY_PUSH_GATEWAY_ADDR=127.0.0.1:8091 [BURUMY_WAKE_ALLOW_PLAIN=1] burumy-wake-opener
//! and start burumy-ds with BURUMY_PUSH_GATEWAY_ADDR=127.0.0.1:8092.
use burumy_ds::{opkey, wake::{WakeKey, serve_opener}};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("keygen") {
        opkey::keygen(args.get(2).expect("usage: burumy-wake-opener keygen <file>"));
        return;
    }
    let file = std::env::var("BURUMY_WAKE_KEY_FILE").expect("BURUMY_WAKE_KEY_FILE");
    let key = WakeKey::from_file_text(&std::fs::read_to_string(&file).expect("read key")).expect("bad key file");
    let addr = std::env::var("BURUMY_WAKE_ADDR").unwrap_or_else(|_| "127.0.0.1:8092".into());
    let up = std::env::var("BURUMY_PUSH_GATEWAY_ADDR").expect("BURUMY_PUSH_GATEWAY_ADDR");
    let plain = std::env::var("BURUMY_WAKE_ALLOW_PLAIN").is_ok_and(|v| v == "1");
    let l = tokio::net::TcpListener::bind(&addr).await.expect("bind");
    eprintln!("burumy-wake-opener on {addr} -> {up}");
    serve_opener(l, key, up, plain).await.expect("serve");
}
