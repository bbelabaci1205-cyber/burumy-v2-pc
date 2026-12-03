// Step 5: the room layer (state, levels, delete for everyone, read marks,
// typing, to-device, join/leave lines).
mod common;
use std::sync::Arc;

use burumy_ds::Ds;
use burumy_mls::{Device, Event, Levels};
use common::{Local, mem};

async fn sync_all(ds: &mut [&mut Device<Local>]) -> Vec<Vec<Event>> {
    let mut out = vec![vec![]; ds.len()];
    for _ in 0..3 {
        for (i, d) in ds.iter_mut().enumerate() {
            out[i].append(&mut d.sync().await.unwrap());
        }
    }
    out
}

async fn three() -> (Device<Local>, Device<Local>, Device<Local>, String) {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob", "carol"]).await.unwrap();
    sync_all(&mut [&mut a, &mut b, &mut c]).await;
    (a, b, c, chat)
}

fn body(d: &Device<Local>, chat: &str, kind: &str, key: &str) -> Option<String> {
    d.state(chat, kind, key).unwrap().map(|m| String::from_utf8_lossy(&m.body).into_owned())
}

#[tokio::test]
async fn room_name_and_levels() {
    let (mut a, mut b, mut c, chat) = three().await;
    // Maker is 100, others 0; changing the name needs 50.
    assert_eq!(a.creator(&chat).unwrap(), "alice");
    assert_eq!(b.levels(&chat).unwrap().user("alice"), 100);
    a.send_state(&chat, "m.room.name", "", r#"{"name":"가족"}"#.as_bytes()).await.unwrap();
    sync_all(&mut [&mut a, &mut b, &mut c]).await;
    for d in [&a, &b, &c] {
        assert_eq!(body(d, &chat, "m.room.name", "").as_deref(), Some(r#"{"name":"가족"}"#));
    }
    // Bob may not.
    assert!(b.send_state(&chat, "m.room.name", "", br#"{"name":"bob's"}"#).await.is_err());
    // Bob's phone ignoring the rule: everyone else drops it and warns.
    b.send_unchecked(&chat, "m.room.name", Some(""), br#"{"name":"hacked"}"#).await.unwrap();
    let ev = sync_all(&mut [&mut a, &mut b, &mut c]).await;
    assert!(ev[0].iter().any(|e| matches!(e, Event::RuleBroken { by, .. } if by == "bob/phone")));
    assert_eq!(body(&a, &chat, "m.room.name", "").as_deref(), Some(r#"{"name":"가족"}"#));
    assert_eq!(body(&c, &chat, "m.room.name", "").as_deref(), Some(r#"{"name":"가족"}"#));

    // Alice makes Bob 50: now he can.
    let mut lv = a.levels(&chat).unwrap();
    lv.users.insert("bob".into(), 50);
    a.send_state(&chat, "m.room.power_levels", "", &serde_json::to_vec(&lv).unwrap()).await.unwrap();
    sync_all(&mut [&mut a, &mut b, &mut c]).await;
    b.send_state(&chat, "m.room.topic", "", r#"{"topic":"주말"}"#.as_bytes()).await.unwrap();
    sync_all(&mut [&mut a, &mut b, &mut c]).await;
    assert_eq!(body(&c, &chat, "m.room.topic", "").as_deref(), Some(r#"{"topic":"주말"}"#));

    // Bob (50) can't make himself 100, nor touch Alice (100).
    let mut up = lv.clone();
    up.users.insert("bob".into(), 100);
    assert!(b.send_state(&chat, "m.room.power_levels", "", &serde_json::to_vec(&up).unwrap()).await.is_err());
    let mut down = lv.clone();
    down.users.insert("alice".into(), 0);
    b.send_unchecked(&chat, "m.room.power_levels", Some(""), &serde_json::to_vec(&down).unwrap()).await.unwrap();
    sync_all(&mut [&mut a, &mut b, &mut c]).await;
    assert_eq!(c.levels(&chat).unwrap().user("alice"), 100);
    // He can give Carol up to his own level.
    let mut carol = lv.clone();
    carol.users.insert("carol".into(), 50);
    b.send_state(&chat, "m.room.power_levels", "", &serde_json::to_vec(&carol).unwrap()).await.unwrap();
    sync_all(&mut [&mut a, &mut b, &mut c]).await;
    assert_eq!(a.levels(&chat).unwrap().user("carol"), 50);
}

#[tokio::test]
async fn same_state_everywhere_whatever_order() {
    let (mut a, mut b, mut c, chat) = three().await;
    let mut lv: Levels = a.levels(&chat).unwrap();
    lv.users.insert("bob".into(), 50);
    a.send_state(&chat, "m.room.power_levels", "", &serde_json::to_vec(&lv).unwrap()).await.unwrap();
    sync_all(&mut [&mut a, &mut b, &mut c]).await;
    // Both change the topic before hearing each other.
    a.send_state(&chat, "m.room.topic", "", b"from alice").await.unwrap();
    b.send_state(&chat, "m.room.topic", "", b"from bob").await.unwrap();
    sync_all(&mut [&mut a, &mut b, &mut c]).await;
    let t = body(&a, &chat, "m.room.topic", "");
    assert!(t.is_some());
    assert_eq!(body(&b, &chat, "m.room.topic", ""), t);
    assert_eq!(body(&c, &chat, "m.room.topic", ""), t);
}

#[tokio::test]
async fn delete_for_everyone() {
    let (mut a, mut b, mut c, chat) = three().await;
    let mine = b.send(&chat, "m.room.message", b"oops").await.unwrap();
    let hers = a.send(&chat, "m.room.message", b"keep me").await.unwrap();
    sync_all(&mut [&mut a, &mut b, &mut c]).await;
    b.redact(&chat, &mine).await.unwrap();
    let ev = sync_all(&mut [&mut a, &mut b, &mut c]).await;
    assert!(ev[2].iter().any(|e| matches!(e, Event::Redacted { id, .. } if *id == mine)));
    for d in [&a, &b, &c] {
        let h = d.history(&chat, 0, 50).unwrap();
        let m = h.iter().find(|m| m.id == mine).unwrap();
        assert!(m.redacted && m.body.is_empty());
        assert_eq!(m.to_event().content, serde_json::json!({}));
    }
    // Bob (0) can't delete Alice's message; his phone cheating doesn't help.
    assert!(b.redact(&chat, &hers).await.is_err());
    let raw = serde_json::to_vec(&serde_json::json!({ "redacts": hers })).unwrap();
    b.send_unchecked(&chat, "m.room.redaction", None, &raw).await.unwrap();
    sync_all(&mut [&mut a, &mut b, &mut c]).await;
    let h = c.history(&chat, 0, 50).unwrap();
    assert_eq!(h.iter().find(|m| m.id == hers).unwrap().body, b"keep me");
    // Alice (100) can delete anyone's.
    let bobs = b.send(&chat, "m.room.message", b"rude").await.unwrap();
    sync_all(&mut [&mut a, &mut b, &mut c]).await;
    a.redact(&chat, &bobs).await.unwrap();
    sync_all(&mut [&mut a, &mut b, &mut c]).await;
    assert!(c.history(&chat, 0, 50).unwrap().iter().find(|m| m.id == bobs).unwrap().redacted);
}

#[tokio::test]
async fn read_marks_typing_to_device() {
    let (mut a, mut b, mut c, chat) = three().await;
    let id = a.send(&chat, "m.room.message", b"hi").await.unwrap();
    sync_all(&mut [&mut a, &mut b, &mut c]).await;
    b.typing(&chat, true).await.unwrap();
    b.mark_read(&chat, &id).await.unwrap();
    let ev = sync_all(&mut [&mut a, &mut b, &mut c]).await;
    assert!(ev[0].iter().any(|e| matches!(e, Event::Typing { from, on: true, .. } if from == "bob/phone")));
    assert!(ev[0].iter().any(|e| matches!(e, Event::ReadMark { user, id: i, .. } if user == "bob" && *i == id)));
    assert_eq!(a.read_marks(&chat).unwrap()["bob"].0, id);
    // Typing and read marks are not in history.
    assert!(a.history(&chat, 0, 50).unwrap().iter().all(|m| m.kind != "m.typing" && m.kind != "m.receipt"));

    a.send_to_device(&chat, "bob/phone", "call.key", b"k1").await.unwrap();
    let ev = sync_all(&mut [&mut a, &mut b, &mut c]).await;
    assert!(ev[1].iter().any(|e| matches!(e, Event::ToDevice { from, kind, body, .. } if from == "alice/phone" && kind == "call.key" && body == b"k1")));
    assert!(!ev[2].iter().any(|e| matches!(e, Event::ToDevice { .. })));
    assert!(a.send_to_device(&chat, "dave/phone", "x", b"").await.is_err());
}

#[tokio::test]
async fn join_and_leave_lines() {
    let (mut a, mut b, mut c, chat) = three().await;
    let lines = |d: &Device<Local>| -> Vec<(String, String)> {
        d.history(&chat, 0, 50)
            .unwrap()
            .into_iter()
            .filter(|m| m.kind == "m.room.member")
            .map(|m| (m.id, m.state_key.unwrap()))
            .collect()
    };
    // Bob and Carol joined: Alice has both lines, and each joiner has its own.
    let la = lines(&a);
    assert_eq!(la.len(), 2);
    assert!(lines(&b).iter().all(|l| la.contains(l)));
    assert_eq!(lines(&b).len(), 1);

    // Bob (level 0) may not remove Carol; his phone cheating gets a warning.
    assert!(b.remove(&chat, "carol").await.is_err());
    for (ch, _) in c.invites() {
        c.accept_invite(&ch).await.unwrap();
    }
    b.remove_unchecked(&chat, "carol").await.unwrap();
    let ev = sync_all(&mut [&mut a, &mut b, &mut c]).await;
    assert!(ev[0].iter().any(|e| matches!(e, Event::RuleBroken { by, .. } if by == "bob/phone")));
    assert!(ev[2].iter().any(|e| matches!(e, Event::Removed { .. })));
    // 실전 시험 2026-12-02 P1: Alice (the admin) undoes it: Carol is back
    // (no invitation to accept), Bob is out.
    let ev = sync_all(&mut [&mut a, &mut b, &mut c]).await;
    let _ = ev;
    let m = a.members(&chat).unwrap();
    assert!(m.iter().any(|x| x.starts_with("carol/")), "{m:?}");
    assert!(!m.iter().any(|x| x.starts_with("bob/")), "{m:?}");
    assert!(c.members(&chat).is_ok());
    assert!(c.invites().is_empty());
    assert!(b.members(&chat).is_err());
    // Leaving by choice is no warning.
    c.leave(&chat).await.unwrap();
    let ev = sync_all(&mut [&mut a]).await;
    assert!(!ev[0].iter().any(|e| matches!(e, Event::RuleBroken { .. })));
    let st = a.state(&chat, "m.room.member", "carol").unwrap().unwrap();
    assert_eq!(st.to_event().content["membership"], "leave");
}

#[tokio::test]
async fn many_added_at_once() {
    // 실전 시험 2026-12-02: welcome letters passed the server's size limit
    // at ~62 people. 90 at once now goes in parts, big welcomes via the
    // file store.
    let ds = Local(Arc::new(Ds::new()));
    ds.0.test_world();
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut others = vec![];
    for i in 0..90 {
        others.push(Device::create(&format!("u{i:02}"), "phone", ds.clone(), mem()).await.unwrap());
    }
    let chat = a.create_chat().await.unwrap();
    let names: Vec<String> = (0..90).map(|i| format!("u{i:02}")).collect();
    let who: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
    a.add(&chat, &who).await.unwrap();
    let mut joined = 0;
    for d in others.iter_mut() {
        d.sync().await.unwrap();
        for (ch, _) in d.invites() {
            d.accept_invite(&ch).await.unwrap();
        }
        if d.members(&chat).is_ok() {
            joined += 1;
        }
    }
    assert_eq!(joined, 90);
    a.sync().await.unwrap();
    assert_eq!(a.members(&chat).unwrap().len(), 91);
}

#[tokio::test]
async fn newcomer_gets_room_state() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let mut d = Device::create("dave", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.send_state(&chat, "m.room.name", "", b"club").await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    sync_all(&mut [&mut a, &mut b]).await;
    assert_eq!(body(&b, &chat, "m.room.name", "").as_deref(), Some("club"));
    let mut lv = b.levels(&chat).unwrap();
    assert_eq!(lv.user("alice"), 100);
    // Even after Alice (leaf 0) leaves, levels stay as set.
    lv.users.insert("bob".into(), 100);
    a.send_state(&chat, "m.room.power_levels", "", &serde_json::to_vec(&lv).unwrap()).await.unwrap();
    sync_all(&mut [&mut a, &mut b]).await;
    a.leave(&chat).await.unwrap();
    sync_all(&mut [&mut b]).await;
    b.add(&chat, &["dave"]).await.unwrap();
    sync_all(&mut [&mut b, &mut d]).await;
    assert_eq!(body(&d, &chat, "m.room.name", "").as_deref(), Some("club"));
    assert_eq!(d.levels(&chat).unwrap().user("bob"), 100);
    assert_eq!(d.creator(&chat).unwrap(), "alice");
}
