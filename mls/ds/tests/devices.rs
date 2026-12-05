// Step 4: a new phone of mine (QR link), history for it, a lost phone.
mod common;
use std::sync::Arc;

use burumy_ds::Ds;
use burumy_mls::{Device, Event};
use common::{Local, mem};

fn bodies(ev: &[Event]) -> Vec<String> {
    ev.iter()
        .filter_map(|e| if let Event::Message { body, kind, .. } = e && kind != "m.room.member" { Some(String::from_utf8_lossy(body).into_owned()) } else { None })
        .collect()
}

async fn sync_all(ds: &mut [&mut Device<Local>]) {
    for _ in 0..3 {
        for d in ds.iter_mut() {
            d.sync().await.unwrap();
        }
    }
}

#[tokio::test]
async fn link_a_new_phone_with_qr() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let dm = a.create_chat().await.unwrap();
    a.add(&dm, &["bob"]).await.unwrap();
    let group = a.create_chat().await.unwrap();
    a.add(&group, &["bob", "carol"]).await.unwrap();
    sync_all(&mut [&mut a, &mut b, &mut c]).await;
    a.send(&dm, "text", b"old 1").await.unwrap();
    b.sync().await.unwrap();
    b.send(&dm, "text", b"old 2").await.unwrap();
    c.send(&group, "text", b"old group").await.unwrap();
    sync_all(&mut [&mut a, &mut b, &mut c]).await;

    // New laptop shows a QR; the phone scans it.
    let mut req = Device::link_request(&ds).await.unwrap();
    assert!(req.qr.starts_with("burumy-link:v2:"));
    assert!(req.qr.len() < 200, "short enough to scan: {}", req.qr.len());
    let ds2 = match Device::finish_link(&mut req, ds.clone(), mem()).await.unwrap() {
        Ok(_) => panic!("nothing was sent yet"),
        Err(ds2) => ds2,
    };
    a.send_link(&req.qr, "laptop").await.unwrap();
    let mut l = match Device::finish_link(&mut req, ds2, mem()).await.unwrap() {
        Ok(l) => l,
        Err(_) => panic!("link not received"),
    };
    assert_eq!(l.identity(), "alice/laptop");
    assert_eq!(l.identity_key(), a.identity_key());

    // The phone hears "done", adds the laptop to both chats, sends history.
    a.sync().await.unwrap();
    let ev = l.sync().await.unwrap();
    assert_eq!(ev.iter().filter(|e| matches!(e, Event::Joined { .. })).count(), 2);
    assert_eq!(ev.iter().filter(|e| matches!(e, Event::HistoryArrived { .. })).count(), 2);
    sync_all(&mut [&mut a, &mut b, &mut c, &mut l]).await;
    let h: Vec<String> = l.history(&dm, 0, 50).unwrap().into_iter().filter(|m| m.kind != "m.room.member").map(|m| String::from_utf8_lossy(&m.body).into_owned()).collect();
    assert_eq!(h, vec!["old 1", "old 2"]);
    assert_eq!(l.history(&group, 0, 50).unwrap().iter().filter(|m| m.kind != "m.room.member").count(), 1);
    // Join lines came along too (same ids as on the phone).
    assert_eq!(l.history(&group, 0, 50).unwrap().len(), a.history(&group, 0, 50).unwrap().len());

    // New messages reach the laptop, and the laptop can write.
    b.send(&dm, "text", b"new for both alice phones").await.unwrap();
    assert_eq!(bodies(&l.sync().await.unwrap()), vec!["new for both alice phones"]);
    assert_eq!(bodies(&a.sync().await.unwrap()), vec!["new for both alice phones"]);
    l.send(&group, "text", b"from the laptop").await.unwrap();
    assert_eq!(bodies(&c.sync().await.unwrap()), vec!["from the laptop"]);
    // History order: old (from the phone) before live.
    let h: Vec<String> = l.history(&dm, 0, 50).unwrap().into_iter().filter(|m| m.kind != "m.room.member").map(|m| String::from_utf8_lossy(&m.body).into_owned()).collect();
    assert_eq!(h, vec!["old 1", "old 2", "new for both alice phones"]);
    assert_eq!(b.members(&group).unwrap(), vec!["alice/laptop", "alice/phone", "bob/phone", "carol/phone"]);
}

#[tokio::test]
async fn remove_a_lost_phone() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut lost = Device::create_linked(&a.link_secret(), "old", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let chat = b.create_chat().await.unwrap();
    b.add(&chat, &["alice"]).await.unwrap();
    sync_all(&mut [&mut a, &mut lost, &mut b]).await;
    assert_eq!(b.members(&chat).unwrap().len(), 3);

    a.remove_my_phone("old").await.unwrap();
    assert!(lost.sync().await.unwrap().contains(&Event::Removed { chat: chat.clone() }));
    b.sync().await.unwrap();
    assert_eq!(b.members(&chat).unwrap(), vec!["alice/phone", "bob/phone"]);
    b.send(&chat, "text", b"lost phone can't read this").await.unwrap();
    assert!(bodies(&lost.sync().await.unwrap()).is_empty());
    assert_eq!(bodies(&a.sync().await.unwrap()), vec!["lost phone can't read this"]);
    // Gone from the phone book: a new chat with Alice adds only her phone.
    let chat2 = b.create_chat().await.unwrap();
    b.add(&chat2, &["alice"]).await.unwrap();
    assert_eq!(b.members(&chat2).unwrap(), vec!["alice/phone", "bob/phone"]);
}

#[tokio::test]
async fn leave_a_group_by_myself() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob", "carol"]).await.unwrap();
    sync_all(&mut [&mut a, &mut b, &mut c]).await;
    c.leave(&chat).await.unwrap();
    assert!(c.chats().is_empty());
    // Alice (first in the tree) carries out Carol's leaving on her next sync.
    a.sync().await.unwrap();
    b.sync().await.unwrap();
    assert_eq!(a.members(&chat).unwrap(), vec!["alice/phone", "bob/phone"]);
    assert_eq!(b.members(&chat).unwrap(), vec!["alice/phone", "bob/phone"]);
    b.send(&chat, "text", b"carol left").await.unwrap();
    assert_eq!(bodies(&a.sync().await.unwrap()), vec!["carol left"]);
    assert!(c.sync().await.unwrap().is_empty());
}

#[tokio::test]
async fn leaving_works_when_the_first_member_is_away() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob", "carol"]).await.unwrap();
    sync_all(&mut [&mut a, &mut b, &mut c]).await;
    c.leave(&chat).await.unwrap();
    // Alice is away; Bob writes: his phone first carries out the leaving.
    b.sync().await.unwrap();
    b.send(&chat, "text", b"hi").await.unwrap();
    assert_eq!(b.members(&chat).unwrap(), vec!["alice/phone", "bob/phone"]);
    let ev = a.sync().await.unwrap();
    assert_eq!(bodies(&ev), vec!["hi"]);
    assert_eq!(a.members(&chat).unwrap(), vec!["alice/phone", "bob/phone"]);
    assert_eq!(a.chat_code(&chat).unwrap(), b.chat_code(&chat).unwrap());
}

#[tokio::test]
async fn recover_with_the_code_after_losing_every_phone() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let dm = a.create_chat().await.unwrap();
    a.add(&dm, &["bob"]).await.unwrap();
    let group = b.create_chat().await.unwrap();
    b.add(&group, &["alice", "carol"]).await.unwrap();
    sync_all(&mut [&mut a, &mut b, &mut c]).await;
    let code = a.enable_recovery().await.unwrap();
    assert_eq!(code.len(), 39); // 8 groups of 4 + 7 dashes
    let bob_saw = b.safety_number("alice").unwrap();
    drop(a); // phone lost

    // Wrong code: nothing.
    assert!(Device::recover("0000-0000-0000-0000-0000-0000-0000-0000", "new", ds.clone(), mem()).await.is_err());
    let mut n = Device::recover(&code.to_lowercase(), "new", ds.clone(), mem()).await.unwrap();
    assert_eq!(n.identity(), "alice/new");
    // Bob and Carol's phones swap the old phone for the new one.
    sync_all(&mut [&mut b, &mut c, &mut n]).await;
    assert_eq!(n.chats().len(), 2);
    // Back in my own chats: no "invitation" questions.
    assert!(n.invites().is_empty());
    assert_eq!(b.members(&dm).unwrap(), vec!["alice/new", "bob/phone"]);
    assert_eq!(c.members(&group).unwrap(), vec!["alice/new", "bob/phone", "carol/phone"]);
    // Same identity key: no "key changed", same safety number.
    assert_eq!(b.safety_number("alice").unwrap(), bob_saw);
    b.send(&group, "text", b"welcome back").await.unwrap();
    assert_eq!(bodies(&n.sync().await.unwrap()), vec!["welcome back"]);
    n.send(&dm, "text", b"I'm back").await.unwrap();
    assert_eq!(bodies(&b.sync().await.unwrap()), vec!["I'm back"]);
}

#[tokio::test]
async fn a_new_recovery_code_cancels_the_old_one() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let old = a.enable_recovery().await.unwrap();
    let new = a.enable_recovery().await.unwrap();
    assert_ne!(old, new);
    assert!(Device::recover(&old, "x", ds.clone(), mem()).await.is_err());
    assert!(Device::recover(&new, "y", ds.clone(), mem()).await.is_ok());
}

// QR 새 기기 로그인 (2026-12-04): one QR lets one device in, once; an old
// photo of a QR, a made-up QR or a PC posing under a phone name is refused.
#[tokio::test]
async fn link_qr_rules() {
    use burumy_mls::{LINK_QR_SECS, LinkKind, LinkQr};
    let ds = Local(Arc::new(Ds::new()));
    let path = std::env::temp_dir().join(format!("burumy-linkqr-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let mut a = Device::create("alice", "phone", ds.clone(), burumy_mls::Db::open(&path, "p").unwrap()).await.unwrap();

    // Kind and time ride in the QR.
    let mut req = Device::link_request(&ds).await.unwrap();
    let now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let q = LinkQr::read(&req.qr, now()).unwrap();
    assert_eq!(q.kind, LinkKind::Phone);
    let pc = Device::link_request_as(&ds, LinkKind::Pc).await.unwrap();
    assert_eq!(LinkQr::read(&pc.qr, now()).unwrap().kind, LinkKind::Pc);

    // Too old (a screenshot from earlier) or from the future: refused.
    assert_eq!(LinkQr::read(&req.qr, q.made + LINK_QR_SECS + 121).err(), Some("link QR expired"));
    assert_eq!(LinkQr::read(&req.qr, q.made - 121).err(), Some("link QR expired"));
    assert!(LinkQr::read(&req.qr, q.made + LINK_QR_SECS).is_ok());
    // Old formats and junk: refused.
    for bad in ["", "hello", "burumy-link:v1:AAAA.10", "burumy-link:v0:{}", &req.qr.replace(".p.", ".x."), &format!("{}.9", req.qr)] {
        assert!(LinkQr::read(bad, now()).is_err(), "{bad}");
        assert!(a.send_link(bad, "d1").await.is_err(), "{bad}");
    }
    // A PC must get a PC name (so 'PC에서 숨기기' covers it).
    assert!(a.send_link(&pc.qr, "d1").await.is_err());
    // My own name or a name already in use: refused.
    assert!(a.send_link(&req.qr, "phone").await.is_err());

    // Once: the second scan of the same QR is refused.
    a.send_link(&req.qr, "d1").await.unwrap();
    assert!(a.send_link(&req.qr, "d2").await.is_err());
    let mut n = match Device::finish_link(&mut req, ds.clone(), mem()).await.unwrap() {
        Ok(n) => n,
        Err(_) => panic!("link not received"),
    };
    assert_eq!(n.identity(), "alice/d1");
    a.sync().await.unwrap();
    n.sync().await.unwrap();
    assert!(a.my_devices().contains(&"d1".to_string()));
    // Still refused after a restart of the old phone (kept in its state).
    drop(a);
    let mut a = Device::open(ds.clone(), burumy_mls::Db::open(&path, "p").unwrap()).unwrap().unwrap();
    assert!(a.send_link(&req.qr, "d3").await.is_err());
    let _ = std::fs::remove_file(&path);
}
