// Log-in with ID and password on a new phone (Eric 2026-12-02).
mod common;
use std::sync::Arc;

use burumy_ds::Ds;
use burumy_mls::login::login_key;
use burumy_mls::{Device, Error, Event};
use common::{Local, mem};

fn bodies(ev: &[Event]) -> Vec<String> {
    ev.iter()
        .filter_map(|e| if let Event::Message { body, kind, .. } = e && kind != "m.room.member" { Some(String::from_utf8_lossy(body).into_owned()) } else { None })
        .collect()
}

async fn sync_all(ds: &mut [&mut Device<Local>]) -> Vec<Event> {
    let mut all = vec![];
    for _ in 0..3 {
        for d in ds.iter_mut() {
            all.extend(d.sync().await.unwrap());
        }
    }
    all
}

async fn login(ds: &Local, user: &str, pw: &str, device: &str) -> Result<(Device<Local>, u8), Error> {
    Device::login(user, &login_key(user, pw).unwrap(), device, ds.clone(), mem()).await
}

#[tokio::test]
async fn log_in_on_a_new_phone_with_id_and_password() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bobby", "phone", ds.clone(), mem()).await.unwrap();
    let dm = a.create_chat().await.unwrap();
    a.add(&dm, &["bobby"]).await.unwrap();
    sync_all(&mut [&mut a, &mut b]).await;
    a.send(&dm, "text", b"before").await.unwrap();
    b.sync().await.unwrap();
    a.set_login_keys(vec![(login_key("alice", "burumy12").unwrap(), 0, vec![])]).await.unwrap();
    assert!(a.has_login());

    // Wrong password: nothing, one try fewer.
    assert!(matches!(login(&ds, "alice", "burumy13", "web").await, Err(Error::WrongPassword(9))));
    let (mut n, kind) = login(&ds, "alice", "burumy12", "web").await.unwrap();
    assert_eq!(kind, 0);
    assert_eq!(n.identity(), "alice/web");
    assert_eq!(n.identity_key(), a.identity_key());

    // My phone hears about it (the app warns me) and adds it, with history.
    let ev = a.sync().await.unwrap();
    assert!(ev.iter().any(|e| matches!(e, Event::PhoneJoined { device, kind: 0 } if device == "web")));
    let ev = sync_all(&mut [&mut a, &mut b, &mut n]).await;
    assert!(ev.iter().any(|e| matches!(e, Event::HistoryArrived { .. })));
    // Nobody dropped: both my phones are in the chat.
    assert_eq!(b.members(&dm).unwrap(), vec!["alice/phone", "alice/web", "bobby/phone"]);
    b.send(&dm, "text", b"hi both").await.unwrap();
    assert_eq!(bodies(&n.sync().await.unwrap()), vec!["hi both"]);
    assert_eq!(bodies(&a.sync().await.unwrap()), vec!["hi both"]);
    n.send(&dm, "text", b"from the web").await.unwrap();
    assert_eq!(bodies(&b.sync().await.unwrap()), vec!["from the web"]);
}

#[tokio::test]
async fn log_in_after_losing_the_phone() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bobby", "phone", ds.clone(), mem()).await.unwrap();
    let group = b.create_chat().await.unwrap();
    b.add(&group, &["alice"]).await.unwrap();
    a.set_profile(br#"{"name":"Alice"}"#).await.unwrap();
    sync_all(&mut [&mut a, &mut b]).await;
    a.set_login_keys(vec![(login_key("alice", "burumy12").unwrap(), 0, vec![])]).await.unwrap();
    drop(a); // phone lost

    let (mut n, _) = login(&ds, "alice", "burumy12", "new").await.unwrap();
    // My name still opens on the lone new phone (the copy carries the key).
    assert_eq!(n.profile("alice").await.unwrap().as_deref(), Some(&br#"{"name":"Alice"}"#[..]));
    // Bob's phone puts the new phone in (the old one stays until removed).
    sync_all(&mut [&mut b, &mut n]).await;
    assert_eq!(n.chats().len(), 1);
    assert!(b.members(&group).unwrap().contains(&"alice/new".to_string()));
    b.send(&group, "text", b"welcome").await.unwrap();
    assert_eq!(bodies(&n.sync().await.unwrap()), vec!["welcome"]);
}

#[tokio::test]
async fn hide_password_logs_in_without_the_hidden_chats() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bobby", "phone", ds.clone(), mem()).await.unwrap();
    let open = a.create_chat().await.unwrap();
    a.add(&open, &["bobby"]).await.unwrap();
    let secret = a.create_chat().await.unwrap();
    a.add(&secret, &["bobby"]).await.unwrap();
    sync_all(&mut [&mut a, &mut b]).await;
    a.set_login_keys(vec![
        (login_key("alice", "burumy12").unwrap(), 0, vec![]),
        (login_key("alice", "hide2024").unwrap(), 1, vec![secret.clone()]),
    ])
    .await
    .unwrap();

    let (mut n, kind) = login(&ds, "alice", "hide2024", "web").await.unwrap();
    assert_eq!(kind, 1);
    let ev = sync_all(&mut [&mut a, &mut b, &mut n]).await;
    assert!(ev.iter().any(|e| matches!(e, Event::PhoneJoined { kind: 1, .. })));
    assert_eq!(n.chats(), vec![open.clone()]);
    assert!(!b.members(&secret).unwrap().contains(&"alice/web".to_string()));
    assert!(b.members(&open).unwrap().contains(&"alice/web".to_string()));
}

#[tokio::test]
async fn ten_wrong_tries_lock_until_my_phone_puts_again() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    // Nothing put up yet: 404.
    assert!(matches!(login(&ds, "alice", "burumy12", "x").await, Err(Error::Ds(e)) if e.code == 404));
    let key = login_key("alice", "burumy12").unwrap();
    a.set_login_keys(vec![(key.clone(), 0, vec![])]).await.unwrap();
    for left in (0..10).rev() {
        match Device::login("alice", &login_key("alice", &format!("wrong{left}")).unwrap(), "x", ds.clone(), mem()).await {
            Err(Error::WrongPassword(n)) => assert_eq!(n, left),
            _ => panic!("expected wrong password"),
        }
    }
    // Locked: even the right password.
    assert!(matches!(Device::login("alice", &key, "x", ds.clone(), mem()).await, Err(Error::Ds(e)) if e.code == 423));
    // My phone puts the copies again: open again.
    a.set_login_keys(vec![(key.clone(), 0, vec![])]).await.unwrap();
    assert!(Device::login("alice", &key, "x", ds.clone(), mem()).await.is_ok());
}

#[tokio::test]
async fn the_server_sees_three_same_size_slots_and_off_removes_them() {
    let ds = Arc::new(Ds::new());
    let l = Local(ds.clone());
    let mut a = Device::create("alice", "phone", l.clone(), mem()).await.unwrap();
    a.set_login_keys(vec![(login_key("alice", "burumy12").unwrap(), 0, vec![])]).await.unwrap();
    let sizes = ds.login_slot_sizes("alice");
    assert_eq!(sizes.len(), burumy_mls_proto::LOGIN_SLOTS);
    assert!(sizes.iter().all(|s| *s == sizes[0]));
    a.set_login_keys(vec![]).await.unwrap();
    assert!(ds.login_slot_sizes("alice").is_empty());
    assert!(matches!(login(&l, "alice", "burumy12", "x").await, Err(Error::Ds(e)) if e.code == 404));
}

#[tokio::test]
async fn many_friends_put_the_new_phone_in_once() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut fr = vec![];
    for n in ["bobby", "carol", "danny", "emily"] {
        fr.push(Device::create(n, "phone", ds.clone(), mem()).await.unwrap());
    }
    let group = fr[0].create_chat().await.unwrap();
    fr[0].add(&group, &["alice", "carol", "danny", "emily"]).await.unwrap();
    {
        let mut all: Vec<&mut Device<Local>> = fr.iter_mut().collect();
        all.push(&mut a);
        sync_all(&mut all).await;
    }
    a.set_login_keys(vec![(login_key("alice", "burumy12").unwrap(), 0, vec![])]).await.unwrap();
    drop(a);
    let (mut n, _) = login(&ds, "alice", "burumy12", "new").await.unwrap();
    let mut all: Vec<&mut Device<Local>> = fr.iter_mut().collect();
    all.push(&mut n);
    let ev = sync_all(&mut all).await;
    let joined = ev.iter().filter(|e| matches!(e, Event::Joined { .. })).count();
    eprintln!("chats {:?} joined events {joined}", n.chats());
    assert_eq!(n.chats().len(), 1);
    assert_eq!(joined, 1);
}
