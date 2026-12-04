// "아이디로 못 찾게" (Eric 2026-12-03): with it on, a stranger who knows
// only my ID can't start a chat with me; my QR / invite link code can, and
// so can people who already share a chat with me.
mod common;
use std::sync::Arc;

use burumy_ds::Ds;
use burumy_mls::Device;
use common::{Local, mem};

#[tokio::test]
async fn hidden_id_needs_the_code() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut me = Device::create("hideme", "phone", ds.clone(), mem()).await.unwrap();
    let mut friend = Device::create("friend", "phone", ds.clone(), mem()).await.unwrap();
    let mut stranger = Device::create("stranger", "phone", ds.clone(), mem()).await.unwrap();
    let mut qr = Device::create("qrperson", "phone", ds.clone(), mem()).await.unwrap();
    // A group with my friend.
    let g = me.create_chat().await.unwrap();
    me.add(&g, &["friend"]).await.unwrap();
    friend.sync().await.unwrap();
    friend.accept_invite(&g).await.unwrap();
    me.sync().await.unwrap();

    assert!(stranger.user_exists("hideme").await.unwrap());
    me.set_id_hidden(true).await.unwrap();
    friend.sync().await.unwrap();

    // A stranger: no such person, and no chat.
    assert!(!stranger.user_exists("hideme").await.unwrap());
    let c = stranger.create_chat().await.unwrap();
    assert!(stranger.add(&c, &["hideme"]).await.is_err());
    // The friend from the group can still start a 1:1.
    let d = friend.create_chat().await.unwrap();
    friend.add(&d, &["hideme"]).await.unwrap();
    // Someone with my QR code can too.
    let code = me.my_find_code().unwrap();
    qr.remember_find("hideme", &code).unwrap();
    assert!(qr.user_exists("hideme").await.unwrap());
    let q = qr.create_chat().await.unwrap();
    qr.add(&q, &["hideme"]).await.unwrap();
    // A wrong code is no better than none.
    stranger.remember_find("hideme", "00112233445566778899aabbccddeeff").unwrap();
    assert!(stranger.add(&c, &["hideme"]).await.is_err());
    // My own new phone still joins my chats (it knows my code).
    // Off again: anyone can find me.
    me.set_id_hidden(false).await.unwrap();
    let mut late = Device::create("late", "phone", ds.clone(), mem()).await.unwrap();
    let l = late.create_chat().await.unwrap();
    late.add(&l, &["hideme"]).await.unwrap();
}
