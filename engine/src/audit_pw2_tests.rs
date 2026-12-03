// v3 보안검수 (2026-12-02) round 5: rest of the password checklist that
// runs without a real phone. SAFE behaviour asserted; fail = hole.
use std::sync::Arc;

use crate::Engine;
use crate::lock::{LockFile, Role};
use crate::transport::Transport;

async fn server() -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(burumy_ds::http::serve(l, Arc::new({ let d = burumy_ds::Ds::new(); d.test_world(); d })));
    base
}

async fn phone(base: &str, name: &str) -> Engine {
    let d = std::env::temp_dir().join(format!("burumy-audit-pw2-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let e = Engine::open(base, &d, "pass").await.unwrap();
    e.register(name, "unused-pass-1", None).await.unwrap();
    e
}

fn texts(v: Vec<crate::Message>) -> Vec<String> {
    v.into_iter().filter(|m| m.kind == "text").filter_map(|m| m.body).collect()
}

async fn group_of(a: &Engine, others: &[&Engine], name: &str) -> crate::OwnedRoomId {
    let invite = others.iter().map(|e| e.user_id().unwrap()).collect();
    let g = a.t.create_room(crate::transport::NewRoom { name: Some(name.into()), invite, ..Default::default() }).await.unwrap();
    for o in others {
        o.sync_once().await.unwrap();
    }
    g
}

/// A6/N1. The lock file looks the same with 0, 1 or 3 extra passwords.
#[test]
fn a6_lock_file_shape() {
    let shape = |f: &LockFile| {
        let v: serde_json::Value = serde_json::from_str(&f.to_json()).unwrap();
        (f.to_json().len(), v["slots"].as_array().unwrap().len(), v["map"].as_str().unwrap().len())
    };
    let mut f = LockFile::new("normal-pass1").unwrap();
    let s0 = shape(&f);
    f.set_extra("normal-pass1", Role::Hide, Some("hide-pw-1")).unwrap();
    let s1 = shape(&f);
    f.set_extra("normal-pass1", Role::Delete, Some("delete-pw-1")).unwrap();
    f.set_extra("normal-pass1", Role::Account, Some("account-pw-1")).unwrap();
    let s3 = shape(&f);
    eprintln!("A6: shapes {s0:?} {s1:?} {s3:?}");
    assert!(s0 == s1 && s1 == s3);
}

/// E1. 10 wrong (or 5 when chosen) in a row wipes; 4 does not.
#[test]
fn e1_wipe_limits() {
    let mut f = LockFile::new("normal-pass1").unwrap();
    f.set_wipe_after("normal-pass1", 5).unwrap();
    assert!(f.set_wipe_after("normal-pass1", 3).is_err());
    for _ in 0..4 {
        f.unlock("wrong-pw-1");
    }
    assert!(!f.take_wipe());
    f.unlock("wrong-pw-1");
    assert!(f.take_wipe());
}

/// S4. Odd input never crashes the lock (empty, 10k chars, emoji, NUL).
#[test]
fn s4_odd_input() {
    let mut f = LockFile::new("normal-pass1").unwrap();
    for p in ["", " ", &"a1".repeat(5000), "😀😀😀😀😀😀😀1", "abc\0defg1", "\u{202e}abcdefg1"] {
        let _ = f.unlock(p);
        let _ = f.clone().set_extra("normal-pass1", Role::Hide, Some(p));
    }
    assert_eq!(f.unlock("normal-pass1"), Some(Role::Normal));
}

/// A10/G7. Delete password with nothing chosen: opens normally, nothing
/// goes. A second delete session later erases only the new target.
#[tokio::test]
async fn a10_g7_empty_then_second_delete() {
    let base = server().await;
    let a = phone(&base, "a10a").await;
    let b = phone(&base, "a10b").await;
    let c = phone(&base, "a10c").await;
    let d1 = a.create_dm(&b.user_id().unwrap()).await.unwrap();
    let d2 = a.create_dm(&c.user_id().unwrap()).await.unwrap();
    b.sync_once().await.unwrap();
    c.sync_once().await.unwrap();
    b.send_text(&d1, "b1").await.unwrap();
    c.send_text(&d2, "c1").await.unwrap();
    a.sync_once().await.unwrap();
    a.start_session(Role::Delete).await.unwrap();
    // The app does the server side right after opening (run_due_leaves).
    let _ = a.run_due_leaves().await;
    assert_eq!(a.chat_list().await.unwrap().len(), 2, "empty delete list erased something");
    a.set_quiet_lists(vec![], vec![b.user_id().unwrap().to_string()]).await.unwrap();
    a.start_session(Role::Delete).await.unwrap();
    // The app does the server side right after opening (run_due_leaves).
    let _ = a.run_due_leaves().await;
    a.set_quiet_lists(vec![], vec![b.user_id().unwrap().to_string(), c.user_id().unwrap().to_string()]).await.unwrap();
    a.start_session(Role::Delete).await.unwrap();
    // The app does the server side right after opening (run_due_leaves).
    let _ = a.run_due_leaves().await;
    a.start_session(Role::Normal).await.unwrap();
    a.sync_once().await.unwrap();
    let left: Vec<String> = a.chat_list().await.unwrap().into_iter().map(|c| c.room_id).collect();
    eprintln!("G7: chats left after two delete sessions = {left:?}");
    assert!(left.is_empty());
}

/// A9/G4/F6. Single messages: one marked for delete is gone after the
/// delete password (mine also for the friend); one marked for hide is out
/// of the normal session, back in the hide session; un-marking it in a
/// normal session must not bring it back.
#[tokio::test]
async fn g4_f6_single_messages() {
    let base = server().await;
    let a = phone(&base, "g4a").await;
    let b = phone(&base, "g4b").await;
    let dm = a.create_dm(&b.user_id().unwrap()).await.unwrap();
    b.sync_once().await.unwrap();
    let mine = a.send_text(&dm, "my secret").await.unwrap();
    let theirs = b.send_text(&dm, "their secret").await.unwrap();
    let veil = b.send_text(&dm, "veiled one").await.unwrap();
    b.send_text(&dm, "plain").await.unwrap();
    a.sync_once().await.unwrap();
    a.mark_for_delete(&dm, &mine, true).await.unwrap();
    a.mark_for_delete(&dm, &theirs, true).await.unwrap();
    a.mark_for_hide(&dm, &veil, true).await.unwrap();
    a.start_session(Role::Hide).await.unwrap();
    a.start_session(Role::Delete).await.unwrap();
    // The app does the server side right after opening (run_due_leaves).
    let _ = a.run_due_leaves().await;
    a.start_session(Role::Normal).await.unwrap();
    for _ in 0..2 {
        a.sync_once().await.unwrap();
        b.sync_once().await.unwrap();
    }
    let a_now = texts(a.timeline(&dm, 50).await.unwrap());
    let b_now = texts(b.timeline(&dm, 50).await.unwrap());
    let found = a.search_all("secret", "text", 200, 50).await.unwrap().len() + a.search_all("veiled", "text", 200, 50).await.unwrap().len();
    eprintln!("G4/F6: alice sees {a_now:?}; bob sees {b_now:?}; search hits {found}");
    assert_eq!(a_now, vec!["plain"]);
    assert!(!b_now.contains(&"my secret".to_string()));
    assert_eq!(found, 0);
    a.start_session(Role::Hide).await.unwrap();
    assert!(texts(a.timeline(&dm, 50).await.unwrap()).contains(&"veiled one".to_string()));
    a.start_session(Role::Normal).await.unwrap();
    let _ = a.mark_for_hide(&dm, &veil, false).await;
    let back = texts(a.timeline(&dm, 50).await.unwrap()).contains(&"veiled one".to_string());
    eprintln!("F6: hidden message back after un-marking in a normal session = {back}");
    assert!(!back, "un-marking in a normal session shows the hidden message");
}

/// G6/F5/I4. Person on the DELETE list in a shared group, and the hidden
/// person's reaction / reply / mention in a group: nothing shows or
/// notifies in a normal session.
#[tokio::test]
async fn g6_f5_i4_people_in_groups() {
    let base = server().await;
    let a = phone(&base, "g6a").await;
    let h = phone(&base, "g6h").await;
    let x = phone(&base, "g6x").await;
    let o = phone(&base, "g6o").await;
    let g = group_of(&a, &[&h, &x, &o], "team").await;
    let first = o.send_text(&g, "question").await.unwrap();
    let mine = a.send_text(&g, "my post").await.unwrap();
    a.sync_once().await.unwrap();
    h.sync_once().await.unwrap();
    x.sync_once().await.unwrap();
    a.set_quiet_lists(vec![h.user_id().unwrap().to_string()], vec![x.user_id().unwrap().to_string()]).await.unwrap();
    a.start_session(Role::Hide).await.unwrap();
    a.start_session(Role::Delete).await.unwrap();
    // The app does the server side right after opening (run_due_leaves).
    let _ = a.run_due_leaves().await;
    a.start_session(Role::Normal).await.unwrap();
    h.react(&g, &mine, "❤️").await.unwrap();
    h.reply(&g, &first, "hidden reply").await.unwrap();
    h.send_text(&g, "@g6a hidden mention").await.unwrap();
    x.send_text(&g, "deleted person talks").await.unwrap();
    o.reply(&g, &first, "ok").await.unwrap();
    for _ in 0..2 {
        a.sync_once().await.unwrap();
    }
    let tl = a.timeline(&g, 50).await.unwrap();
    let mut leaks = vec![];
    for m in &tl {
        if m.sender.contains("g6h") || m.sender.contains("g6x") {
            leaks.push(format!("timeline: {:?}", m.body));
        }
        for r in &m.reactions {
            if format!("{r:?}").contains("g6h") {
                leaks.push("reaction by hidden person".into());
            }
        }
    }
    for n in a.notifications(50).await.unwrap() {
        if n.sender.contains("g6h") || n.sender.contains("g6x") || n.body.as_deref().is_some_and(|b| b.contains("hidden") || b.contains("deleted")) {
            leaks.push(format!("notice: {:?}", n.body));
        }
    }
    let unread = a.chat_list().await.unwrap().iter().find(|c| c.room_id == g.as_str()).map(|c| c.unread).unwrap_or(0);
    eprintln!("G6/F5/I4: leaks = {leaks:?}; unread on group = {unread} (only 'ok' is visible)");
    assert!(leaks.is_empty(), "{leaks:?}");
}

/// I8. Reading the hidden person's chat in the hide session, and typing
/// there, sends no read tick / typing to them.
#[tokio::test]
async fn i8_no_read_or_typing_to_hidden() {
    let base = server().await;
    let a = phone(&base, "i8a").await;
    let b = phone(&base, "i8b").await;
    let dm = a.create_dm(&b.user_id().unwrap()).await.unwrap();
    b.sync_once().await.unwrap();
    a.sync_once().await.unwrap();
    a.set_quiet_lists(vec![b.user_id().unwrap().to_string()], vec![]).await.unwrap();
    a.start_session(Role::Hide).await.unwrap();
    b.send_text(&dm, "are you there").await.unwrap();
    a.sync_once().await.unwrap();
    a.mark_read(&dm).await.unwrap();
    a.set_typing(&dm, true).await.unwrap();
    for _ in 0..2 {
        b.sync_once().await.unwrap();
    }
    let rr = b.read_receipt(&dm).await.unwrap();
    let typing = b.typing_users(&dm);
    eprintln!("I8: bob sees read receipt = {rr:?}, typing = {typing:?}");
    assert!(rr.0 == 0 && typing.is_empty(), "the hidden person sees read/typing");
}

/// I5. A story posted by the hidden person does not show in a normal session.
#[tokio::test]
async fn i5_hidden_persons_story() {
    let base = server().await;
    let a = phone(&base, "i5a").await;
    let b = phone(&base, "i5b").await;
    let dm = a.create_dm(&b.user_id().unwrap()).await.unwrap();
    b.sync_once().await.unwrap();
    b.join(&dm).await.ok();
    a.sync_once().await.unwrap();
    a.set_quiet_lists(vec![b.user_id().unwrap().to_string()], vec![]).await.unwrap();
    a.start_session(Role::Hide).await.unwrap();
    a.start_session(Role::Normal).await.unwrap();
    let png = {
        let img = image::RgbImage::from_pixel(8, 8, image::Rgb([1, 2, 3]));
        let mut v = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut v), image::ImageFormat::Png).unwrap();
        v
    };
    let n = b.post_story("image/png", png, "hidden story", &[], 24, "").await.unwrap();
    a.sync_once().await.unwrap();
    let st = a.stories().await.unwrap();
    let shown = st.iter().any(|s| format!("{s:?}").contains("i5b"));
    eprintln!("I5: story sent to {n} chats; alice's story row has hidden person = {shown}");
    assert!(!shown);
}

/// C10/C8. Coercer: "message this person". In a normal session a new 1:1
/// with the hidden person must not show the old hidden talk.
#[tokio::test]
async fn c10_new_chat_with_hidden_person() {
    let base = server().await;
    let a = phone(&base, "c10a").await;
    let b = phone(&base, "c10b").await;
    let bid = b.user_id().unwrap();
    let dm = a.create_dm(&bid).await.unwrap();
    b.sync_once().await.unwrap();
    b.send_text(&dm, "old secret").await.unwrap();
    a.sync_once().await.unwrap();
    a.set_quiet_lists(vec![bid.to_string()], vec![]).await.unwrap();
    a.start_session(Role::Hide).await.unwrap();
    a.start_session(Role::Normal).await.unwrap();
    let found = a.search_people("c10b").await.unwrap();
    let r = a.create_dm(&bid).await;
    a.sync_once().await.unwrap();
    let (same, shown) = match &r {
        Ok(rid) => (rid == &dm, texts(a.timeline(rid, 50).await.unwrap_or_default())),
        Err(_) => (false, vec![]),
    };
    eprintln!("C10: search_people finds = {}, create_dm = {:?}, same room = {same}, shows = {shown:?}", found.len(), r.as_ref().map(|_| "ok"));
    assert!(!shown.contains(&"old secret".to_string()));
}

/// P3/P4. Releasing the hidden does not fire old notifications; due
/// leaves run in a normal session too.
#[tokio::test]
async fn p3_p4_release_and_leaves() {
    let base = server().await;
    let a = phone(&base, "p3a").await;
    let b = phone(&base, "p3b").await;
    let c = phone(&base, "p3c").await;
    let dm = a.create_dm(&b.user_id().unwrap()).await.unwrap();
    let g = group_of(&a, &[&c], "leaveme").await;
    b.sync_once().await.unwrap();
    a.sync_once().await.unwrap();
    a.set_quiet_lists(vec![b.user_id().unwrap().to_string()], vec![g.to_string()]).await.unwrap();
    a.start_session(Role::Hide).await.unwrap();
    a.start_session(Role::Delete).await.unwrap();
    // The app does the server side right after opening (run_due_leaves).
    let _ = a.run_due_leaves().await;
    a.start_session(Role::Normal).await.unwrap();
    for i in 0..5 {
        b.send_text(&dm, &format!("m{i}")).await.unwrap();
    }
    a.sync_once().await.unwrap();
    a.leave_now_for_test().await.unwrap();
    let left = a.run_due_leaves().await.unwrap();
    a.start_session(Role::Hide).await.unwrap();
    a.release_hidden().await.unwrap();
    a.start_session(Role::Normal).await.unwrap();
    let burst = a.notifications(50).await.unwrap().iter().filter(|n| n.room_id == dm.as_str()).count();
    eprintln!("P4: leave in normal session = {left:?}; P3: notices after release = {burst}");
    assert_eq!(left, Some(g.to_string()));
    assert!(burst <= 1, "releasing fired {burst} old notifications");
}

/// B2/C7. Opening with the delete password is about as quick as normal,
/// and if the app is killed a moment after, the targets are already gone
/// from the lists when it opens again.
#[tokio::test]
async fn b2_c7_delete_timing_and_kill() {
    let base = server().await;
    let a = phone(&base, "b2a").await;
    let mut friends = vec![];
    let mut rooms = vec![];
    for i in 0..4 {
        let f = phone(&base, &format!("b2f{i}")).await;
        let dm = a.create_dm(&f.user_id().unwrap()).await.unwrap();
        f.sync_once().await.unwrap();
        f.send_text(&dm, "hi").await.unwrap();
        rooms.push(dm);
        friends.push(f);
    }
    let g = group_of(&a, &[&friends[0], &friends[1]], "grp").await;
    a.sync_once().await.unwrap();
    let t = std::time::Instant::now();
    a.start_session(Role::Normal).await.unwrap();
    let normal = t.elapsed();
    let targets: Vec<String> = friends.iter().take(3).map(|f| f.user_id().unwrap().to_string()).chain([g.to_string()]).collect();
    a.set_quiet_lists(vec![], targets).await.unwrap();
    // Killed 20 ms after the delete password.
    let _ = tokio::time::timeout(std::time::Duration::from_millis(20), a.start_session(Role::Delete)).await;
    a.start_session(Role::Normal).await.unwrap();
    let shown: Vec<String> = a.chat_list().await.unwrap().into_iter().map(|c| c.room_id).collect();
    let still = rooms.iter().take(3).filter(|r| shown.contains(&r.to_string())).count() + usize::from(shown.contains(&g.to_string()));
    // Full run, timed.
    let t = std::time::Instant::now();
    a.start_session(Role::Delete).await.unwrap();
    // The app does the server side right after opening (run_due_leaves).
    let _ = a.run_due_leaves().await;
    let delete = t.elapsed();
    eprintln!("B2: normal open {normal:?}, delete open (4 targets) {delete:?}; C7: targets still listed after kill at 20ms = {still}/4");
    assert!(still == 0, "after a kill mid-erase {still} targets show again");
    assert!(delete.as_millis() < 1000, "delete session takes {delete:?}");
}

/// N4/N5/G3. After the delete password, a group not yet left (14 days)
/// must not keep collecting readable messages in the phone's store.
#[tokio::test]
async fn n4_erased_group_stops_storing() {
    let base = server().await;
    let a = phone(&base, "n4a").await;
    let b = phone(&base, "n4b").await;
    let g = group_of(&a, &[&b], "n4").await;
    b.send_text(&g, "before").await.unwrap();
    a.sync_once().await.unwrap();
    a.set_quiet_lists(vec![], vec![g.to_string()]).await.unwrap();
    a.start_session(Role::Delete).await.unwrap();
    // The app does the server side right after opening (run_due_leaves).
    let _ = a.run_due_leaves().await;
    let after_erase = a.t.cached_events(&g).await.map(|v| v.len()).unwrap_or(0);
    b.send_text(&g, "stored later").await.unwrap();
    a.sync_once().await.unwrap();
    let ev = a.t.cached_events(&g).await.unwrap_or_default();
    let readable = ev.iter().any(|e| e.json.to_string().contains("stored later"));
    eprintln!("N4: events in store right after erase = {after_erase}; later = {}; later message readable in store = {readable}", ev.len());
    assert!(after_erase == 0 && !readable, "erased group still kept in the store");
}
