// Step 10: call keys come from the chat's MLS secrets.
mod common;
use std::sync::Arc;

use burumy_ds::Ds;
use burumy_mls::Device;
use common::{Local, mem};

#[tokio::test]
async fn same_key_for_members_new_key_after_a_change() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob", "carol"]).await.unwrap();
    b.sync().await.unwrap();
    c.sync().await.unwrap();
    let ka = a.call_key(&chat, "call-1").unwrap();
    assert_eq!(b.call_key(&chat, "call-1").unwrap(), ka);
    assert_eq!(c.call_key(&chat, "call-1").unwrap(), ka);
    assert_eq!(ka.1.len(), 32);
    // Another call: another key.
    assert_ne!(a.call_key(&chat, "call-2").unwrap().1, ka.1);
    // Carol removed: the key changes, and she can't get the new one.
    a.remove(&chat, "carol").await.unwrap();
    b.sync().await.unwrap();
    c.sync().await.unwrap();
    let ka2 = a.call_key(&chat, "call-1").unwrap();
    assert!(ka2.0 > ka.0);
    assert_ne!(ka2.1, ka.1);
    assert_eq!(b.call_key(&chat, "call-1").unwrap(), ka2);
    assert!(c.call_key(&chat, "call-1").is_err());
    assert!(a.call_key(&chat, "").is_err());
}
