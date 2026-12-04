// 대화 백업 (우리 서버, 암호화): off by default; on, one phone keeps sealed
// pieces of each chat on our server; a phone that comes back with the
// recovery code gets the old messages, never timer or view-once ones;
// off takes every piece down.
mod common;
use std::sync::Arc;

use burumy_ds::Ds;
use burumy_mls::{Device, Event};
use common::{Local, mem};

async fn sync_all(ds: &mut [&mut Device<Local>]) -> Vec<Event> {
    let mut ev = vec![];
    for _ in 0..3 {
        for d in ds.iter_mut() {
            ev.extend(d.sync().await.unwrap());
        }
    }
    ev
}

fn words(d: &Device<Local>, chat: &str) -> Vec<String> {
    d.history(chat, 0, 1000).unwrap().into_iter().filter(|m| m.kind == "text").map(|m| String::from_utf8_lossy(&m.body).into_owned()).collect()
}

#[tokio::test]
async fn history_comes_back_with_the_recovery_code() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let dm = a.create_chat().await.unwrap();
    a.add(&dm, &["bob"]).await.unwrap();
    b.sync().await.unwrap();
    for i in 0..450 {
        a.send(&dm, "text", format!("hello {i}").as_bytes()).await.unwrap();
    }
    b.send(&dm, "text", br#"{"body":"for a minute","im.securemessenger.ttl":60}"#).await.unwrap();
    b.send(&dm, "text", br#"{"body":"look once","im.securemessenger.view_once":true}"#).await.unwrap();
    b.send(&dm, "text", b"see you").await.unwrap();
    let gone = b.send(&dm, "text", b"oops wrong chat").await.unwrap();
    a.sync().await.unwrap();

    // Off by default; on needs a way back in.
    assert!(!a.history_backup().on);
    assert!(a.set_history_backup(true).await.is_err());
    let code = a.enable_recovery().await.unwrap();
    let before = server.backup_rows().unwrap();
    a.set_history_backup(true).await.unwrap();
    assert!(a.history_backup().on && a.history_backup().here);
    // 454 messages kept (two never) → two pieces.
    assert_eq!(a.history_backup_now().await.unwrap(), 2);
    assert_eq!(server.backup_rows().unwrap(), before + 2);
    // Nothing changed: nothing put up again.
    assert_eq!(a.history_backup_now().await.unwrap(), 0);
    // Deleted for everyone: the piece holding it is put up again without it.
    b.redact(&dm, &gone).await.unwrap();
    a.sync().await.unwrap();
    assert_eq!(a.history_backup_now().await.unwrap(), 1);
    drop(a); // every phone lost

    let mut n = Device::recover(&code, "new", ds.clone(), mem()).await.unwrap();
    let ev = sync_all(&mut [&mut b, &mut n]).await;
    assert!(ev.iter().any(|e| matches!(e, Event::HistoryArrived { count, .. } if *count >= 450)), "{ev:?}");
    let w = words(&n, &dm);
    assert!(w.contains(&"hello 0".to_string()) && w.contains(&"hello 449".to_string()) && w.contains(&"see you".to_string()));
    assert!(!w.iter().any(|x| x.contains("for a minute") || x.contains("look once") || x.contains("oops")), "{w:?}");
    // Oldest first, as before.
    assert_eq!(w[0], "hello 0");
    // The new phone carries on; then off takes every piece down.
    assert!(n.history_backup().here);
    n.history_backup_now().await.unwrap();
    n.set_history_backup(false).await.unwrap();
    assert!(!n.history_backup().on);
    assert_eq!(server.backup_rows().unwrap(), 1, "only the recovery backup is left");
}

#[tokio::test]
async fn password_log_in_gets_history_but_a_hide_password_never_the_hidden_chats() {
    use burumy_mls::login::login_key;
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bobby", "phone", ds.clone(), mem()).await.unwrap();
    let open = a.create_chat().await.unwrap();
    a.add(&open, &["bobby"]).await.unwrap();
    let secret = a.create_chat().await.unwrap();
    a.add(&secret, &["bobby"]).await.unwrap();
    sync_all(&mut [&mut a, &mut b]).await;
    a.send(&open, "text", b"open words").await.unwrap();
    a.send(&secret, "text", b"secret words").await.unwrap();
    a.set_login_keys(vec![(login_key("alice", "burumy12").unwrap(), 0, vec![]), (login_key("alice", "hide2024").unwrap(), 1, vec![secret.clone()])])
        .await
        .unwrap();
    a.set_history_backup(true).await.unwrap();
    a.history_backup_now().await.unwrap();
    drop(a);

    let (mut h, _) = Device::login("alice", &login_key("alice", "hide2024").unwrap(), "web", ds.clone(), mem()).await.unwrap();
    sync_all(&mut [&mut b, &mut h]).await;
    assert_eq!(words(&h, &open), vec!["open words"]);
    assert!(h.history(&secret, 0, 10).is_err() || words(&h, &secret).is_empty());

    let (mut n, _) = Device::login("alice", &login_key("alice", "burumy12").unwrap(), "pad", ds.clone(), mem()).await.unwrap();
    sync_all(&mut [&mut b, &mut n]).await;
    assert_eq!(words(&n, &secret), vec!["secret words"]);
}
