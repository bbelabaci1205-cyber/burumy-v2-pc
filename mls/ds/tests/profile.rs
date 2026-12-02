// Step 8: encrypted profiles (name, photo): only people I share a chat with
// can read mine; the server can't.
mod common;
use std::sync::Arc;

use burumy_ds::Ds;
use burumy_mls::Device;
use burumy_mls_proto::*;
use common::{Local, mem};

#[tokio::test]
async fn only_chat_partners_read_my_profile() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let mut d = Device::create("dave", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    b.sync().await.unwrap();
    a.sync().await.unwrap();

    let me = r#"{"name":"앨리스","bio":"hello"}"#.as_bytes();
    a.set_profile(me).await.unwrap();
    assert_eq!(a.profile("alice").await.unwrap().as_deref(), Some(me));
    b.sync().await.unwrap();
    assert_eq!(b.profile("alice").await.unwrap().as_deref(), Some(me));
    // Carol shares no chat with Alice: nothing.
    assert_eq!(c.profile("alice").await.unwrap(), None);
    // The server's copy is sealed and padded.
    let blob = server.profile_get(ProfileGet { user: "alice".into() }).unwrap().blob;
    assert!(!String::from_utf8_lossy(&blob).contains("앨리스"));
    assert_eq!((blob.len() - 12 - 16) % 1024, 0);

    // Bob's profile key reaches Alice too (he shares it on his next sync).
    b.set_profile(br#"{"name":"Bob"}"#).await.unwrap();
    a.sync().await.unwrap();
    assert_eq!(a.profile("bob").await.unwrap().as_deref(), Some(br#"{"name":"Bob"}"#.as_slice()));

    // Dave joins later: he gets Alice's key with the room state.
    a.add(&chat, &["dave"]).await.unwrap();
    d.sync().await.unwrap();
    assert_eq!(d.profile("alice").await.unwrap().as_deref(), Some(me));

    // Bob can't plant a fake key for Alice.
    b.sync().await.unwrap();
    b.send_unchecked(&chat, "burumy.profile_key", Some("alice"), &[7u8; 32]).await.unwrap();
    a.sync().await.unwrap();
    d.sync().await.unwrap();
    assert_eq!(d.profile("alice").await.unwrap().as_deref(), Some(me));
}

#[tokio::test]
async fn server_takes_profiles_only_from_the_owner() {
    let server = Arc::new(Ds::new());
    let _a = Device::create("alice", "phone", Local(server.clone()), mem()).await.unwrap();
    let put = |user: &str| ProfilePut { user: user.into(), blob: vec![1; 100], ts: burumy_ds::now_secs(), sig: vec![0; 64] };
    assert!(matches!(server.profile_put(put("alice")), Err(burumy_ds::DsError::Forbidden)));
    assert!(server.profile_put(put("nobody")).is_err());
}

/// Name, then photo, within the same second: both stay (the server keeps
/// only newer writes by second; the second one goes a second later).
#[tokio::test]
async fn two_changes_in_one_second_both_count() {
    let server = Arc::new(Ds::new());
    let mut a = Device::create("alice", "phone", Local(server.clone()), mem()).await.unwrap();
    a.set_profile(br#"{"name":"A"}"#).await.unwrap();
    a.set_profile(br#"{"name":"A","avatar_url":"x"}"#).await.unwrap();
    a.set_profile(br#"{"name":"B","avatar_url":"x"}"#).await.unwrap();
    assert_eq!(a.profile("alice").await.unwrap().as_deref(), Some(br#"{"name":"B","avatar_url":"x"}"#.as_slice()));
}
