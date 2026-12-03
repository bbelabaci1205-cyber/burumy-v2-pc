// 2026-12-03: "PC에서 숨기기" per chat, "PC 지금 잠그기", "PC 연결 끊기".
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

fn texts(ev: &[Event], chat: &str) -> Vec<String> {
    ev.iter()
        .filter_map(|e| match e {
            Event::Message { chat: c, body, kind, .. } if c == chat && kind == "m.room.message" => Some(String::from_utf8_lossy(body).into_owned()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn chat_kept_off_my_pc() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let secret = a.create_chat().await.unwrap();
    a.add(&secret, &["bob"]).await.unwrap();
    let open = a.create_chat().await.unwrap();
    a.add(&open, &["bob"]).await.unwrap();
    b.sync().await.unwrap();
    for (c, _) in b.invites() {
        b.accept_invite(&c).await.unwrap();
    }
    let mut pc = link(&mut a, &ds, "pc1a2b3c").await;
    pc.sync().await.unwrap();
    b.sync().await.unwrap();
    assert!(pc.chats().contains(&secret));

    // The phone keeps `secret` off the PC (PC online: next sync).
    a.set_pc_hidden(&secret, true).await.unwrap();
    assert!(a.members(&secret).unwrap().iter().all(|m| !m.starts_with("alice/pc")));
    let ev = pc.sync().await.unwrap();
    assert!(ev.iter().any(|e| matches!(e, Event::Removed { chat } if *chat == secret)));
    assert!(!pc.chats().contains(&secret));
    assert!(pc.history(&secret, i64::MAX, 50).is_err());
    assert!(pc.chats().contains(&open));

    // Bob writes: the phone gets it, the PC never does.
    b.sync().await.unwrap();
    b.send(&secret, "m.room.message", b"for the phone only").await.unwrap();
    b.send(&open, "m.room.message", b"for both").await.unwrap();
    let pa = a.sync().await.unwrap();
    assert_eq!(texts(&pa, &secret), vec!["for the phone only"]);
    let pp = pc.sync().await.unwrap();
    assert!(texts(&pp, &secret).is_empty());
    assert_eq!(texts(&pp, &open), vec!["for both"]);
    // Bob adding me again doesn't bring my PC back for long.
    b.add(&secret, &["alice"]).await.ok();
    a.sync().await.unwrap();
    pc.sync().await.unwrap();
    a.sync().await.unwrap();
    assert!(a.members(&secret).unwrap().iter().all(|m| !m.starts_with("alice/pc")));
    assert!(!pc.chats().contains(&secret));

    // A second PC linked later doesn't get it either; a new phone does.
    let mut pc2 = link(&mut a, &ds, "pc9f8e7d").await;
    pc2.sync().await.unwrap();
    assert!(!pc2.chats().contains(&secret));
    let mut ph2 = link(&mut a, &ds, "tablet").await;
    ph2.sync().await.unwrap();
    assert!(ph2.chats().contains(&secret));

    // A PC can't undo it.
    assert!(pc.set_pc_hidden(&open, false).await.is_err());

    // Shown again: the PC comes back in.
    a.set_pc_hidden(&secret, false).await.unwrap();
    pc.sync().await.unwrap();
    assert!(pc.chats().contains(&secret));
}

#[tokio::test]
async fn lock_and_unlink_my_pc() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let dm = a.create_chat().await.unwrap();
    let mut pc = link(&mut a, &ds, "pc010203").await;
    pc.sync().await.unwrap();
    assert!(!pc.sync().await.unwrap().iter().any(|e| matches!(e, Event::LockNow)));
    assert_eq!(a.my_pcs(), vec!["pc010203".to_string()]);

    a.lock_my_pcs().await.unwrap();
    let ev = pc.sync().await.unwrap();
    assert_eq!(ev.iter().filter(|e| matches!(e, Event::LockNow)).count(), 1);
    // Once only.
    assert!(!pc.sync().await.unwrap().iter().any(|e| matches!(e, Event::LockNow)));
    // The phone itself never locks.
    assert!(!a.sync().await.unwrap().iter().any(|e| matches!(e, Event::LockNow)));

    // PC off while the phone unlinks it: it learns on its next sync.
    a.remove_my_phone("pc010203").await.unwrap();
    let ev = pc.sync().await.unwrap();
    assert!(ev.iter().any(|e| matches!(e, Event::Unlinked)));
    assert!(pc.chats().is_empty() || !pc.chats().contains(&dm));
    assert!(a.my_pcs().is_empty());
}
