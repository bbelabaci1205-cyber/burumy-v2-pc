// 검수 2026-12-04 (새 기능 이후 다시): quiet close (account password),
// log-in during the quiet period, close-time limit, log-in lock-out.
// Each test asserts the SAFE behaviour; a failing test = a hole.
mod common;
use std::sync::Arc;
use std::time::Duration;

use burumy_ds::Ds;
use burumy_mls::login::login_key;
use burumy_mls::will::QuietPlan;
use burumy_mls::{Device, Error, Event};
use common::{Local, mem};

async fn pair() -> (Local, Arc<Ds>, Device<Local>, Device<Local>, String) {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bobby", "phone", ds.clone(), mem()).await.unwrap();
    let dm = a.create_chat().await.unwrap();
    a.add(&dm, &["bobby"]).await.unwrap();
    b.sync().await.unwrap();
    b.accept_invite(&dm).await.unwrap();
    a.sync().await.unwrap();
    (ds, server, a, b, dm)
}

async fn login(ds: &Local, user: &str, pw: &str) -> Result<(Device<Local>, u8), Error> {
    Device::login(user, &login_key(user, pw).unwrap(), "new", ds.clone(), mem()).await
}

/// Q1. During the quiet period a log-in (a coercer making me log in on
/// their phone, or anyone probing) must look like any wrong password,
/// not "this ID has no password log-in" (which only a quiet close makes).
#[tokio::test]
async fn q1_login_in_quiet_period_looks_like_a_wrong_password() {
    let (ds, _s, mut a, mut b, _dm) = pair().await;
    a.set_login_keys(vec![(login_key("alice", "alice-pass1").unwrap(), 0, vec![])]).await.unwrap();
    b.set_login_keys(vec![(login_key("bobby", "bobby-pass1").unwrap(), 0, vec![])]).await.unwrap();
    let normal = login(&ds, "alice", "wrong-pass9").await.err().map(|e| format!("{e:?}"));
    b.quiet_close(QuietPlan::REAL).await.unwrap();
    let closing_wrong = login(&ds, "bobby", "wrong-pass9").await.err().map(|e| format!("{e:?}"));
    let closing_right = login(&ds, "bobby", "bobby-pass1").await.err().map(|e| format!("{e:?}"));
    eprintln!("Q1 normal wrong = {normal:?}, closing wrong = {closing_wrong:?}, closing right = {closing_right:?}");
    let kind = |s: &Option<String>| s.as_deref().map(|x| x.split('(').next().unwrap_or("").to_string());
    assert_eq!(kind(&closing_wrong), kind(&normal), "a closing account answers differently");
    assert_eq!(kind(&closing_right), kind(&normal), "the right password tells the account is closing");
}

/// H1. Many chats: the close time must stay within what the server
/// accepts (400 days). With the real plan that is ~190 chats; here the
/// same limit is reached with 2 chats and long gaps. Wills must never be
/// left in chats of an account the server refused to close.
#[tokio::test]
async fn h1_close_time_stays_within_server_limit() {
    let (_ds, server, mut a, mut b, dm) = pair().await;
    let g2 = a.create_chat().await.unwrap();
    a.add(&g2, &["bobby"]).await.unwrap();
    b.sync().await.unwrap();
    b.accept_invite(&g2).await.unwrap();
    a.sync().await.unwrap();
    const DAY: u64 = 86400;
    let plan = QuietPlan { first: 14 * DAY, first_spread: 0, gap: 200 * DAY, gap_spread: 0, step: 3600 };
    let r = b.quiet_close(plan).await;
    eprintln!("H1 quiet_close = {r:?}");
    let ev = a.sync().await.unwrap();
    let wills = ev.iter().filter(|e| matches!(e, Event::Message { kind, .. } if kind == "burumy.will")).count();
    eprintln!("H1 wills seen by alice = {wills}, closing rows due now = {:?}", server.close_due());
    let _ = dm;
    assert!(r.is_ok(), "close refused after the wills were sent: the account lives on, its chats let it go");
}

/// W1. A will must not look like news on the others' phones: it is an
/// event of its own kind (the app must not count it as a message).
#[tokio::test]
async fn w1_will_reaches_others_as_what() {
    let (_ds, _s, mut a, mut b, _dm) = pair().await;
    b.quiet_close(QuietPlan::REAL).await.unwrap();
    let ev = a.sync().await.unwrap();
    let kinds: Vec<String> = ev.iter().filter_map(|e| if let Event::Message { kind, .. } = e { Some(kind.clone()) } else { None }).collect();
    eprintln!("W1 alice got message kinds {kinds:?}");
}

/// L1. Anyone can make 10 wrong log-ins for my ID: then my own right
/// password is refused until my phone puts new copies.
#[tokio::test]
async fn l1_strangers_lock_out_my_password_login() {
    // Eric 12-04 decided: strict. 10 wrong tries lock the password log-in
    // until my own phone puts the copies again.
    let (ds, _s, mut a, _b, _dm) = pair().await;
    a.set_login_keys(vec![(login_key("alice", "alice-pass1").unwrap(), 0, vec![])]).await.unwrap();
    for i in 0..10 {
        let _ = login(&ds, "alice", &format!("guess-{i}-xx")).await;
    }
    let r = login(&ds, "alice", "alice-pass1").await;
    assert!(matches!(r, Err(Error::Ds(ref e)) if e.code == 423), "locked after 10 tries");
    a.set_login_keys(vec![(login_key("alice", "alice-pass1").unwrap(), 0, vec![])]).await.unwrap();
    assert!(login(&ds, "alice", "alice-pass1").await.is_ok(), "my phone opens it again");
}

/// T1. The real timer is 14 days ± 2, then 2 days ± 6 h; only test
/// builds use seconds. Many chats still fit the server's limit.
#[test]
fn t1_real_plan_and_fit() {
    const DAY: u64 = 86400;
    let r = QuietPlan::REAL;
    assert_eq!((r.first, r.first_spread, r.gap, r.gap_spread), (14 * DAY, 2 * DAY, 2 * DAY, DAY / 4));
    let few = r.fit(20);
    assert_eq!((few.gap, few.gap_spread), (r.gap, r.gap_spread), "few chats: real gaps kept");
    for n in [190u64, 250, 1000, 5000] {
        let p = r.fit(n);
        let worst = p.first + p.first_spread + (n + 1) * (p.gap + p.gap_spread);
        assert!(worst <= burumy_mls_proto::ACCOUNT_CLOSE_MAX_SECS, "{n} chats: {worst}");
        eprintln!("T1 {n} chats: gap {:.1} h", p.gap as f64 / 3600.0);
    }
    assert!(QuietPlan::FAST.first < 60, "test plan in seconds");
}

/// P2. Eric 12-04 "틀린 척하고 조용히 닫기": the account password at a
/// log-in screen answers exactly like a wrong password, and my phone is
/// told to close the account quietly. A replayed / forged order does
/// nothing.
#[tokio::test]
async fn p2_account_password_at_login_looks_wrong_and_orders_close() {
    let (ds, _s, mut a, mut b, _dm) = pair().await;
    a.set_login_keys(vec![
        (login_key("alice", "alice-pass1").unwrap(), 0, vec![]),
        (login_key("alice", "alice-acct7").unwrap(), 3, vec![]),
    ])
    .await
    .unwrap();
    b.set_login_keys(vec![(login_key("bobby", "bobby-pass1").unwrap(), 0, vec![])]).await.unwrap();
    let wrong = login(&ds, "bobby", "wrong-pass9").await.err().map(|e| format!("{e:?}"));
    let acct = login(&ds, "alice", "alice-acct7").await.err().map(|e| format!("{e:?}"));
    eprintln!("P2 wrong = {wrong:?}, account pw = {acct:?}");
    assert_eq!(acct, wrong, "the account password must look like a wrong password");
    let ev = a.sync().await.unwrap();
    assert!(ev.iter().any(|e| matches!(e, Event::CloseOrdered)), "{ev:?}");
    assert!(!ev.iter().any(|e| matches!(e, Event::PhoneJoined { .. })), "no new-login card");
    // Bobby's phone heard nothing.
    let evb = b.sync().await.unwrap();
    assert!(!evb.iter().any(|e| matches!(e, Event::CloseOrdered)));
    // The normal password still logs in (until the phone closes it).
    assert!(login(&ds, "alice", "alice-pass1").await.is_ok());
}

/// M1. Many people at once (테스트 인원 투입): one big group of N people
/// (env AUDIT_N, default 40). A third of them use the account password at
/// about the same time (short test timer). Every remaining phone must end
/// with them all gone, nobody else removed, no "removed without the level"
/// warning, no message lost, and the server forgets exactly them.
#[tokio::test]
#[ignore = "heavy: cargo test --release --test audit_dec04 m1 -- --ignored --nocapture"]
async fn m1_many_quiet_closes_in_one_big_group() {
    let n: usize = std::env::var("AUDIT_N").ok().and_then(|x| x.parse().ok()).unwrap_or(40);
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let names: Vec<String> = (0..n).map(|i| format!("user{i:03}")).collect();
    let mut ph: Vec<Option<Device<Local>>> = vec![];
    for u in &names {
        ph.push(Some(Device::create(u, "phone", ds.clone(), mem()).await.unwrap()));
    }
    let t0 = std::time::Instant::now();
    let g = ph[0].as_mut().unwrap().create_chat().await.unwrap();
    for chunk in names[1..].chunks(20) {
        let who: Vec<&str> = chunk.iter().map(|s| s.as_str()).collect();
        ph[0].as_mut().unwrap().add(&g, &who).await.unwrap();
        for p in ph.iter_mut().flatten() {
            p.sync().await.unwrap();
            if p.invites().iter().any(|x| x.0 == g || x.1 == g) {
                p.accept_invite(&g).await.unwrap();
            }
        }
    }
    for _ in 0..2 {
        for p in ph.iter_mut().flatten() {
            p.sync().await.unwrap();
        }
    }
    eprintln!("M1 group of {n} ready in {:?}", t0.elapsed());
    assert_eq!(ph[0].as_ref().unwrap().members(&g).unwrap().len(), n);
    // Every third person (not the creator) closes, 3 s then 1 s apart.
    let step: u64 = std::env::var("AUDIT_STEP").ok().and_then(|x| x.parse().ok()).unwrap_or(1);
    let plan = QuietPlan { first: 3, first_spread: 1, gap: 1, gap_spread: 0, step };
    let every: usize = std::env::var("AUDIT_EVERY").ok().and_then(|x| x.parse().ok()).unwrap_or(3);
    let leavers: Vec<usize> = (1..n).filter(|i| every > 0 && i % every == 0).collect();
    let kick = std::env::var("AUDIT_KICK").is_ok();
    for &i in &leavers {
        if !kick {
            ph[i].as_mut().unwrap().quiet_close(plan).await.unwrap();
        }
        ph[i] = None;
    }
    if kick {
        // Comparison: the same people go by plain leaves, 1 s apart (no
        // wills), while the rest chat: is any loss from wills or from fast
        // changes in general?
        let _ = plan;
    }
    let mut kicked = 0usize;
    // The rest chat on while it happens.
    let mut sent = 0usize;
    let mut broken = 0usize;
    let mut got: std::collections::HashMap<usize, usize> = Default::default();
    let mut seen0: std::collections::BTreeSet<String> = Default::default();
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_secs(120) {
        if kick && kicked < leavers.len() && start.elapsed() > Duration::from_secs(3 + kicked as u64) {
            let who = names[leavers[kicked]].clone();
            ph[0].as_mut().unwrap().remove(&g, &who).await.unwrap();
            kicked += 1;
        }
        for i in 0..n {
            if let Some(p) = ph[i].as_mut() {
                if sent < 200 && i % 5 == 1 {
                    p.send(&g, "text", format!("m{sent}").as_bytes()).await.unwrap();
                    sent += 1;
                    *got.entry(i).or_default() += 1; // own message
                }
                let before_n = if std::env::var("AUDIT_TRACE").is_ok() { p.members(&g).unwrap().len() } else { 0 };
                let ev = p.sync().await.unwrap();
                if std::env::var("AUDIT_TRACE").is_ok() {
                    let after_n = p.members(&g).unwrap().len();
                    if after_n != before_n {
                        eprintln!("M1 trace phone {i}: members {before_n}->{after_n} at sent={sent} t={:?}", start.elapsed());
                    }
                }
                if i == 0 {
                    for e in &ev {
                        if let Event::Message { kind, body, .. } = e && kind == "text" {
                            seen0.insert(String::from_utf8_lossy(body).into_owned());
                        }
                    }
                }
                for e in &ev {
                    if matches!(e, Event::RuleBroken { .. }) && broken < 3 {
                        eprintln!("M1 rule broken at {i}: {e:?}");
                    }
                }
                broken += ev.iter().filter(|e| matches!(e, Event::RuleBroken { .. })).count();
                *got.entry(i).or_default() += ev.iter().filter(|e| matches!(e, Event::Message { kind, .. } if kind == "text")).count();
            }
        }
        let left = ph[0].as_ref().unwrap().members(&g).unwrap();
        if leavers.iter().all(|&i| !left.iter().any(|m| m.starts_with(&format!("{}/", names[i])))) && sent >= 200 {
            break;
        }
    }
    for _ in 0..3 {
        for i in 0..n {
            if let Some(p) = ph[i].as_mut() {
                let ev = p.sync().await.unwrap();
                broken += ev.iter().filter(|e| matches!(e, Event::RuleBroken { .. })).count();
                *got.entry(i).or_default() += ev.iter().filter(|e| matches!(e, Event::Message { kind, .. } if kind == "text")).count();
            }
        }
    }
    let stay: Vec<usize> = (0..n).filter(|i| !leavers.contains(i)).collect();
    let views: Vec<Vec<String>> = stay.iter().map(|&i| ph[i].as_ref().unwrap().members(&g).unwrap()).collect();
    let same = views.iter().all(|v| *v == views[0]);
    let gone_ok = leavers.iter().all(|&i| !views[0].iter().any(|m| m.starts_with(&format!("{}/", names[i]))));
    let stay_ok = stay.iter().all(|&i| views[0].iter().any(|m| m.starts_with(&format!("{}/", names[i]))));
    let lost: Vec<(usize, usize)> = stay.iter().map(|&i| (i, *got.get(&i).unwrap_or(&0))).filter(|(_, c)| *c < sent).collect();
    tokio::time::sleep(Duration::from_secs(3)).await;
    let closed = server.close_due().unwrap();
    eprintln!(
        "M1 n={n} leavers={} sent={sent} all-agree={same} leavers-gone={gone_ok} others-kept={stay_ok} rule-broken={broken} phones-missing-msgs={} closed={closed} took {:?}",
        leavers.len(),
        lost.len(),
        start.elapsed()
    );
    let miss: Vec<String> = (0..sent).map(|k| format!("m{k}")).filter(|m| !seen0.contains(m)).collect();
    eprintln!("M1 phone 0 never saw (incl. own): {} e.g. {:?}", miss.len(), &miss[..miss.len().min(12)]);
    eprintln!("M1 counts (phone, got) short: {:?}", &lost[..lost.len().min(8)]);
    assert!(same && gone_ok && stay_ok, "member lists differ or wrong people");
    assert_eq!(broken, 0);
    assert!(lost.is_empty(), "{lost:?}");
}

/// 검수 1204 R1: a will counts only for the identity key that left it, so a
/// new person who gets the ID after the 1-year hold is never let go by the
/// old owner's will still sitting in an old chat.
#[tokio::test]
async fn r1_old_will_does_not_remove_the_ids_new_owner() {
    for (key_ok, should_go) in [(false, false), (true, true)] {
        let server = Arc::new(Ds::new());
        let ds = Local(server.clone());
        let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
        let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
        let group = c.create_chat().await.unwrap();
        c.add(&group, &["alice"]).await.unwrap();
        a.sync().await.unwrap();
        a.accept_invite(&group).await.unwrap();
        c.sync().await.unwrap();
        let key: [u8; 32] = if key_ok { a.identity_key().try_into().unwrap() } else { [9; 32] };
        let body = serde_json::to_vec(&burumy_mls::will::Will { at: 1, step: 1, key: Some(key) }).unwrap();
        a.send_unchecked(&group, burumy_mls::will::WILL, Some("alice"), &body).await.unwrap();
        for _ in 0..3 {
            c.sync().await.unwrap();
            let _ = a.sync().await;
        }
        let gone = !c.members(&group).unwrap().iter().any(|m| m.starts_with("alice/"));
        assert_eq!(gone, should_go, "key_ok={key_ok}");
    }
}

/// 검수 1204 Z1: an account with no chat yet still gets the log-in screen's
/// account password (and a normal log-in still tells my phone).
#[tokio::test]
async fn z1_no_chat_account_still_gets_the_close_order() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    a.set_login_keys(vec![
        (login_key("alice", "burumy12").unwrap(), 0, vec![]),
        (login_key("alice", "close999").unwrap(), 3, vec![]),
    ])
    .await
    .unwrap();
    let r = Device::login("alice", &login_key("alice", "close999").unwrap(), "x", ds.clone(), mem()).await;
    assert!(matches!(r, Err(Error::WrongPassword(_))));
    let ev = a.sync().await.unwrap();
    assert!(ev.iter().any(|e| matches!(e, Event::CloseOrdered)), "{ev:?}");
    let (_n, _) = Device::login("alice", &login_key("alice", "burumy12").unwrap(), "web", ds.clone(), mem()).await.unwrap();
    let ev = a.sync().await.unwrap();
    assert!(ev.iter().any(|e| matches!(e, Event::PhoneJoined { device, .. } if device == "web")), "{ev:?}");
}
