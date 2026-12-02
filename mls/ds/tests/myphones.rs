// Step 8: my settings follow me to all my phones (hidden "my phones" chat).
mod common;
use std::sync::Arc;

use burumy_ds::Ds;
use burumy_mls::{Device, Event};
use common::{Local, mem};

async fn link(a: &mut Device<Local>, ds: &Local, name: &str) -> Device<Local> {
    let mut req = Device::link_request(ds).await.unwrap();
    let ds2 = match Device::finish_link(&mut req, ds.clone(), mem()).await.unwrap() {
        Ok(_) => panic!("too early"),
        Err(d) => d,
    };
    a.send_link(&req.qr, name).await.unwrap();
    let l = match Device::finish_link(&mut req, ds2, mem()).await.unwrap() {
        Ok(l) => l,
        Err(_) => panic!("link not received"),
    };
    a.sync().await.unwrap();
    l
}

#[tokio::test]
async fn settings_follow_me_to_my_new_phone() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    // The hidden chat is not in the chat list.
    assert!(a.chats().is_empty());
    let dm = a.create_chat().await.unwrap();
    a.add(&dm, &["bob"]).await.unwrap();
    b.sync().await.unwrap();
    a.set_my_data("folders", r#"["가족","일"]"#.as_bytes()).await.unwrap();
    a.set_my_chat_data(&dm, "muted", b"true").await.unwrap();
    assert_eq!(a.my_data("folders").as_deref(), Some(r#"["가족","일"]"#.as_bytes()));

    // New laptop: gets the settings with the old messages.
    let mut l = link(&mut a, &ds, "laptop").await;
    let ev = l.sync().await.unwrap();
    assert_eq!(ev.iter().filter(|e| matches!(e, Event::Joined { .. })).count(), 1, "only the real chat shows");
    assert_eq!(l.chats(), vec![dm.clone()]);
    assert_eq!(l.my_data("folders").as_deref(), Some(r#"["가족","일"]"#.as_bytes()));
    assert_eq!(l.my_chat_data(&dm, "muted").as_deref(), Some(b"true".as_slice()));

    // Changed on the laptop: the phone hears it.
    l.set_my_chat_data(&dm, "muted", b"false").await.unwrap();
    let ev = a.sync().await.unwrap();
    assert!(ev.contains(&Event::MyDataChanged { key: format!("{dm}/muted") }));
    assert_eq!(a.my_chat_data(&dm, "muted").as_deref(), Some(b"false".as_slice()));
    // Bob never sees any of it.
    let ev = b.sync().await.unwrap();
    assert!(!ev.iter().any(|e| matches!(e, Event::MyDataChanged { .. })));
    assert_eq!(b.chats(), vec![dm.clone()]);
}

#[tokio::test]
async fn a_chat_with_someone_else_is_never_my_settings_chat() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    // Bob marks a chat as "my phones" and adds Alice: Alice treats it as a
    // normal chat (creator is Bob), and it is not Bob's either once Alice is in.
    let c = b.create_chat().await.unwrap();
    b.send_state(&c, "burumy.self", "", b"{}").await.unwrap();
    b.add(&c, &["alice"]).await.unwrap();
    a.sync().await.unwrap();
    assert_eq!(a.chats(), vec![c.clone()]);
    assert!(b.chats().contains(&c));
    a.set_my_data("k", b"secret").await.unwrap();
    b.sync().await.unwrap();
    assert_eq!(b.my_data("k"), None);
}
