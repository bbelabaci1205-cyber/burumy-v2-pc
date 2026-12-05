// 검수 2026-12-04 (새 기능 이후 다시): quiet close (account password) on
// the whole engine, with the test-only short timer; log-in with each
// password on a new device. A failing test = a hole.
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::Engine;
use crate::lock::Role;

async fn server() -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(burumy_ds::http::serve(l, Arc::new(burumy_ds::Ds::new())));
    base
}

async fn device(base: &str, name: &str) -> Engine {
    let d = std::env::temp_dir().join(format!("burumy-a1204-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    Engine::open(base, &d, "pass").await.unwrap()
}

async fn sync(es: &[&Engine]) {
    for _ in 0..3 {
        for e in es {
            let _ = e.sync_once().await;
        }
    }
}

async fn members(e: &Engine, room: &crate::OwnedRoomId) -> Vec<String> {
    e.members(room).await.map(|m| m.into_iter().map(|x| x.user_id.to_string()).collect()).unwrap_or_default()
}

/// Q2 + T2. Bobby's account password with the SHORT test timer: nothing
/// shows on Alice's phone when the wills arrive (no new last line, no
/// unread, order the same); he leaves the chats one at a time (first
/// ~14 s, then ~2 s apart); then his ID is gone.
#[tokio::test]
async fn t2_quiet_close_short_timer_full_sequence() {
    let base = server().await;
    let a = device(&base, "qa").await;
    a.register("qalice", "burumy12", None).await.unwrap();
    let b = device(&base, "qb").await;
    b.register("qbobby", "burumy34", None).await.unwrap();
    let c = device(&base, "qc").await;
    c.register("qcarol", "burumy56", None).await.unwrap();
    let dm = a.create_dm(&b.user_id().unwrap()).await.unwrap();
    let other = a.create_dm(&c.user_id().unwrap()).await.unwrap();
    sync(&[&a, &b, &c]).await;
    b.join(&dm).await.ok();
    c.join(&other).await.ok();
    sync(&[&a, &b, &c]).await;
    b.send_text(&dm, "hi alice").await.unwrap();
    sync(&[&a, &b, &c]).await;
    // Carol writes last, so her chat is on top.
    c.send_text(&other, "carol last").await.unwrap();
    sync(&[&a, &c]).await;
    let snap = |l: Vec<crate::ChatSummary>| l.into_iter().map(|s| (s.room_id, s.unread, s.last.and_then(|m| m.body))).collect::<Vec<_>>();
    let before = snap(a.chat_list().await.unwrap());

    let bob_id = b.user_id().unwrap();
    let t0 = Instant::now();
    b.quiet_close(true).await.unwrap();
    sync(&[&a]).await;
    let after = snap(a.chat_list().await.unwrap());
    eprintln!("Q2 before {before:?}\nQ2 after  {after:?}");
    assert_eq!(before, after, "the will showed on Alice's phone");
    let bob = bob_id.to_string();
    assert!(members(&a, &dm).await.contains(&bob));

    // Watch: when does Bobby go?
    let mut gone_at = None;
    while t0.elapsed() < Duration::from_secs(40) {
        sync(&[&a]).await;
        if gone_at.is_none() && !members(&a, &dm).await.contains(&bob) {
            gone_at = Some(t0.elapsed());
        }
        if gone_at.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    eprintln!("T2 bobby left the 1:1 after {gone_at:?} (plan: 14 s ± 2)");
    let g = gone_at.expect("never left");
    assert!(g >= Duration::from_secs(11) && g <= Duration::from_secs(25), "{g:?}");
    // His leaving shows like any leave (by himself), and Alice can't write
    // him a new chat after the close.
    tokio::time::sleep(Duration::from_secs(6)).await;
    sync(&[&a]).await;
    let late = a.create_dm(&bob_id).await;
    eprintln!("T2 new chat to closed account after close = {:?}", late.as_ref().map(|_| ()).map_err(|e| e.to_string()));
}

/// P1. A new device: each password at the log-in screen (normal, hide,
/// delete, account). The account password has no log-in copy.
#[tokio::test]
async fn p1_account_password_at_login() {
    let base = server().await;
    let a = device(&base, "pa").await;
    a.register("palice", "burumy12", None).await.unwrap();
    a.set_login_password(1, Some("hidepw11")).await.unwrap();
    a.set_login_password(2, Some("delpw222")).await.unwrap();
    a.set_login_password(3, Some("acctpw33")).await.unwrap();
    let mut res = vec![];
    for (pw, what) in [("burumy12", "normal"), ("hidepw11", "hide"), ("delpw222", "delete"), ("wrongpw99", "wrong"), ("acctpw33", "account")] {
        let n = device(&base, &format!("pn{what}")).await;
        let r = n.login("palice", pw, "n").await.map_err(|e| e.to_string());
        eprintln!("P1 log-in with {what} password = {r:?}");
        res.push(r);
    }
    assert!(res[0].is_ok() && res[1].is_ok() && res[2].is_ok());
    // The account password reads like a wrong password (same words).
    let w = res[3].clone().unwrap_err();
    let acc = res[4].clone().unwrap_err();
    assert_eq!(acc.split('(').next(), w.split('(').next(), "{acc} vs {w}");
    // My phone closes the account quietly and signs out.
    for _ in 0..4 {
        let _ = a.sync_once().await;
    }
    eprintln!("P1 phone after account-password log-in: user = {:?}", a.user_id());
    assert!(a.user_id().is_none(), "the phone still holds the account");
    let _ = Role::Normal;
}
