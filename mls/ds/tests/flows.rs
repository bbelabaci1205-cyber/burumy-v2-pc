// End-to-end flows of milestone 1: 1:1, group, several phones per person,
// removal, two changes at once, and what the server can see.
mod common;
use std::sync::Arc;

use burumy_ds::Ds;
use burumy_mls::{Device, Event};
use common::{Local, mem};

fn texts(ev: &[Event]) -> Vec<(String, String)> {
    ev.iter()
        .filter_map(|e| match e {
            Event::Message { from, body, kind, .. } if kind != "m.room.member" => Some((from.clone(), String::from_utf8_lossy(body).into_owned())),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn one_to_one() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    let ev = b.sync().await.unwrap();
    assert!(ev.contains(&Event::Joined { chat: chat.clone() }));
    a.sync().await.unwrap(); // bob's Hello
    a.send(&chat, "text", "안녕 밥".as_bytes()).await.unwrap();

    // The server holds the envelope but can't read it.
    let stored = ds.0.audit_stored_envelopes();
    assert!(!stored.is_empty());
    for blob in &stored {
        let hay = String::from_utf8_lossy(blob);
        assert!(!hay.contains("안녕") && !hay.contains("alice") && !hay.contains("text"));
        assert!(!blob.windows(32).any(|w| hex_of(w) == chat), "chat handle visible to server");
    }

    let ev = b.sync().await.unwrap();
    assert_eq!(texts(&ev), vec![("alice/phone".into(), "안녕 밥".into())]);
    b.send(&chat, "text", b"hi alice").await.unwrap();
    let ev = a.sync().await.unwrap();
    assert_eq!(texts(&ev), vec![("bob/phone".into(), "hi alice".into())]);
    assert_eq!(a.chat_code(&chat).unwrap(), b.chat_code(&chat).unwrap());
    assert_eq!(a.members(&chat).unwrap(), vec!["alice/phone", "bob/phone"]);
}

fn hex_of(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[tokio::test]
async fn group_with_two_phones_and_removal() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a1 = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut a2 = Device::create_linked(&a1.link_secret(), "laptop", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a1.create_chat().await.unwrap();
    // My own laptop + two friends, in one change.
    a1.add(&chat, &["alice", "bob", "carol"]).await.unwrap();
    for d in [&mut a2, &mut b, &mut c] {
        assert!(d.sync().await.unwrap().contains(&Event::Joined { chat: chat.clone() }));
    }
    for _ in 0..2 {
        a1.sync().await.unwrap();
        a2.sync().await.unwrap();
        b.sync().await.unwrap();
        c.sync().await.unwrap();
    }
    assert_eq!(b.members(&chat).unwrap().len(), 4);

    c.send(&chat, "text", b"hello all").await.unwrap();
    for d in [&mut a1, &mut a2, &mut b] {
        assert_eq!(texts(&d.sync().await.unwrap()), vec![("carol/phone".into(), "hello all".into())]);
    }

    // Alice (laptop) removes Bob.
    a2.remove(&chat, "bob").await.unwrap();
    assert!(b.sync().await.unwrap().contains(&Event::Removed { chat: chat.clone() }));
    assert!(b.chats().is_empty());
    for d in [&mut a1, &mut c] {
        assert!(d.sync().await.unwrap().contains(&Event::MembersChanged { chat: chat.clone() }));
    }
    c.send(&chat, "text", b"bob is gone").await.unwrap();
    assert!(texts(&b.sync().await.unwrap()).is_empty());
    assert_eq!(texts(&a1.sync().await.unwrap()), vec![("carol/phone".into(), "bob is gone".into())]);
    assert_eq!(texts(&a2.sync().await.unwrap()), vec![("carol/phone".into(), "bob is gone".into())]);
    assert_eq!(a1.chat_code(&chat).unwrap(), c.chat_code(&chat).unwrap());
    assert_eq!(c.members(&chat).unwrap(), vec!["alice/laptop", "alice/phone", "carol/phone"]);
}

#[tokio::test]
async fn two_changes_at_once() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let _d = Device::create("dave", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob", "carol"]).await.unwrap();
    for _ in 0..2 {
        b.sync().await.unwrap();
        c.sync().await.unwrap();
        a.sync().await.unwrap();
    }
    let e0 = a.epoch(&chat).unwrap();
    // Bob changes keys; Carol hasn't seen it and adds Dave at the same epoch.
    b.update_keys(&chat).await.unwrap();
    c.add(&chat, &["dave"]).await.unwrap(); // gets 409, takes Bob's change, retries
    for _ in 0..2 {
        a.sync().await.unwrap();
        b.sync().await.unwrap();
        c.sync().await.unwrap();
    }
    assert_eq!(a.epoch(&chat).unwrap(), e0 + 2);
    assert_eq!(a.chat_code(&chat).unwrap(), b.chat_code(&chat).unwrap());
    assert_eq!(b.chat_code(&chat).unwrap(), c.chat_code(&chat).unwrap());
    assert_eq!(a.members(&chat).unwrap().len(), 4);
}

/// Put in a chat by someone else = an invitation: my phone stays quiet
/// there until I say yes; no = leave. (The app's "who may add me" setting
/// decides whether it is shown.)
#[tokio::test]
async fn invitations_wait_for_my_yes() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    b.sync().await.unwrap();
    assert_eq!(b.invites(), vec![(chat.clone(), "alice".to_string())]);
    // Messages still reach me (the app shows them after yes).
    a.send(&chat, "text", b"hi bob").await.unwrap();
    b.sync().await.unwrap();
    b.accept_invite(&chat).await.unwrap();
    assert!(b.invites().is_empty());
    a.sync().await.unwrap();
    b.send(&chat, "text", b"hi alice").await.unwrap();
    assert!(a.sync().await.unwrap().iter().any(|e| matches!(e, Event::Message { body, .. } if body == b"hi alice")));

    // Carol's group: Bob says no.
    let spam = c.create_chat().await.unwrap();
    c.add(&spam, &["bob"]).await.unwrap();
    b.sync().await.unwrap();
    assert_eq!(b.invites(), vec![(spam.clone(), "carol".to_string())]);
    b.leave(&spam).await.unwrap();
    assert!(b.invites().is_empty());
    assert!(!b.chats().contains(&spam));
    c.sync().await.unwrap();
    assert_eq!(c.members(&spam).unwrap(), vec!["carol/phone"]);
}
