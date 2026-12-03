// v3 보안검수 (2026-12-02): hide / delete passwords on the new engine.
// Each test asserts the SAFE behaviour; a failing test = a hole found.
use std::sync::Arc;

use crate::Engine;
use crate::lock::Role;
use crate::transport::Transport;

async fn server() -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(burumy_ds::http::serve(l, Arc::new({ let d = burumy_ds::Ds::new(); d.test_world(); d })));
    base
}

async fn phone(base: &str, name: &str) -> Engine {
    let d = std::env::temp_dir().join(format!("burumy-audit-v3-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let e = Engine::open(base, &d, "pass").await.unwrap();
    e.register(name, "unused-pass-1", None).await.unwrap();
    e
}

/// D1. Someone on my HIDE list calls me after hiding is on (normal
/// session): it must not ring, and must not show in the Calls tab.
#[tokio::test]
async fn d1_hidden_person_call_does_not_ring() {
    let base = server().await;
    let a = phone(&base, "hana").await;
    let b = phone(&base, "hidn").await;
    let bid = b.user_id().unwrap();
    let dm = a.create_dm(&bid).await.unwrap();
    b.sync_once().await.unwrap();
    b.send_text(&dm, "hi").await.unwrap();
    a.sync_once().await.unwrap();
    a.set_quiet_lists(vec![bid.to_string()], vec![]).await.unwrap();
    a.start_session(Role::Hide).await.unwrap();
    a.start_session(Role::Normal).await.unwrap();
    // The hidden person calls.
    b.start_call(&dm, false).await.unwrap();
    a.sync_once().await.unwrap();
    let ring = a.ringing_calls().await.unwrap();
    let log = a.call_log(50).await.unwrap();
    let notes = a.notifications(50).await.unwrap();
    eprintln!("D1: ringing={} calls tab={} notices={}", ring.len(), log.len(), notes.len());
    assert!(ring.is_empty(), "a call from a HIDDEN person rings in a normal session: {:?}", ring.iter().map(|r| &r.from).collect::<Vec<_>>());
    assert!(log.is_empty(), "the Calls tab shows the HIDDEN person: {:?}", log.iter().map(|r| &r.from).collect::<Vec<_>>());
    assert!(notes.is_empty(), "notice from hidden chat");
}

/// D2. A group erased by the DELETE password: new messages and a group
/// call arriving afterwards (e.g. when the phone comes out of airplane
/// mode) must not ring, notify, or bring the chat back.
#[tokio::test]
async fn d2_erased_group_stays_silent() {
    let base = server().await;
    let a = phone(&base, "dora").await;
    let b = phone(&base, "dbob").await;
    let c = phone(&base, "dcat").await;
    let group = a.t.create_room(crate::transport::NewRoom { name: Some("trio".into()), invite: vec![b.user_id().unwrap(), c.user_id().unwrap()], ..Default::default() }).await.unwrap();
    b.sync_once().await.unwrap();
    c.sync_once().await.unwrap();
    // join invitations (MLS: yes)
    let _ = b.t.join(&group).await;
    let _ = c.t.join(&group).await;
    b.send_text(&group, "before").await.unwrap();
    a.sync_once().await.unwrap();
    a.set_quiet_lists(vec![], vec![group.to_string()]).await.unwrap();
    // Delete password used (phone offline in real life: nothing new fetched yet).
    a.start_session(Role::Delete).await.unwrap();
    // Others keep talking and start a group call.
    b.send_text(&group, "after delete").await.unwrap();
    b.start_call(&group, false).await.unwrap();
    // Phone back online.
    a.sync_once().await.unwrap();
    a.start_session(Role::Normal).await.unwrap();
    a.sync_once().await.unwrap();
    let in_list = a.chat_list().await.unwrap().iter().any(|c| c.room_id == group.to_string());
    let notes = a.notifications(50).await.unwrap();
    let ring = a.ringing_calls().await.unwrap();
    let log = a.call_log(50).await.unwrap();
    let tl = a.timeline(&group, 50).await.unwrap_or_default().into_iter().filter(|m| m.kind == "text").count();
    eprintln!("D2: in list={in_list} notices={} ringing={} calls tab={} timeline texts={tl}", notes.len(), ring.len(), log.len());
    assert!(!in_list, "erased group came back in the chat list");
    assert!(notes.is_empty(), "erased group notified");
    assert!(ring.is_empty(), "erased group's call rings");
    assert!(log.is_empty(), "erased group's call shows in Calls tab");
    assert_eq!(tl, 0, "erased group shows messages again");
}

/// D3. While hiding is on, a STRANGER's new chat is kept quiet too
/// (Eric 11-13): no notice, no ring.
#[tokio::test]
async fn d3_stranger_while_hiding_is_quiet() {
    let base = server().await;
    let a = phone(&base, "sara").await;
    let s = phone(&base, "strg").await;
    a.set_quiet_lists(vec![], vec![]).await.unwrap();
    a.start_session(Role::Hide).await.unwrap();
    a.start_session(Role::Normal).await.unwrap();
    let dm = s.create_dm(&a.user_id().unwrap()).await.unwrap();
    s.send_text(&dm, "hello stranger").await.unwrap();
    s.start_call(&dm, false).await.unwrap();
    a.sync_once().await.unwrap();
    let notes = a.notifications(50).await.unwrap();
    let ring = a.ringing_calls().await.unwrap();
    let in_list = a.chat_list().await.unwrap().iter().any(|c| c.room_id == dm.to_string());
    eprintln!("D3: in list={in_list} notices={} ringing={}", notes.len(), ring.len());
    assert!(!in_list && notes.is_empty(), "stranger shows while hiding is on");
    assert!(ring.is_empty(), "stranger's call rings while hiding is on");
}
