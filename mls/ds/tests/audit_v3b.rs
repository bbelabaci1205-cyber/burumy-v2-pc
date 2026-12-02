// v3 보안검수 round 2 (2026-12-02): accounts, ids, info exposure.
// Each test asserts the SAFE behaviour; a failing test = a hole found.
mod common;
use std::sync::Arc;

use burumy_ds::Ds;
use burumy_mls::Device;
use common::{Local, mem};

/// X1. IDs that look like someone else's (Cyrillic letter, capitals,
/// spaces, emoji) are refused by the server, as Matrix did on v2.
#[tokio::test]
async fn x1_lookalike_ids_refused() {
    let ds = Local(Arc::new(Ds::new()));
    let _real = Device::create("minji", "phone", ds.clone(), mem()).await.unwrap();
    let mut took = vec![];
    for fake in ["m\u{0456}nji", "Minji", "minji ", "min ji", "minji\u{200b}", "민지", "minji😀"] {
        if Device::create(fake, "phone", ds.clone(), mem()).await.is_ok() {
            took.push(format!("{fake:?}"));
        }
    }
    eprintln!("X1: look-alike ids accepted: {took:?}");
    assert!(took.is_empty(), "server accepted look-alike ids: {took:?}");
}

/// X2. Company-held names (reserved on v2: burumy, admin, support …) can't
/// be taken by anyone who signs up first.
#[tokio::test]
async fn x2_reserved_ids_refused() {
    // Brands are on the server's own list (BURUMY_DS_RESERVED); our own
    // words are built in.
    let list = std::env::temp_dir().join(format!("burumy-reserved-{}", std::process::id()));
    std::fs::write(&list, "samsung\n").unwrap();
    unsafe { std::env::set_var("BURUMY_DS_RESERVED", &list) };
    let ds = Local(Arc::new(Ds::new()));
    let mut took = vec![];
    for name in ["burumy", "admin", "support", "official", "samsung"] {
        if Device::create(name, "phone", ds.clone(), mem()).await.is_ok() {
            took.push(name);
        }
    }
    eprintln!("X2: reserved ids taken by a stranger: {took:?}");
    assert!(took.is_empty(), "reserved ids can be taken: {took:?}");
}

/// X3. One person can't use up the identity-token table for everyone
/// (call pass / trust list log-ins).
#[tokio::test]
async fn x3_one_person_cant_fill_id_tokens() {
    let ds = Arc::new(Ds::new());
    let l = Local(ds.clone());
    let a = Device::create("flood", "phone", l.clone(), mem()).await.unwrap();
    let b = Device::create("honest", "phone", l.clone(), mem()).await.unwrap();
    let mut n = 0;
    for _ in 0..2_001 {
        if a.identity_token().await.is_err() {
            break;
        }
        n += 1;
    }
    let r = b.identity_token().await;
    eprintln!("X3: tokens one person got = {n}, honest person's token = {:?}", r.as_ref().map(|_| "ok"));
    assert!(r.is_ok(), "one person filled the token table ({n}); honest person refused");
}

/// X4. Accounts: how many can one place make with no invite code / login?
/// (Records the number; v2 needed an invite code.)
#[tokio::test]
async fn x4_unlimited_accounts() {
    let ds = Local(Arc::new(Ds::new()));
    let mut n = 0;
    for i in 0..200 {
        if Device::create(&format!("bot{i:04}"), "phone", ds.clone(), mem()).await.is_ok() {
            n += 1;
        }
    }
    eprintln!("X4: accounts made without any code = {n}/200");
    assert!(n < 200, "200 accounts made in a row with no invite code or login");
}
