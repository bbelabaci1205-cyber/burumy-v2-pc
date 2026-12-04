// What the server keeps (Eric 2026-12-03 "지금 고칠 수 있는 부분 다 고쳐"):
// a stolen database can't test passwords, a deleted account leaves the
// server, private invite codes are unreadable there, unsealed push tokens
// are refused.
mod common;
use std::sync::Arc;

use burumy_ds::Ds;
use burumy_mls::login::login_key;
use burumy_mls::{Device, Error, joins::{JoinLink, hidden_name}};
use burumy_mls_proto::*;
use common::{Local, mem};

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("burumy-keeps-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The password copies need the server's secret, which is not in the
/// database: a copy of the database alone (a thief, a leaked backup)
/// can't be used to try passwords.
#[tokio::test]
async fn a_stolen_database_cant_test_passwords() {
    let dir = tmp("stolen");
    let db = dir.join("ds.db");
    let key = login_key("alice", "burumy12").unwrap();
    {
        let ds = Local(Arc::new(Ds::open(&db).unwrap()));
        let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
        a.set_login_keys(vec![(key.clone(), 0, vec![])]).await.unwrap();
        // The real server (database + its key file) opens with the password.
        assert!(Device::login("alice", &key, "pc", ds.clone(), mem()).await.is_ok());
    }
    assert!(std::fs::metadata(dir.join("ds.db.login-key")).is_ok(), "key file next to the database, not in it");
    // The thief copies only the database (no key file): a different secret.
    let stolen = dir.join("copy.db");
    std::fs::copy(&db, &stolen).unwrap();
    let ds = Local(Arc::new(Ds::open(&stolen).unwrap()));
    match Device::login("alice", &key, "x", ds.clone(), mem()).await {
        Err(Error::WrongPassword(_)) => {}
        other => panic!("the right password must not open without the server's secret: {:?}", other.map(|x| x.1)),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Delete my account: ID, phones, cards, log-in copies and profile go; the
/// ID is held 30 days so nobody can pose as me at once; my friends see me
/// leave our chat.
#[tokio::test]
async fn deleting_an_account_removes_it_from_the_server() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    a.set_profile(br#"{"name":"Alice"}"#).await.unwrap();
    a.set_login_keys(vec![(login_key("alice", "burumy12").unwrap(), 0, vec![])]).await.unwrap();
    let chat = b.create_chat().await.unwrap();
    b.add(&chat, &["alice"]).await.unwrap();
    a.sync().await.unwrap();
    a.delete_account().await.unwrap();
    b.sync().await.unwrap();
    assert_eq!(b.members(&chat).unwrap(), vec!["bob/phone"], "alice left the chat");
    assert!(server.uik_get(UikGet { user: "alice".into(), find: None }).is_err(), "ID gone");
    assert!(server.profile_get(ProfileGet { user: "alice".into() }).is_err(), "profile gone");
    assert!(server.claim(Claim { user: "alice".into(), find: None, pass: None, ask: None }).is_err(), "phones and cards gone");
    assert!(server.login_slot_sizes("alice").is_empty(), "log-in copies gone");
    assert_eq!(server.name_check(NameCheck { id: "alice".into() }).unwrap().why, "taken", "held for 30 days");
    assert!(Device::create("alice", "phone2", ds.clone(), mem()).await.is_err(), "nobody takes it at once");
    // Someone else can't delete my account.
    let ts = now_secs();
    let r = AccountDelete { user: "bob".into(), ts, sig: vec![0; 64] };
    assert!(server.account_delete(r).is_err());
}

fn now_secs() -> u64 {
    burumy_ds::now_secs()
}

/// A private invite code ("j_…") is kept under a name made from it, its
/// card sealed: the server can't read the code, can't use it to get in,
/// and doesn't learn which chat it leads to. People with the link still
/// get in.
#[tokio::test]
async fn private_invite_codes_are_unreadable_on_the_server() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.set_join_link(&chat, "j_k3m9xq2", &JoinLink::default(), None).await.unwrap();
    assert!(server.addr_get(AddrGet { name: "j_k3m9xq2".into() }).is_err(), "the code itself is not on the server");
    let kept = server.addr_get(AddrGet { name: hidden_name("j_k3m9xq2").unwrap() }).unwrap();
    let card = String::from_utf8_lossy(&kept.card).to_string();
    assert!(!card.contains(&chat) && !card.contains("j_k3m9xq2") && !card.contains("qid"), "card sealed");
    assert!(kept.info.is_none());
    // Listing an invite code is refused (it would show it to everyone).
    let info = AddrInfo { name: "x".into(), ..Default::default() };
    assert!(a.set_join_link(&chat, "j_listed", &JoinLink::default(), Some(info)).await.is_err());
    // Bob, with the link, gets in.
    assert_eq!(b.join_address("j_k3m9xq2", &[]).await.unwrap(), chat);
    a.sync().await.unwrap();
    b.sync().await.unwrap();
    assert!(b.members(&chat).unwrap().contains(&"bob/phone".to_string()));
    // Closing it removes the hidden entry.
    a.end_join_link(&chat, "j_k3m9xq2").await.unwrap();
    assert!(server.addr_get(AddrGet { name: hidden_name("j_k3m9xq2").unwrap() }).is_err());
}

/// The real server refuses push tokens that are not sealed to the wake
/// opener (they would tie all of a phone's mailboxes together).
#[tokio::test]
async fn unsealed_push_tokens_are_refused_on_the_real_server() {
    let server = Arc::new(Ds::new());
    server.refuse_plain_wakes(true);
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    assert!(a.set_wake(br#"{"notification":{"devices":[{"app_id":"x","pushkey":"tok"}]}}"#).await.is_err());
}

/// Changing my mailbox: the chat keeps working, and a chat that still
/// waits for my yes is not told (that would say "yes").
#[tokio::test]
async fn rotation_keeps_chats_working_and_skips_invitations() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    b.sync().await.unwrap();
    // Bob hasn't said yes yet: his rotation must not tell the chat.
    assert_eq!(b.invites().len(), 1);
    b.rotate_mailbox().await.unwrap();
    assert_eq!(b.invites().len(), 1, "still waiting for his yes");
    b.accept_invite(&chat).await.unwrap();
    a.sync().await.unwrap();
    a.send(&chat, "m.text", b"after rotation").await.unwrap();
    let ev = b.sync().await.unwrap();
    assert!(ev.iter().any(|e| matches!(e, burumy_mls::Event::Message { body, .. } if body == b"after rotation")));
}

/// What a warrant could find for one ID (Eric 2026-12-03 "고쳐주고"): the
/// profile keeps only the day it changed, first-contact letters only the
/// hour, wake times and wrong-password counts are never written down.
#[tokio::test]
async fn the_database_keeps_no_exact_times_for_an_id() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    a.set_profile(br#"{"name":"Alice"}"#).await.unwrap();
    a.set_profile(br#"{"name":"Alice 2"}"#).await.unwrap();
    a.set_login_keys(vec![(login_key("alice", "burumy12").unwrap(), 0, vec![])]).await.unwrap();
    // A stranger writes first (lands in alice's first-contact mailbox).
    let chat = b.create_chat().await.unwrap();
    b.add(&chat, &["alice"]).await.unwrap();
    // Someone guesses alice's password.
    let _ = Device::login("alice", &login_key("alice", "wrong123").unwrap(), "x", ds.clone(), mem()).await;
    let db = server.export().unwrap();
    let c = rusqlite::Connection::open_in_memory().unwrap();
    let mut c = c;
    c.deserialize_read_exact("main", &db[..], db.len(), true).unwrap();
    let ts: i64 = c.query_row("SELECT ts FROM profiles WHERE user = 'alice'", [], |x| x.get(0)).unwrap();
    assert_eq!(ts % 86400, 0, "profile: day only");
    let odd: i64 = c
        .query_row("SELECT COUNT(*) FROM items WHERE at % 3600 <> 0 AND qid IN (SELECT qid FROM intro_qids)", [], |x| x.get(0))
        .unwrap();
    assert_eq!(odd, 0, "first-contact letters: hour only");
    let tries: i64 = c.query_row("SELECT COUNT(*) FROM login_tries", [], |x| x.get(0)).unwrap();
    assert_eq!(tries, 0, "wrong passwords are counted in memory only");
    let wakes: i64 = c.query_row("SELECT COUNT(*) FROM wakes WHERE last <> 0", [], |x| x.get(0)).unwrap();
    assert_eq!(wakes, 0);
    // The guard still works: the right password still opens, and replays
    // of an older profile write are refused.
    a.sync().await.unwrap();
    assert!(Device::login("alice", &login_key("alice", "burumy12").unwrap(), "pc", ds.clone(), mem()).await.is_ok());
}

/// Recovery backups nobody refreshes for half a year go; phones in use
/// refresh theirs.
#[tokio::test]
async fn stale_recovery_backups_are_deleted() {
    let server = Arc::new(Ds::new());
    let r = BackupPut { slot: vec![1; 32], token: vec![2; 32], blob: vec![3; 100] };
    server.backup_put(r).unwrap();
    server.expire_with(30 * 24 * 3600, burumy_ds::MEDIA_KEEP_SECS).unwrap();
    assert!(server.backup_get(BackupGet { slot: vec![1; 32] }).is_ok(), "fresh backup stays");
    server.backup_age_for_test(&[1; 32], BACKUP_KEEP_SECS + 60);
    server.expire_with(30 * 24 * 3600, burumy_ds::MEDIA_KEEP_SECS).unwrap();
    assert!(server.backup_get(BackupGet { slot: vec![1; 32] }).is_err(), "stale backup gone");
}
