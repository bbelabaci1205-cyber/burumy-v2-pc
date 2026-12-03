// The MLS transport end to end: two phones, our delivery server on a local
// port, everything through the Transport trait the engine uses.
use std::sync::Arc;

use serde_json::json;

use super::MlsTransport;
use crate::transport::{Membership, NewRoom, Transport, kinds};

async fn server() -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(burumy_ds::http::serve(l, Arc::new({ let d = burumy_ds::Ds::new(); d.test_world(); d })));
    base
}

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("burumy-engine-mls-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

async fn phone(base: &str, name: &str) -> MlsTransport {
    let t = MlsTransport::open(base, &dir(name), "pass").await.unwrap();
    t.register(name, "unused", None).await.unwrap();
    t
}

fn texts(b: &crate::transport::Batch) -> Vec<String> {
    b.rooms
        .values()
        .flatten()
        .filter(|e| e.kind == "m.room.message")
        .filter_map(|e| e.content["body"].as_str().map(str::to_string))
        .collect()
}

#[tokio::test]
async fn one_to_one_through_the_trait() {
    let base = server().await;
    let a = phone(&base, "alice").await;
    let b = phone(&base, "bob").await;
    let bob = b.user_id().unwrap();
    let room = a.create_dm(&bob).await.unwrap();

    b.next_batch(0).await.unwrap();
    assert!(b.has_room(&room));
    assert!(b.is_direct(&room).await.unwrap());
    assert_eq!(b.room_info(&room).unwrap().direct_targets, vec![a.user_id().unwrap()]);
    let who: Vec<String> = b.members(&room, &[Membership::Joined]).await.unwrap().iter().map(|m| m.user.to_string()).collect();
    assert_eq!(who.len(), 2);

    let id = a.send(&room, "m.room.message", json!({ "msgtype": "m.text", "body": "hi bob" })).await.unwrap();
    let got = b.next_batch(0).await.unwrap();
    assert_eq!(texts(&got), vec!["hi bob"]);
    let ev = Transport::event(&b, &room, &id).await.unwrap();
    assert_eq!(ev.sender, a.user_id().unwrap());
    assert!(ev.encrypted);

    // Room name is room state, readable locally on both sides.
    a.set_name(&room, "us two").await.unwrap();
    b.next_batch(0).await.unwrap();
    assert_eq!(b.room_info(&room).unwrap().name.as_deref(), Some("us two"));
    let st = b.state(&room, kinds::NAME, "").await.unwrap().unwrap();
    assert_eq!(st["content"]["name"], "us two");
}

#[tokio::test]
async fn reopen_keeps_the_phone() {
    let base = server().await;
    let d = dir("carol-reopen");
    let t = MlsTransport::open(&base, &d, "pass").await.unwrap();
    t.register("carol", "unused", None).await.unwrap();
    let dan = phone(&base, "dan").await;
    let room = t.create_room(NewRoom { name: Some("group".into()), invite: vec![dan.user_id().unwrap()], ..Default::default() }).await.unwrap();
    drop(t);

    let t = MlsTransport::open(&base, &d, "pass").await.unwrap();
    assert!(t.is_logged_in());
    assert!(t.has_room(&room));
    dan.next_batch(0).await.unwrap();
    dan.send(&room, "m.room.message", json!({ "msgtype": "m.text", "body": "still there?" })).await.unwrap();
    assert_eq!(texts(&t.next_batch(0).await.unwrap()), vec!["still there?"]);
}

#[tokio::test]
async fn find_people_by_exact_id_only() {
    let base = server().await;
    let a = phone(&base, "finder").await;
    let _b = phone(&base, "findme").await;
    let found = a.search_users("@findme", 10).await.unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0.localpart(), "findme");
    assert!(a.search_users("find", 10).await.unwrap().is_empty(), "no prefix search");
    assert!(a.search_users("nobody", 10).await.unwrap().is_empty());
    // Proof of who I am for our small services.
    assert_eq!(a.identity_token().await.unwrap().len(), 64);
    // Reports need the operator key in the build; without it they say so.
    let room = a.create_dm(&found[0].0).await.unwrap();
    let id = a.send(&room, "m.room.message", json!({ "msgtype": "m.text", "body": "x" })).await.unwrap();
    if option_env!("BURUMY_REPORT_PUB").is_none() {
        assert!(a.report(&room, &id, "spam").await.is_err());
    }
}
