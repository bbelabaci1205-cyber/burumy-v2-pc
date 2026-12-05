// Quiet close (account password, Eric 12-04): the account leaves its chats
// one at a time later, with no phone holding it, then the server deletes it.
mod common;
use std::sync::Arc;
use std::time::Duration;

use burumy_ds::Ds;
use burumy_mls::will::QuietPlan;
use burumy_mls::{Device, Event};
use burumy_mls_proto::UikGet;
use common::{Local, mem};

fn broken(ev: &[Event]) -> usize {
    ev.iter().filter(|e| matches!(e, Event::RuleBroken { .. })).count()
}

#[tokio::test]
async fn quiet_close_leaves_one_chat_at_a_time_then_closes() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bobby", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    // A group (alice, bobby, carol) and a 1:1 (alice, bobby).
    let group = a.create_chat().await.unwrap();
    a.add(&group, &["bobby", "carol"]).await.unwrap();
    let one = a.create_chat().await.unwrap();
    a.add(&one, &["bobby"]).await.unwrap();
    for d in [&mut b, &mut c, &mut a] {
        d.sync().await.unwrap();
    }
    b.accept_invite(&group).await.unwrap();
    b.accept_invite(&one).await.unwrap();
    c.accept_invite(&group).await.unwrap();
    for d in [&mut a, &mut b, &mut c] {
        d.sync().await.unwrap();
    }

    // Bobby's account password: a will in each chat, 2 s then 2 s apart.
    let plan = QuietPlan { first: 2, first_spread: 0, gap: 3, gap_spread: 0, step: 1 };
    let close = b.quiet_close(plan).await.unwrap();
    drop(b); // the phone threw the account away

    // Right after: nothing changes for the others (still members, still found).
    let mut ev = a.sync().await.unwrap();
    ev.extend(c.sync().await.unwrap());
    assert_eq!(broken(&ev), 0);
    assert!(a.members(&group).unwrap().iter().any(|m| m.starts_with("bobby/")));
    assert!(a.members(&one).unwrap().iter().any(|m| m.starts_with("bobby/")));
    assert!(server.uik_get(UikGet { user: "bobby".into(), find: None }).is_ok());

    // After the first time only one chat let him go; after the second, both.
    tokio::time::sleep(Duration::from_millis(2600)).await;
    let mut ev = a.sync().await.unwrap();
    ev.extend(c.sync().await.unwrap());
    ev.extend(a.sync().await.unwrap());
    let gone = |d: &Device<Local>, id: &str| !d.members(id).unwrap().iter().any(|m| m.starts_with("bobby/"));
    let n = [gone(&a, &group), gone(&a, &one)].iter().filter(|x| **x).count();
    assert_eq!(n, 1, "one chat at a time");
    tokio::time::sleep(Duration::from_millis(4200)).await;
    for _ in 0..3 {
        ev.extend(a.sync().await.unwrap());
        ev.extend(c.sync().await.unwrap());
    }
    assert!(gone(&a, &group) && gone(&a, &one) && gone(&c, &group));
    // Nobody saw a "removed without the level" warning; his own leave lines.
    assert_eq!(broken(&ev), 0, "{ev:?}");
    let left_by_himself = ev.iter().any(|e| matches!(e, Event::Message { kind, state_key: Some(k), body, .. }
        if kind == "m.room.member" && k == "bobby" && String::from_utf8_lossy(body).contains("\"by\":\"bobby\"")));
    assert!(left_by_himself, "{ev:?}");

    // Until the close time the ID is found; after it, gone and held.
    let wait = close.saturating_sub(burumy_ds::now_secs()) + 1;
    tokio::time::sleep(Duration::from_secs(wait)).await;
    assert_eq!(server.close_due().unwrap(), 1);
    assert!(server.uik_get(UikGet { user: "bobby".into(), find: None }).is_err());
    assert!(Device::create("bobby", "phone", ds.clone(), mem()).await.is_err(), "ID held");
    // The chats go on as normal.
    a.send(&group, "text", b"still here").await.unwrap();
    assert!(c.sync().await.unwrap().iter().any(|e| matches!(e, Event::Message { kind, .. } if kind == "text")));
}

#[tokio::test]
async fn close_needs_my_key_and_a_sane_time() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let _a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let ts = burumy_ds::now_secs();
    let r = burumy_mls_proto::AccountClose { user: "alice".into(), at: ts + 60, ts, sig: vec![0; 64] };
    assert!(server.account_close(r).is_err());
}

/// Nobody can write a will for someone else (to push them out): every
/// phone drops it, and nobody is let go.
#[tokio::test]
async fn a_will_for_someone_else_is_dropped() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let group = a.create_chat().await.unwrap();
    a.add(&group, &["carol"]).await.unwrap();
    c.sync().await.unwrap();
    c.accept_invite(&group).await.unwrap();
    a.sync().await.unwrap();
    let body = serde_json::to_vec(&burumy_mls::will::Will { at: 1, step: 1, key: None }).unwrap();
    c.send_unchecked(&group, burumy_mls::will::WILL, Some("alice"), &body).await.unwrap();
    let ev = a.sync().await.unwrap();
    assert!(broken(&ev) >= 1);
    for _ in 0..2 {
        a.sync().await.unwrap();
        c.sync().await.unwrap();
    }
    assert!(a.members(&group).unwrap().iter().any(|m| m.starts_with("alice/")));
    assert!(c.members(&group).unwrap().iter().any(|m| m.starts_with("alice/")));
}
