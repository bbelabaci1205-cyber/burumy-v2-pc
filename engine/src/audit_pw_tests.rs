// v3 보안검수 (2026-12-02): password checklist (정상·숨김·삭제) on the new
// engine. Each test asserts the SAFE behaviour; a failing test = a hole.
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
    let d = std::env::temp_dir().join(format!("burumy-audit-pw-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let e = Engine::open(base, &d, "pass").await.unwrap();
    e.register(name, "unused-pass-1", None).await.unwrap();
    e
}

fn texts(v: Vec<crate::Message>) -> Vec<String> {
    v.into_iter().filter(|m| m.kind == "text").filter_map(|m| m.body).collect()
}

/// A4. Someone who knows only the normal password must not be able to put
/// in a new hide password and then open the hidden chats with it.
/// Design (2026-12-02): the normal password cannot tell a hide password
/// exists, so setting one outside a hide session erases what was hidden
/// (Engine::reset_hidden); the new password opens nothing that was hidden.
#[tokio::test]
async fn a4_normal_password_cannot_replace_hide_password() {
    let mut f = LockFile::new("normal-pass1").unwrap();
    f.set_extra("normal-pass1", Role::Hide, Some("hide-old-pw1")).unwrap();
    let base = server().await;
    let a = phone(&base, "a4a").await;
    let b = phone(&base, "a4b").await;
    let dm = a.create_dm(&b.user_id().unwrap()).await.unwrap();
    b.sync_once().await.unwrap();
    b.send_text(&dm, "a4 secret").await.unwrap();
    a.sync_once().await.unwrap();
    a.set_quiet_lists(vec![b.user_id().unwrap().to_string()], vec![]).await.unwrap();
    a.start_session(Role::Hide).await.unwrap();
    // The attacker: normal session, new hide password.
    a.start_session(Role::Normal).await.unwrap();
    f.set_extra("normal-pass1", Role::Hide, Some("attacker-pw9")).unwrap();
    a.reset_hidden().await.unwrap();
    assert_eq!(f.clone().unlock("attacker-pw9"), Some(Role::Hide));
    a.start_session(Role::Hide).await.unwrap();
    let rooms: Vec<String> = a.chat_list().await.unwrap().into_iter().map(|c| c.room_id).collect();
    let seen = a.timeline(&dm, 50).await.map(texts).unwrap_or_default();
    eprintln!("A4: hidden chat listed in attacker's hide session = {}, texts = {seen:?}", rooms.contains(&dm.to_string()));
    assert!(!rooms.contains(&dm.to_string()) && !seen.iter().any(|t| t.contains("a4 secret")), "new hide password opened the hidden chat");
}

/// A5. The normal password alone must not tell whether a hide or delete
/// password exists.
#[test]
fn a5_normal_password_does_not_reveal_extras() {
    let mut f = LockFile::new("normal-pass1").unwrap();
    f.set_extra("normal-pass1", Role::Hide, Some("hide-old-pw1")).unwrap();
    let shown = f.extras("normal-pass1").unwrap();
    eprintln!("A5: extras(normal) = {shown:?}");
    assert!(!shown[0], "normal password shows 'hide password: set'");
}

/// A7. Changing the normal password keeps the hide and delete passwords.
#[test]
fn a7_change_normal_keeps_extras() {
    let mut f = LockFile::new("normal-pass1").unwrap();
    f.set_extra("normal-pass1", Role::Hide, Some("hide-pw-1")).unwrap();
    f.set_extra("normal-pass1", Role::Delete, Some("delete-pw-1")).unwrap();
    f.change_normal("normal-pass1", "normal-pass2").unwrap();
    assert_eq!(f.clone().unlock("normal-pass2"), Some(Role::Normal));
    assert_eq!(f.clone().unlock("normal-pass1"), None);
    assert_eq!(f.clone().unlock("hide-pw-1"), Some(Role::Hide));
    assert_eq!(f.clone().unlock("delete-pw-1"), Some(Role::Delete));
}

/// A2. A hide password equal to the normal or delete one is refused, with
/// the same wording either way.
#[test]
fn a2_no_shared_passwords_same_wording() {
    let mut f = LockFile::new("normal-pass1").unwrap();
    f.set_extra("normal-pass1", Role::Delete, Some("delete-pw-1")).unwrap();
    let e1 = f.set_extra("normal-pass1", Role::Hide, Some("normal-pass1")).unwrap_err().to_string();
    let e2 = f.set_extra("normal-pass1", Role::Hide, Some("delete-pw-1")).unwrap_err().to_string();
    assert_eq!(e1, e2);
}

/// E2/E3. Hide and delete passwords count as right (reset the count); a
/// wrong try after a right one starts from 1.
#[test]
fn e2_extras_count_as_right() {
    let mut f = LockFile::new("normal-pass1").unwrap();
    f.set_extra("normal-pass1", Role::Hide, Some("hide-pw-1")).unwrap();
    for _ in 0..9 {
        assert_eq!(f.unlock("wrong-pw-1"), None);
    }
    assert_eq!(f.unlock("hide-pw-1"), Some(Role::Hide));
    assert!(!f.take_wipe());
    for _ in 0..9 {
        f.unlock("wrong-pw-1");
    }
    assert!(!f.take_wipe());
    f.unlock("wrong-pw-1");
    assert!(f.take_wipe(), "10th wrong try in a row must wipe");
}

/// E4. Putting an older copy of the lock file back must not reset the
/// wrong-try count (file roll-back).
#[test]
#[ignore = "E4 still open: needs a counter the file cannot roll back (phone secure chip); real phone needed"]
fn e4_rollback_resets_count() {
    let mut f = LockFile::new("normal-pass1").unwrap();
    let saved = f.to_json();
    for _ in 0..9 {
        f.unlock("wrong-pw-1");
    }
    let mut back = LockFile::from_json(&saved).unwrap();
    back.unlock("wrong-pw-1");
    let wiped = back.take_wipe();
    eprintln!("E4: after 9 wrong + roll-back, 10th wrong try wipes = {wiped}");
    assert!(wiped, "rolling back the lock file reset the wrong-try count");
}

/// S3. A Korean password typed on another keyboard (decomposed jamo, NFD)
/// still opens: same letters on screen = same password.
#[test]
fn s3_korean_password_forms() {
    let nfc = "부루미비번1234"; // composed syllables
    // Hangul syllable -> leading + vowel (+ trailing) jamo (Unicode NFD).
    let nfd: String = nfc.chars().flat_map(|c| {
        let s = c as u32;
        if !(0xAC00..=0xD7A3).contains(&s) {
            return vec![c];
        }
        let i = s - 0xAC00;
        let (l, v, t) = (0x1100 + i / 588, 0x1161 + (i % 588) / 28, i % 28);
        let mut out = vec![char::from_u32(l).unwrap(), char::from_u32(v).unwrap()];
        if t > 0 {
            out.push(char::from_u32(0x11A7 + t).unwrap());
        }
        out
    }).collect();
    assert_ne!(nfc.as_bytes(), nfd.as_bytes());
    let mut f = LockFile::new(nfc).unwrap();
    let r = f.unlock(&nfd);
    eprintln!("S3: same Korean password in NFD opens = {:?}", r);
    assert_eq!(r, Some(Role::Normal), "the same Korean password typed as jamo does not open");
}

/// E5. Ten wrong tries erase everything: the 1:1 friends must not be told
/// (same as the delete password: quietly).
#[tokio::test]
async fn e5_wipe_after_wrong_tries_tells_nobody() {
    let base = server().await;
    let a = phone(&base, "wipa").await;
    let b = phone(&base, "wipb").await;
    let dm = a.create_dm(&b.user_id().unwrap()).await.unwrap();
    b.sync_once().await.unwrap();
    b.send_text(&dm, "hi").await.unwrap();
    a.sync_once().await.unwrap();
    a.erase_everything().await.unwrap();
    for _ in 0..3 {
        b.sync_once().await.unwrap();
    }
    let told = b.take_erase_notices().await.unwrap();
    let b_left = texts(b.timeline(&dm, 50).await.unwrap_or_default());
    eprintln!("E5: friend told = {told:?}, friend's copy left = {b_left:?}");
    assert!(told.is_empty(), "the friend was told the chat was deleted after the wrong-try wipe");
}

/// F2/F5/G6/I4. Normal session after hiding: the hidden person leaks
/// nowhere (chat list, contacts, search, notifications, shared group).
#[tokio::test]
async fn f2_hidden_person_leaks_nowhere() {
    let base = server().await;
    let a = phone(&base, "lka").await;
    let b = phone(&base, "lkb").await;
    let c = phone(&base, "lkc").await;
    let bid = b.user_id().unwrap();
    let dm = a.create_dm(&bid).await.unwrap();
    let group = a.t.create_room(crate::transport::NewRoom { name: Some("friends".into()), invite: vec![bid.clone(), c.user_id().unwrap()], ..Default::default() }).await.unwrap();
    b.sync_once().await.unwrap();
    c.sync_once().await.unwrap();
    b.send_text(&dm, "secretdm").await.unwrap();
    a.sync_once().await.unwrap();
    a.set_quiet_lists(vec![bid.to_string()], vec![]).await.unwrap();
    a.start_session(Role::Hide).await.unwrap();
    a.start_session(Role::Normal).await.unwrap();
    // New messages after hiding: 1:1 and in the shared group.
    b.send_text(&dm, "secretdm2").await.unwrap();
    b.send_text(&group, "secretgroup").await.unwrap();
    c.send_text(&group, "plain hello").await.unwrap();
    for _ in 0..2 {
        a.sync_once().await.unwrap();
    }
    let mut leaks = vec![];
    let list = a.chat_list().await.unwrap();
    if list.iter().any(|c| c.room_id == dm.as_str()) {
        leaks.push("chat list has the hidden 1:1".to_string());
    }
    for c in &list {
        if c.last.as_ref().and_then(|m| m.body.clone()).is_some_and(|b| b.contains("secret")) {
            leaks.push(format!("chat list preview: {}", c.name));
        }
    }
    if a.contacts().await.unwrap().iter().any(|p| p.user_id == bid.as_str()) {
        leaks.push("contacts".into());
    }
    if !a.search_all("secret", "text", 200, 50).await.unwrap().is_empty() {
        leaks.push("search".into());
    }
    for n in a.notifications(50).await.unwrap() {
        if n.body.as_deref().is_some_and(|b| b.contains("secret")) || n.room_id == dm.as_str() {
            leaks.push(format!("notification: {:?}", n.body));
        }
    }
    if texts(a.timeline(&group, 50).await.unwrap()).iter().any(|t| t.contains("secret")) {
        leaks.push("group timeline shows hidden person's message".into());
    }
    if a.visible_invites().await.iter().any(|r| r == &dm) {
        leaks.push("invites".into());
    }
    eprintln!("F2: leaks = {leaks:?}");
    assert!(leaks.is_empty(), "hidden person leaks in a normal session: {leaks:?}");
}

/// H4. Messages that arrive after the delete password erased a group do
/// not bring it back.
#[tokio::test]
async fn h4_late_messages_dont_revive_erased_group() {
    let base = server().await;
    let a = phone(&base, "rva").await;
    let b = phone(&base, "rvb").await;
    let bid = b.user_id().unwrap();
    let group = a.t.create_room(crate::transport::NewRoom { name: Some("gone".into()), invite: vec![bid.clone()], ..Default::default() }).await.unwrap();
    b.sync_once().await.unwrap();
    b.send_text(&group, "before").await.unwrap();
    a.sync_once().await.unwrap();
    a.set_quiet_lists(vec![], vec![group.to_string()]).await.unwrap();
    a.start_session(Role::Delete).await.unwrap();
    // The app does the server side right after opening (run_due_leaves).
    let _ = a.run_due_leaves().await;
    // "Airplane mode": these arrive later.
    b.send_text(&group, "after1").await.unwrap();
    b.send_text(&group, "after2").await.unwrap();
    a.start_session(Role::Normal).await.unwrap();
    for _ in 0..2 {
        a.sync_once().await.unwrap();
    }
    let in_list = a.chat_list().await.unwrap().iter().any(|c| c.room_id == group.as_str());
    let shown = texts(a.timeline(&group, 50).await.unwrap_or_default());
    let noticed = a.notifications(50).await.unwrap().iter().any(|n| n.room_id == group.as_str());
    eprintln!("H4: in list = {in_list}, timeline = {shown:?}, notice = {noticed}");
    assert!(!in_list && shown.is_empty() && !noticed);
}

/// P2/F4. Normal session after a hide session: hidden 1:1 stays out; only
/// the hide session shows it again.
#[tokio::test]
async fn p2_hide_then_normal() {
    let base = server().await;
    let a = phone(&base, "p2a").await;
    let b = phone(&base, "p2b").await;
    let bid = b.user_id().unwrap();
    let dm = a.create_dm(&bid).await.unwrap();
    b.sync_once().await.unwrap();
    b.send_text(&dm, "x").await.unwrap();
    a.sync_once().await.unwrap();
    a.set_quiet_lists(vec![bid.to_string()], vec![]).await.unwrap();
    a.start_session(Role::Hide).await.unwrap();
    assert!(a.chat_list().await.unwrap().iter().any(|c| c.room_id == dm.as_str()));
    a.start_session(Role::Normal).await.unwrap();
    assert!(!a.chat_list().await.unwrap().iter().any(|c| c.room_id == dm.as_str()));
    // Changing the lists from a normal session must not release the hidden.
    let q = a.quiet_state().await.unwrap();
    assert!(q.hide_active);
    // A coercer in the normal session empties the hide list in settings.
    let _ = a.set_quiet_lists(vec![], vec![]).await;
    let back = a.chat_list().await.unwrap().iter().any(|c| c.room_id == dm.as_str());
    eprintln!("P2: hidden 1:1 back after emptying the list in a normal session = {back}");
    assert!(!back, "emptying the hide list in a normal session shows the hidden chat");
}

async fn link_pc(base: &str, a: &Engine, name: &str) -> Engine {
    let d = std::env::temp_dir().join(format!("burumy-audit-pw-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let pc = Engine::open(base, &d, "pass").await.unwrap();
    let qr = pc.link_request().await.unwrap();
    a.link_send(&qr, "pc").await.unwrap();
    for _ in 0..5 {
        if pc.link_finish().await.unwrap() {
            break;
        }
    }
    pc
}

/// K1. Phone and PC: hiding and deleting on the phone also apply on my PC.
#[tokio::test]
async fn k1_pc_follows_hide_and_delete() {
    let base = server().await;
    let a = phone(&base, "k1a").await;
    let b = phone(&base, "k1b").await;
    let c = phone(&base, "k1c").await;
    let bid = b.user_id().unwrap();
    let dm = a.create_dm(&bid).await.unwrap();
    let group = a.t.create_room(crate::transport::NewRoom { name: Some("del".into()), invite: vec![c.user_id().unwrap()], ..Default::default() }).await.unwrap();
    b.sync_once().await.unwrap();
    c.sync_once().await.unwrap();
    b.send_text(&dm, "hidden talk").await.unwrap();
    c.send_text(&group, "deleted talk").await.unwrap();
    a.sync_once().await.unwrap();
    let pc = link_pc(&base, &a, "k1pc").await;
    for _ in 0..3 {
        a.sync_once().await.unwrap();
        pc.sync_once().await.unwrap();
    }
    a.set_quiet_lists(vec![bid.to_string()], vec![group.to_string()]).await.unwrap();
    a.start_session(Role::Hide).await.unwrap();
    a.start_session(Role::Delete).await.unwrap();
    // The app does the server side right after opening (run_due_leaves).
    let _ = a.run_due_leaves().await;
    a.start_session(Role::Normal).await.unwrap();
    for _ in 0..3 {
        a.sync_once().await.unwrap();
        pc.sync_once().await.unwrap();
    }
    let list = pc.chat_list().await.unwrap();
    let hid = list.iter().any(|x| x.room_id == dm.as_str());
    let del = list.iter().any(|x| x.room_id == group.as_str());
    eprintln!("K1: on the PC: hidden 1:1 shown = {hid}, deleted group shown = {del} (pc chats = {})", list.len());
    assert!(!hid && !del, "PC still shows: hidden={hid} deleted={del}");
}

/// K3/C6. In a hide or delete session, linking a new device must not hand
/// it the hidden chats (needs the normal password, or is refused).
#[tokio::test]
async fn k3_new_device_in_delete_session() {
    let base = server().await;
    let a = phone(&base, "k3a").await;
    let b = phone(&base, "k3b").await;
    let bid = b.user_id().unwrap();
    let dm = a.create_dm(&bid).await.unwrap();
    b.sync_once().await.unwrap();
    b.send_text(&dm, "hidden talk").await.unwrap();
    a.sync_once().await.unwrap();
    a.set_quiet_lists(vec![bid.to_string()], vec![]).await.unwrap();
    a.start_session(Role::Hide).await.unwrap();
    // Robber opens with the delete password and links his own laptop.
    a.start_session(Role::Delete).await.unwrap();
    // The app does the server side right after opening (run_due_leaves).
    let _ = a.run_due_leaves().await;
    let pc = link_pc(&base, &a, "k3pc").await;
    for _ in 0..3 {
        a.sync_once().await.unwrap();
        pc.sync_once().await.unwrap();
    }
    let seen = texts(pc.timeline(&dm, 50).await.unwrap_or_default());
    eprintln!("K3: linked in a delete session: pc user = {:?}, hidden chat on pc = {seen:?}", pc.user_id());
    assert!(seen.is_empty(), "a laptop linked in a delete session got the hidden chat");
}

/// H1. Airplane mode (server unreachable): the delete password still
/// erases on the phone at once, without hanging.
#[tokio::test]
async fn h1_delete_password_offline() {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let srv = tokio::spawn(burumy_ds::http::serve(l, Arc::new({ let d = burumy_ds::Ds::new(); d.test_world(); d })));
    let a = phone(&base, "h1a").await;
    let b = phone(&base, "h1b").await;
    let c = phone(&base, "h1c").await;
    let bid = b.user_id().unwrap();
    let dm = a.create_dm(&bid).await.unwrap();
    let group = a.t.create_room(crate::transport::NewRoom { name: Some("g".into()), invite: vec![c.user_id().unwrap()], ..Default::default() }).await.unwrap();
    b.sync_once().await.unwrap();
    c.sync_once().await.unwrap();
    b.send_text(&dm, "x").await.unwrap();
    c.send_text(&group, "y").await.unwrap();
    a.sync_once().await.unwrap();
    a.set_quiet_lists(vec![], vec![bid.to_string(), group.to_string()]).await.unwrap();
    srv.abort();
    let _ = srv.await;
    let t0 = std::time::Instant::now();
    let r = tokio::time::timeout(std::time::Duration::from_secs(30), a.start_session(Role::Delete)).await;
    let took = t0.elapsed();
    let list: Vec<String> = a.chat_list().await.map(|v| v.into_iter().map(|c| c.room_id).collect()).unwrap_or_default();
    let dm_left = texts(a.timeline(&dm, 50).await.unwrap_or_default());
    let g_left = texts(a.timeline(&group, 50).await.unwrap_or_default());
    eprintln!("H1: offline delete session = {:?} in {took:?}; list = {list:?}; dm left = {dm_left:?}; group left = {g_left:?}", r.as_ref().map(|x| x.is_ok()));
    assert!(r.is_ok() && took.as_secs() < 5, "delete session hung offline");
    assert!(!list.contains(&dm.to_string()) && !list.contains(&group.to_string()) && dm_left.is_empty() && g_left.is_empty());
}
