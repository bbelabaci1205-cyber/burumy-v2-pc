// v3 보안검수 (2026-12-02): attacks by a modified app or a stranger.
// Each test asserts the SAFE behaviour; a failing test = a hole found.
mod common;
use std::sync::Arc;

use burumy_ds::{Ds, DsError};
use burumy_mls::{Device, Event};
use burumy_mls_proto::*;
use common::{Local, mem};

async fn sync_all(ds: &mut [&mut Device<Local>]) -> Vec<Vec<Event>> {
    let mut out = vec![vec![]; ds.len()];
    for _ in 0..3 {
        for (i, d) in ds.iter_mut().enumerate() {
            out[i].append(&mut d.sync().await.unwrap());
        }
    }
    out
}

/// A1. An ordinary member (level 0) can't get the maker removed by sending
/// a bare "remove" proposal that an honest phone then carries out.
#[tokio::test]
async fn a1_member_cant_remove_others_by_proposal() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob", "carol"]).await.unwrap();
    sync_all(&mut [&mut a, &mut b, &mut c]).await;
    // Bob (level 0) may not remove Carol himself.
    assert!(b.remove(&chat, "carol").await.is_err());
    // Modified app: a bare proposal instead.
    b.propose_remove_for_test(&chat, "carol").await.unwrap();
    let ev = sync_all(&mut [&mut a, &mut b, &mut c]).await;
    let still_in = a.members(&chat).unwrap().iter().any(|m| m.starts_with("carol/"));
    let warned = ev[0].iter().chain(ev[2].iter()).any(|e| matches!(e, Event::RuleBroken { .. }));
    eprintln!("A1: carol still in = {still_in}, warning shown = {warned}");
    assert!(still_in, "a level-0 member got carol removed through alice's phone (no warning: {})", !warned);
}

/// A2. A member can't slip in a phone named after someone else (made with
/// another identity key) and so teach other members a fake key for them.
#[tokio::test]
async fn a2_member_cant_plant_fake_identity() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    // The real Dave is on our server.
    let _dave = Device::create("dave", "phone", ds.clone(), mem()).await.unwrap();
    // The attacker makes a fake "dave" on a server of its own.
    let other = Local(Arc::new(Ds::new()));
    let _fake = Device::create("dave", "evil", other.clone(), mem()).await.unwrap();
    let card = other.0.claim(Claim { user: "dave".into(), find: None, pass: None, ask: None }).unwrap().devices.remove(0);
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["carol"]).await.unwrap();
    sync_all(&mut [&mut a, &mut c]).await;
    // Alice (attacker, any member) adds the fake phone, skipping the phone book.
    a.add_card_unchecked(&chat, "dave/evil", &card.key_package, card.intro).await.unwrap();
    let ev = sync_all(&mut [&mut a, &mut c]).await;
    let fake_in = c.members(&chat).unwrap().iter().any(|m| m == "dave/evil");
    let warned = ev[1].iter().any(|e| matches!(e, Event::IdentityProblem { .. } | Event::IdentityChanged { .. } | Event::RuleBroken { .. }));
    // Carol later tries to start a chat with the REAL Dave.
    let chat2 = c.create_chat().await.unwrap();
    let real_add = c.add(&chat2, &["dave"]).await;
    eprintln!("A2: fake in carol's list = {fake_in}, carol warned = {warned}, carol can add real dave = {:?}", real_add.is_ok());
    assert!(warned || !fake_in, "carol saw a fake 'dave' join with no warning");
    assert!(real_add.is_ok(), "carol's phone now trusts the fake dave key and refuses the real one: {real_add:?}");
}

/// S1. A stranger can't block everyone from finding a person by looking
/// them up over and over.
#[tokio::test]
async fn s1_lookups_cant_lock_a_person_out() {
    let ds = Arc::new(Ds::new());
    let l = Local(ds.clone());
    let _v = Device::create("victim", "phone", l.clone(), mem()).await.unwrap();
    // A stranger: 30 lookups (no account needed).
    for _ in 0..30 {
        let _ = ds.uik_get(UikGet { user: "victim".into(), find: None });
    }
    // A friend now wants to start a chat with the victim.
    let mut f = Device::create("friend", "phone", l.clone(), mem()).await.unwrap();
    let chat = f.create_chat().await.unwrap();
    let r = f.add(&chat, &["victim"]).await;
    eprintln!("S1: friend's add after 30 stranger lookups = {r:?}");
    assert!(r.is_ok(), "30 lookups by a stranger blocked a friend from adding the victim for 10 minutes");
}

/// S2. A stranger can't use up the whole media space by reserving uploads
/// it never sends.
#[tokio::test]
async fn s2_reservations_cant_fill_media_space() {
    // 10 GB server for the test.
    let ds = Ds::new().with_media_limit(10 << 30);
    let mut n = 0;
    let mut size = MEDIA_MAX_CHUNKS;
    let mut i = 0u32;
    while size >= 1 && i < 10_000 {
        i += 1;
        let mut id = vec![0u8; 32];
        id[..4].copy_from_slice(&i.to_be_bytes());
        if ds.blob_create(BlobCreate { id, token: vec![7; 32], chunks: size }).is_err() {
            size /= 2;
            continue;
        }
        n += 1;
    }
    // An honest 1-piece photo afterwards.
    let r = ds.blob_create(BlobCreate { id: vec![9; 32], token: vec![1; 32], chunks: 1 });
    eprintln!("S2: empty reservations accepted = {n} (each {} MB), honest upload = {r:?}", MEDIA_MAX_CHUNKS as u64 * 64 / 1024);
    assert_ne!(r, Err(DsError::Full), "{n} empty reservations (no bytes sent) filled the media space");
}
