// Step 2: the app is closed and opened again; everything continues.
mod common;
use std::sync::Arc;

use burumy_ds::Ds;
use burumy_mls::{Db, Device, Event, StoreError};
use common::{Local, mem};

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("burumy-mls-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_file(&d);
    d
}

fn bodies(ev: &[Event]) -> Vec<String> {
    ev.iter()
        .filter_map(|e| if let Event::Message { body, kind, .. } = e && kind != "m.room.member" { Some(String::from_utf8_lossy(body).into_owned()) } else { None })
        .collect()
}

#[tokio::test]
async fn close_and_reopen() {
    let ds = Local(Arc::new(Ds::new()));
    let path = tmp("alice.db");
    let mut a = Device::create("alice", "phone", ds.clone(), Db::open(&path, "pass-1").unwrap()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    b.sync().await.unwrap();
    a.sync().await.unwrap();
    a.send(&chat, "text", "비밀 메시지 하나".as_bytes()).await.unwrap();
    b.sync().await.unwrap();
    b.send(&chat, "text", b"reply one").await.unwrap();
    let code_before = a.chat_code(&chat).unwrap();
    drop(a); // app closed (bob's reply still waiting in the mailbox)

    // The file holds nothing readable.
    let raw = std::fs::read(&path).unwrap();
    let wal = std::fs::read(path.with_extension("db-wal")).unwrap_or_default();
    for hay in [raw, wal] {
        for pat in ["비밀".as_bytes(), b"alice/phone", b"bob/phone", b"reply one"] {
            if let Some(i) = hay.windows(pat.len()).position(|w| w == pat) {
                panic!("plain text {:?} in the database file at {i}: {:?}", String::from_utf8_lossy(pat), String::from_utf8_lossy(&hay[i.saturating_sub(40)..(i + 60).min(hay.len())]));
            }
        }
    }

    // Wrong passphrase: refused.
    assert!(matches!(Db::open(&path, "wrong"), Err(StoreError::WrongKey)));

    let mut a = Device::open(ds.clone(), Db::open(&path, "pass-1").unwrap()).unwrap().expect("saved phone");
    assert_eq!(a.chats(), vec![chat.clone()]);
    assert_eq!(a.chat_code(&chat).unwrap(), code_before);
    assert_eq!(bodies(&a.sync().await.unwrap()), vec!["reply one"]);
    a.send(&chat, "text", b"after restart").await.unwrap();
    assert_eq!(bodies(&b.sync().await.unwrap()), vec!["after restart"]);
    // A change after the restart works too.
    a.update_keys(&chat).await.unwrap();
    b.sync().await.unwrap();
    b.send(&chat, "text", b"new keys").await.unwrap();
    assert_eq!(bodies(&a.sync().await.unwrap()), vec!["new keys"]);

    let h: Vec<String> = a.history(&chat, 0, 50).unwrap().into_iter().filter(|m| m.kind != "m.room.member").map(|m| String::from_utf8_lossy(&m.body).into_owned()).collect();
    assert_eq!(h, vec!["비밀 메시지 하나", "reply one", "after restart", "new keys"]);
    // Same message id on both phones.
    let ida: Vec<String> = a.history(&chat, 0, 50).unwrap().into_iter().map(|m| m.id).collect();
    let idb: Vec<String> = b.history(&chat, 0, 50).unwrap().into_iter().map(|m| m.id).collect();
    assert_eq!(ida, idb);
    // Paging: two before the last one.
    let last = a.history(&chat, 0, 1).unwrap()[0].n;
    assert_eq!(a.history(&chat, last, 2).unwrap().len(), 2);
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn reopen_many_times_in_a_group() {
    let ds = Local(Arc::new(Ds::new()));
    let pb = tmp("bob.db");
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    drop(Device::create("bob", "phone", ds.clone(), Db::open(&pb, "p").unwrap()).await.unwrap());
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob", "carol"]).await.unwrap();
    for round in 0..4 {
        let mut b = Device::open(ds.clone(), Db::open(&pb, "p").unwrap()).unwrap().unwrap();
        b.sync().await.unwrap();
        a.sync().await.unwrap();
        c.sync().await.unwrap();
        let msg = format!("round {round}");
        b.send(&chat, "text", msg.as_bytes()).await.unwrap();
        assert_eq!(bodies(&a.sync().await.unwrap()), vec![msg.clone()]);
        assert_eq!(bodies(&c.sync().await.unwrap()), vec![msg]);
        if round == 1 {
            b.update_keys(&chat).await.unwrap();
        }
        // b closed here at the end of each round
    }
    let _ = std::fs::remove_file(&pb);
}

#[tokio::test]
async fn server_restart_keeps_mailboxes() {
    let (sp, pa, pb) = (tmp("server.db"), tmp("alice3.db"), tmp("bob3.db"));
    let chat;
    {
        let ds = Local(Arc::new(Ds::open(&sp).unwrap()));
        let mut a = Device::create("alice", "phone", ds.clone(), Db::open(&pa, "p").unwrap()).await.unwrap();
        drop(Device::create("bob", "phone", ds.clone(), Db::open(&pb, "p").unwrap()).await.unwrap());
        chat = a.create_chat().await.unwrap();
        a.add(&chat, &["bob"]).await.unwrap();
        a.send(&chat, "text", b"before the server stopped").await.unwrap();
    } // server, Alice and Bob all stopped
    let ds = Local(Arc::new(Ds::open(&sp).unwrap()));
    let mut a = Device::open(ds.clone(), Db::open(&pa, "p").unwrap()).unwrap().unwrap();
    let mut b = Device::open(ds.clone(), Db::open(&pb, "p").unwrap()).unwrap().unwrap();
    let ev = b.sync().await.unwrap();
    assert!(ev.contains(&Event::Joined { chat: chat.clone() }));
    assert_eq!(bodies(&ev), vec!["before the server stopped"]);
    a.sync().await.unwrap();
    b.send(&chat, "text", b"after server restart").await.unwrap();
    assert_eq!(bodies(&a.sync().await.unwrap()), vec!["after server restart"]);
    // Changes still need the right turn after the restart.
    a.update_keys(&chat).await.unwrap();
    b.sync().await.unwrap();
    assert_eq!(a.chat_code(&chat).unwrap(), b.chat_code(&chat).unwrap());
    for p in [sp, pa, pb] {
        let _ = std::fs::remove_file(p);
    }
}

/// The browser keeps the phone database as one block of bytes (export /
/// import): everything continues after a reload, and the bytes are sealed.
#[tokio::test]
async fn export_and_import_the_database() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    b.sync().await.unwrap();
    a.send(&chat, "text", b"before the reload").await.unwrap();
    let bytes = a.db_export().unwrap();
    assert!(!bytes.windows(b"before the reload".len()).any(|w| w == b"before the reload"));
    drop(a);
    assert!(matches!(Db::import(&bytes, "wrong"), Err(StoreError::WrongKey)));
    let mut a = Device::open(ds.clone(), Db::import(&bytes, "test passphrase").unwrap()).unwrap().unwrap();
    assert_eq!(bodies(&b.sync().await.unwrap()), vec!["before the reload"]);
    b.send(&chat, "text", b"after").await.unwrap();
    assert_eq!(bodies(&a.sync().await.unwrap()), vec!["after"]);
}
