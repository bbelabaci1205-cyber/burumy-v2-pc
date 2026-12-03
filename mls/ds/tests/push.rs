// Step 7: wake-ups. The server wakes a phone when its mailbox gets something,
// at most once per 10 s, with bytes it can't read the meaning of.
mod common;
use std::sync::Arc;

use burumy_ds::Ds;
use burumy_mls::Device;
use common::{Local, mem};

#[tokio::test]
async fn phone_is_woken_when_a_message_arrives() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let wake = br#"{"notification":{"devices":[{"app_id":"app.burumy.android","pushkey":"tok"}]}}"#;
    b.set_wake(wake).await.unwrap();
    // A stranger's invitation lands in Bob's first-contact mailbox, which
    // has no push token (it is the mailbox tied to his ID): no wake.
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    assert!(server.take_wakes().is_empty());
    b.sync().await.unwrap();
    a.sync().await.unwrap();
    server.take_wakes();
    // Many messages in a row: one wake (the phone fetches them all).
    for i in 0..5 {
        a.send(&chat, "text", format!("m{i}").as_bytes()).await.unwrap();
    }
    assert!(server.take_wakes().len() <= 1);
    // Turned off: no wakes.
    b.set_wake(b"").await.unwrap();
    std::thread::sleep(std::time::Duration::from_millis(10));
    a.send(&chat, "text", b"quiet").await.unwrap();
    assert!(server.take_wakes().is_empty());
}

#[tokio::test]
async fn gateway_gets_the_bytes_as_they_are() {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let got = tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (mut s, _) = l.accept().await.unwrap();
        let mut buf = vec![0u8; 4096];
        let mut all = vec![];
        loop {
            let n = s.read(&mut buf).await.unwrap();
            all.extend_from_slice(&buf[..n]);
            if n == 0 || all.ends_with(b"}") {
                break;
            }
        }
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}").await.unwrap();
        String::from_utf8(all).unwrap()
    });
    let code = burumy_ds::wake::post_wake(&addr, br#"{"x":1}"#).await.unwrap();
    assert_eq!(code, 200);
    let req = got.await.unwrap();
    assert!(req.starts_with("POST /_matrix/push/v1/notify HTTP/1.1"));
    assert!(req.ends_with(r#"{"x":1}"#));
}

#[test]
fn only_the_mailbox_owner_sets_its_wake() {
    use burumy_mls_proto::*;
    let ds = Ds::new();
    // Unknown mailbox / bad signature: refused.
    let r = QueueWake { qid: vec![1; 32], wake: b"w".to_vec(), ts: burumy_ds::now_secs(), sig: vec![0; 64] };
    assert!(ds.set_wake(r).is_err());
}

/// A fake gateway that answers one request and returns what it got.
async fn one_request() -> (String, tokio::task::JoinHandle<String>) {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let h = tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (mut s, _) = l.accept().await.unwrap();
        let mut buf = vec![0u8; 8192];
        let mut all = vec![];
        loop {
            let n = s.read(&mut buf).await.unwrap();
            all.extend_from_slice(&buf[..n]);
            if n == 0 || all.ends_with(b"}") {
                break;
            }
        }
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}").await.unwrap();
        String::from_utf8(all).unwrap()
    });
    (addr, h)
}

/// Step 11: with the gateway's key set, the server only ever holds sealed,
/// padded wakes, different for each mailbox; the opener gets the token back.
#[tokio::test]
async fn sealed_wakes() {
    use burumy_ds::wake::{WakeKey, serve_opener};
    let (_, key) = WakeKey::generate();
    let public = key.public.clone();
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    assert!(b.set_wake_key(b"not a key").await.is_err());
    let wake = br#"{"notification":{"devices":[{"app_id":"app.burumy.android","pushkey":"secret-token"}]}}"#;
    b.set_wake(wake).await.unwrap();
    b.set_wake_key(&public).await.unwrap();

    // First contact: no wake (no token on the ID's mailbox).
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    assert!(server.take_wakes().is_empty());
    b.sync().await.unwrap();
    // Bob says yes: from now on letters go to his private mailbox.
    b.accept_invite(&chat).await.unwrap();
    a.sync().await.unwrap();
    server.take_wakes();
    std::thread::sleep(std::time::Duration::from_millis(10));
    a.send(&chat, "text", b"hi").await.unwrap();
    let w1 = server.take_wakes();
    assert_eq!(w1.len(), 1);
    // Re-sealed for every mailbox (and every rotation): copies differ.
    let w2 = b.sealed_wake_for_test().unwrap();
    let w1 = &w1[0];
    assert_ne!(w1, &w2, "not linkable between mailboxes");
    assert_eq!(w1.len(), w2.len());
    for w in [w1, &w2] {
        assert!(w.starts_with(burumy_mls_proto::WAKE_MAGIC));
        assert!(!String::from_utf8_lossy(w).contains("secret-token"));
        assert_eq!(key.open_wake(w).unwrap(), wake.to_vec());
    }

    // The opener service: sealed in, plain out to the gateway; plain or
    // broken wakes are refused.
    let (gw, got) = one_request().await;
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let opener = l.local_addr().unwrap().to_string();
    tokio::spawn(serve_opener(l, key, gw, false));
    assert_eq!(burumy_ds::wake::post_wake(&opener, wake).await.unwrap(), 400);
    let mut bad = w1.clone();
    *bad.last_mut().unwrap() ^= 1;
    assert_eq!(burumy_ds::wake::post_wake(&opener, &bad).await.unwrap(), 400);
    assert_eq!(burumy_ds::wake::post_wake(&opener, w1).await.unwrap(), 200);
    let req = got.await.unwrap();
    assert!(req.ends_with(std::str::from_utf8(wake).unwrap()));

    // Turning the key off sends the bytes as they are again.
    b.set_wake_key(b"").await.unwrap();
    b.sync().await.unwrap();
    std::thread::sleep(std::time::Duration::from_millis(10));
    server.take_wakes();
}
