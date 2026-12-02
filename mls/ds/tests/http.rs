// The same 1:1 flow over real HTTP (axum server on a local port).
use std::sync::Arc;

use burumy_ds::{Ds, http::router};
use burumy_mls::{Device, Event, HttpDs};

#[tokio::test]
async fn one_to_one_over_http() {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, router(Arc::new(Ds::new()))).await.unwrap() });
    let mut a = Device::create("alice", "phone", HttpDs::new(&base), burumy_mls::Db::in_memory("t").unwrap()).await.unwrap();
    let mut b = Device::create("bob", "phone", HttpDs::new(&base), burumy_mls::Db::in_memory("t").unwrap()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    assert!(b.sync().await.unwrap().contains(&Event::Joined { chat: chat.clone() }));
    a.sync().await.unwrap();
    a.send(&chat, "text", b"over http").await.unwrap();
    let ev = b.sync().await.unwrap();
    assert!(ev.iter().any(|e| matches!(e, Event::Message { body, .. } if body == b"over http")));
    // A 150 KB file over HTTP too.
    let f: Vec<u8> = (0..150_000u32).map(|i| (i % 251) as u8).collect();
    let r = a.upload(&f).await.unwrap();
    assert_eq!(b.download(&r).await.unwrap(), f);
}

async fn get(base: &str, path: &str) -> (u16, String) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let addr = base.trim_start_matches("http://");
    let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
    s.write_all(format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).await.unwrap();
    let code = out.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    (code, out.split("\r\n\r\n").nth(1).unwrap_or_default().to_string())
}

/// Our small services check who someone is like with Matrix OpenID.
#[tokio::test]
async fn identity_token_for_small_services() {
    use burumy_mls_proto::*;
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let ds = Arc::new(Ds::new());
    tokio::spawn(burumy_ds::http::serve(l, ds.clone()));
    let a = Device::create("alice", "phone", HttpDs::new(&base), burumy_mls::Db::in_memory("t").unwrap()).await.unwrap();
    let t = a.identity_token().await.unwrap();
    let (code, body) = get(&base, &format!("/_matrix/federation/v1/openid/userinfo?access_token={t}")).await;
    assert_eq!(code, 200);
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert!(v["sub"].as_str().unwrap().starts_with("@alice:"));
    // Unknown token: refused.
    assert_eq!(get(&base, "/_matrix/federation/v1/openid/userinfo?access_token=nope").await.0, 403);
    // Asking in someone else's name (not signed with their key): refused.
    let fake = IdToken { user: "alice".into(), ts: burumy_ds::now_secs(), sig: vec![0; 64] };
    assert!(ds.id_token(fake).is_err());
}
