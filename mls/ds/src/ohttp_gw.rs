// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Step 11: Oblivious HTTP (RFC 9458). Phones may wrap every call (Binary
//! HTTP, RFC 9292, sealed to this server's key) and send it through a relay
//! run by someone else. The relay sees the phone's network address but
//! only sealed bytes; this server opens the call and answers it, sealed
//! back, but sees only the relay's address. Suite: X-Wing (post-quantum,
//! like our envelopes), HKDF-SHA256, ChaCha20-Poly1305.
//!
//! The gateway answers the inner call with the same routes as a direct
//! one (`/v0/...`), so nothing else changes.
use std::sync::Arc;

use axum::{
    body::{Body, Bytes},
    http::{Request, StatusCode, header},
    response::{IntoResponse, Response},
};
use ohttp::{
    KeyConfig, SymmetricSuite,
    hpke::{Aead, Kdf, Kem},
};
use tower::ServiceExt;

/// Our key config id (phones carry the whole config in their build).
const KEY_ID: u8 = 1;

/// The gateway key: from 32 secret bytes (the key file, hex).
pub fn key_config(seed: &[u8]) -> Option<KeyConfig> {
    if seed.len() != 32 {
        return None;
    }
    KeyConfig::derive(KEY_ID, Kem::XWing, vec![SymmetricSuite::new(Kdf::HkdfSha256, Aead::ChaCha20Poly1305)], seed).ok()
}

/// Key file text (hex seed) -> gateway.
pub fn from_file_text(text: &str) -> Option<ohttp::Server> {
    let t = text.trim();
    if t.len() != 64 {
        return None;
    }
    let seed: Vec<u8> = (0..32).filter_map(|i| u8::from_str_radix(t.get(2 * i..2 * i + 2)?, 16).ok()).collect();
    ohttp::Server::new(key_config(&seed)?).ok()
}

/// What phones put in their build settings (BURUMY_OHTTP_KEYS, hex).
pub fn public_list(server: &ohttp::Server) -> Vec<u8> {
    KeyConfig::encode_list(&[server.config()]).unwrap_or_default()
}

/// `burumy-ds ohttp-keygen <file>`: write a new key file (mode 600) and
/// print the public key config for the app.
pub fn keygen(file: &str) {
    let seed = crate::opkey::random32();
    let text = crate::opkey::hex(&seed);
    crate::opkey::write_secret(file, &text);
    let s = from_file_text(&text).expect("key");
    println!("BURUMY_OHTTP_KEYS={}", crate::opkey::hex(&public_list(&s)));
}

fn bad() -> Response {
    StatusCode::BAD_REQUEST.into_response()
}

/// POST /v0/ohttp: open, answer with the inner routes, seal back.
pub async fn handle(gw: Arc<ohttp::Server>, inner: axum::Router, body: Bytes) -> Response {
    let Ok((plain, answer)) = gw.decapsulate(&body) else { return bad() };
    let mut c = std::io::Cursor::new(&plain[..]);
    let Ok(m) = bhttp::Message::read_bhttp::<_, std::io::Cursor<&[u8]>>(&mut c) else { return bad() };
    let (Some(method), Some(path)) = (m.control().method(), m.control().path()) else { return bad() };
    // Only our own calls (POST /v0/..., no other hosts or schemes).
    if method != b"POST" || !path.starts_with(b"/v0/") || path.starts_with(b"/v0/ohttp") {
        return bad();
    }
    let Ok(path) = std::str::from_utf8(path) else { return bad() };
    let Ok(req) = Request::post(path).header(header::CONTENT_TYPE, "application/json").body(Body::from(m.content().to_vec())) else {
        return bad();
    };
    let Ok(res) = inner.oneshot(req).await;
    let status = res.status().as_u16();
    let Ok(content) = axum::body::to_bytes(res.into_body(), burumy_mls_proto::MAX_BLOB * 2).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let Ok(code) = bhttp::StatusCode::try_from(status) else { return bad() };
    let mut out = bhttp::Message::response(code);
    out.put_header("content-type", "application/json");
    out.write_content(&content);
    let mut bytes = vec![];
    if out.write_bhttp(bhttp::Mode::KnownLength, &mut bytes).is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    match answer.encapsulate(&bytes) {
        Ok(sealed) => ([(header::CONTENT_TYPE, "message/ohttp-res")], sealed).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}
