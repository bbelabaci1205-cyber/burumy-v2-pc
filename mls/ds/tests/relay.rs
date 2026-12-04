// Step 11: calls through an Oblivious HTTP relay (RFC 9458). The server
// answers the same; the relay passes only sealed bytes and none of the
// phone's headers.
use std::sync::{Arc, Mutex};

use burumy_ds::{Ds, http::serve_with_gateway, ohttp_gw, relay};
use burumy_mls::{Device, Event, HttpDs};

async fn listen() -> (tokio::net::TcpListener, String) {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    (l, base)
}

fn gateway() -> Arc<ohttp::Server> {
    let seed = burumy_ds::opkey::random32();
    Arc::new(ohttp_gw::from_file_text(&burumy_ds::opkey::hex(&seed)).unwrap())
}

#[tokio::test]
async fn chat_through_the_relay() {
    let gw = gateway();
    let keys = ohttp_gw::public_list(&gw);
    let (l, base) = listen().await;
    tokio::spawn(serve_with_gateway(l, Arc::new(Ds::new()), Some(gw)));
    let (rl, relay_url) = listen().await;
    tokio::spawn(relay::serve(rl, format!("{base}/v0/ohttp")));

    // The key config phones get in their build is the one the server serves.
    let served = reqwest::get(format!("{base}/v0/ohttp/keys")).await.unwrap().bytes().await.unwrap();
    assert_eq!(served.to_vec(), keys);

    // Alice goes through the relay; Bob talks to the server directly.
    let via = HttpDs::with_relay(&base, &relay_url, &keys).unwrap();
    let mut a = Device::create("alice", "phone", via, burumy_mls::Db::in_memory("t").unwrap()).await.unwrap();
    let mut b = Device::create("bob", "phone", HttpDs::new(&base), burumy_mls::Db::in_memory("t").unwrap()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    assert!(b.sync().await.unwrap().contains(&Event::Joined { chat: chat.clone() }));
    a.sync().await.unwrap();
    b.send(&chat, "text", b"hi alice").await.unwrap();
    let ev = a.sync().await.unwrap();
    assert!(ev.iter().any(|e| matches!(e, Event::Message { body, .. } if body == b"hi alice")));
    a.send(&chat, "text", b"hi bob").await.unwrap();
    let ev = b.sync().await.unwrap();
    assert!(ev.iter().any(|e| matches!(e, Event::Message { body, .. } if body == b"hi bob")));
    // A 150 KB file through the relay (pieces of 64 KB).
    let f: Vec<u8> = (0..150_000u32).map(|i| (i % 251) as u8).collect();
    let r = a.upload(&f).await.unwrap();
    assert_eq!(b.download(&r).await.unwrap(), f);
    // Server refusals come back as they are (same code as a direct call).
    {
        use burumy_mls::DsApi;
        let bad = || burumy_mls_proto::Fetch { qid: vec![7; 16], after: 0, ts: 0, sig: vec![0; 64] };
        let direct = HttpDs::new(&base).fetch(bad()).await.unwrap_err().code;
        let via = HttpDs::with_relay(&base, &relay_url, &keys).unwrap().fetch(bad()).await.unwrap_err().code;
        assert!(direct >= 400);
        assert_eq!(via, direct);
    }

    // Wrong key config: the call fails like a network problem, no crash.
    let other = ohttp_gw::public_list(&gateway());
    let wrong = HttpDs::with_relay(&base, &relay_url, &other).unwrap();
    assert!(Device::create("carol", "phone", wrong, burumy_mls::Db::in_memory("t").unwrap()).await.is_err());
    // Not a key config at all.
    assert!(HttpDs::with_relay(&base, &relay_url, b"junk").is_err());

    // The relay passes only sealed calls.
    let c = reqwest::Client::new();
    let r = c.post(&relay_url).header("content-type", "application/json").body("{}").send().await.unwrap();
    assert_eq!(r.status().as_u16(), 415);
    // Junk at the gateway: refused.
    let r = c.post(format!("{base}/v0/ohttp")).header("content-type", "message/ohttp-req").body(vec![1u8; 50]).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 400);
}

/// The relay copies none of the phone's headers to the server.
#[tokio::test]
async fn relay_sends_no_phone_headers() {
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let s2 = seen.clone();
    let (gl, gbase) = listen().await;
    let fake = axum::Router::new().route(
        "/g",
        axum::routing::post(move |h: axum::http::HeaderMap| {
            let s2 = s2.clone();
            async move {
                *s2.lock().unwrap() = h.keys().map(|k| k.to_string()).collect();
                "sealed-answer"
            }
        }),
    );
    tokio::spawn(async move { axum::serve(gl, fake).await.unwrap() });
    let (rl, relay_url) = listen().await;
    tokio::spawn(relay::serve(rl, format!("{gbase}/g")));
    let r = reqwest::Client::new()
        .post(&relay_url)
        .header("content-type", "message/ohttp-req")
        .header("x-forwarded-for", "10.1.2.3")
        .header("user-agent", "my-phone")
        .header("cookie", "a=b")
        .body("sealed")
        .send()
        .await
        .unwrap();
    assert_eq!(r.headers().get("content-type").unwrap(), "message/ohttp-res");
    assert_eq!(r.bytes().await.unwrap(), "sealed-answer");
    let h = seen.lock().unwrap().clone();
    for bad in ["x-forwarded-for", "user-agent", "cookie", "forwarded", "x-real-ip"] {
        assert!(!h.contains(&bad.to_string()), "relay passed {bad}: {h:?}");
    }
}
