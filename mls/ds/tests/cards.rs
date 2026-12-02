// One-time cards (MLS key packages): a person can be added to many chats,
// far more than the cards one phone puts in the phone book at a time.
mod common;
use std::sync::Arc;

use burumy_ds::Ds;
use burumy_mls::Device;
use common::{Local, mem};

#[tokio::test]
async fn added_to_many_chats_over_time() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let mut made = vec![];
    for i in 0..45 {
        let chat = a.create_chat().await.unwrap();
        a.add(&chat, &["bob"]).await.unwrap();
        // Bob's phone is on: it reads each invitation as it comes.
        b.sync().await.unwrap();
        a.sync().await.unwrap();
        made.push(chat);
        assert_eq!(b.invites().len(), i + 1, "chat {i}");
    }
}

/// Bob's phone is off while he is added to more chats than he has cards:
/// the last-resort card keeps working, he is in all of them when back.
#[tokio::test]
async fn added_while_away_past_all_cards() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    for _ in 0..40 {
        let chat = a.create_chat().await.unwrap();
        a.add(&chat, &["bob"]).await.unwrap();
    }
    b.sync().await.unwrap();
    assert_eq!(b.invites().len(), 40);
    // And new cards went in: later additions use fresh ones again.
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    b.sync().await.unwrap();
    assert_eq!(b.invites().len(), 41);
}
