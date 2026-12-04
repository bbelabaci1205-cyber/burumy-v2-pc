// Step 11: my mailbox changes now and then; nothing gets lost on the way.
mod common;
use std::sync::Arc;

use burumy_ds::Ds;
use burumy_mls::{Device, Event};
use common::{Local, mem};

fn bodies(ev: &[Event]) -> Vec<String> {
    ev.iter()
        .filter_map(|e| if let Event::Message { body, kind, .. } = e && kind == "text" { Some(String::from_utf8_lossy(body).into_owned()) } else { None })
        .collect()
}

#[tokio::test]
async fn new_mailbox_without_losing_messages() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob", "carol"]).await.unwrap();
    for d in [&mut b, &mut c, &mut a] {
        d.sync().await.unwrap();
    }
    // Both said yes (a chat still waiting for my yes isn't told about a
    // new mailbox: see server_keeps.rs).
    b.accept_invite(&chat).await.unwrap();
    c.accept_invite(&chat).await.unwrap();
    for d in [&mut a, &mut b, &mut c] {
        d.sync().await.unwrap();
    }
    b.set_wake(b"wake-bob").await.unwrap();
    server.take_wakes();

    b.rotate_mailbox().await.unwrap();
    assert_eq!(b.old_mailboxes(), 1);
    // Alice hasn't heard yet: she writes to the old mailbox; Bob still gets it.
    a.send(&chat, "text", b"to old").await.unwrap();
    assert_eq!(bodies(&b.sync().await.unwrap()), vec!["to old"]);
    // After hearing Bob's new mailbox, messages go there (and wake him).
    a.sync().await.unwrap();
    c.sync().await.unwrap();
    std::thread::sleep(std::time::Duration::from_millis(10));
    server.take_wakes();
    c.send(&chat, "text", b"to new").await.unwrap();
    assert_eq!(server.take_wakes(), vec![b"wake-bob".to_vec()]);
    assert_eq!(bodies(&b.sync().await.unwrap()), vec!["to new"]);
    // Changes still work after rotation.
    a.remove(&chat, "carol").await.unwrap();
    b.sync().await.unwrap();
    assert_eq!(b.members(&chat).unwrap(), vec!["alice/phone", "bob/phone"]);
    b.send(&chat, "text", b"bye carol").await.unwrap();
    assert_eq!(bodies(&a.sync().await.unwrap()), vec!["to new", "bye carol"]);
}

/// Anyone can drop envelopes in a first-contact mailbox (its stamp is in the
/// phone book). A broken one, even with a wrong-size post-quantum part, is
/// skipped: it must never crash the phone.
#[tokio::test]
async fn broken_envelope_from_a_stranger() {
    use burumy_mls_proto::*;
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let intro = server.claim(Claim { user: "bob".into(), find: None, pass: None, ask: None }).unwrap().devices[0].intro.clone();
    // TLS form of an HPKE ciphertext: 9-byte KEM part, 30-byte body.
    let mut blob = vec![9u8];
    blob.extend_from_slice(&[1; 9]);
    blob.push(30);
    blob.extend_from_slice(&[2; 30]);
    server.send(Send { qid: intro.qid.clone(), token: intro.token.clone(), blob }).unwrap();
    server.send(Send { qid: intro.qid, token: intro.token, blob: vec![0xff; 50] }).unwrap();
    b.sync().await.unwrap();
    // Still works afterwards.
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    b.sync().await.unwrap();
    assert_eq!(b.members(&chat).unwrap().len(), 2);
}

/// A cheat publishes join cards whose encryption key has the wrong size
/// (signed properly). Adding them must fail cleanly, not crash the phone.
#[tokio::test]
async fn card_with_a_wrong_size_key() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut m = Device::create("mallory", "phone", ds.clone(), mem()).await.unwrap();
    // Use up Mallory's real cards; the last one stays, so publish again
    // with only the bad one after draining.
    for _ in 0..20 {
        let _ = server.claim(burumy_mls_proto::Claim { user: "mallory".into(), find: None, pass: None, ask: None });
    }
    m.publish_bad_cards(9).await.unwrap();
    // The last real card goes first (oldest first); then only the bad one.
    let _ = server.claim(burumy_mls_proto::Claim { user: "mallory".into(), find: None, pass: None, ask: None });
    let chat = a.create_chat().await.unwrap();
    let r = a.add(&chat, &["mallory"]).await;
    assert!(r.is_err(), "bad card must be refused");
    // Alice's phone still works.
    assert_eq!(a.members(&chat).unwrap(), vec!["alice/phone"]);
    let _ = m.sync().await;
}

/// Time blur: a message to many phones goes out spread over a short time
/// in random order (the server can't line mailboxes up by arrival time).
/// Nothing shows as stuck, and each mailbox still gets things in order.
#[tokio::test]
async fn send_time_spread() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut others = vec![];
    for n in ["bob", "carol", "dave"] {
        others.push(Device::create(n, "phone", ds.clone(), mem()).await.unwrap());
    }
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob", "carol", "dave"]).await.unwrap();
    for d in others.iter_mut() {
        d.sync().await.unwrap();
    }
    a.sync().await.unwrap();

    a.set_send_spread(1500);
    a.send(&chat, "text", b"one").await.unwrap();
    a.send(&chat, "text", b"two").await.unwrap();
    // Some envelopes wait on purpose; the app doesn't show "sending".
    assert!(a.next_send_ms().is_some());
    assert!(a.unsent().is_empty());
    let mut got = vec![];
    for d in others.iter_mut() {
        got.push(bodies(&d.sync().await.unwrap()));
    }
    assert!(got.iter().map(Vec::len).sum::<usize>() < 6, "everyone got everything at once");

    tokio::time::sleep(std::time::Duration::from_millis(1600)).await;
    a.sync().await.unwrap();
    assert!(a.next_send_ms().is_none());
    for (d, early) in others.iter_mut().zip(got) {
        // What came early plus the rest: everything, "one" before "two".
        let all = [early, bodies(&d.sync().await.unwrap())].concat();
        assert_eq!(all, vec!["one", "two"]);
    }
}

/// Step 13: someone who knows the chat (an ex-member) sends piles of fake
/// "future" letters. Far-ahead ones are dropped, only so many wait, and
/// the chat keeps working.
#[tokio::test]
async fn fake_future_letters_dont_pile_up() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    b.sync().await.unwrap();
    a.sync().await.unwrap();
    let cur = b.epoch_for_test(&chat).unwrap();
    // An MLS private message (RFC 9420 wire form) with any epoch we like.
    let fake = |epoch: u64, n: u8| {
        let mut m = vec![0, 1, 0, 2, 1, b'g'];
        m.extend_from_slice(&epoch.to_be_bytes());
        m.extend_from_slice(&[1, 0, 1, n, 1, n]);
        m
    };
    assert_eq!(b.receive_mls_for_test(&chat, fake(cur + 10_000, 0)).await.unwrap(), 0);
    let mut waiting = 0;
    for i in 0..1500u32 {
        waiting = b.receive_mls_for_test(&chat, fake(cur + 1, i as u8)).await.unwrap();
    }
    assert_eq!(waiting, 1000);
    a.send(&chat, "text", b"still fine").await.unwrap();
    assert_eq!(bodies(&b.sync().await.unwrap()), vec!["still fine"]);
}
