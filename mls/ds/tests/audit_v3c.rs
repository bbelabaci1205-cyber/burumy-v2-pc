// v3 보안검수 round 3 (2026-12-02): send times a modified app makes up.
mod common;
use std::sync::Arc;

use burumy_ds::Ds;
use burumy_mls::{Device, Event};
use common::{Local, mem};

/// T1. A member can't make a message look like it was sent long ago
/// (e.g. "you agreed to this last month"): times far from the real
/// arrival time are corrected or flagged.
#[tokio::test]
async fn t1_backdated_message() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    b.sync().await.unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let month_ago = now - 30 * 24 * 3600;
    b.send_at_for_test(&chat, "m.room.message", br#"{"msgtype":"m.text","body":"I said yes"}"#, month_ago).await.unwrap();
    let ev = a.sync().await.unwrap();
    let ts = ev.iter().find_map(|e| match e { Event::Message { kind, ts, .. } if kind == "m.room.message" => Some(*ts), _ => None }).unwrap();
    let off_days = (now as i64 - ts as i64) / 86400;
    eprintln!("T1: message shown as sent {off_days} days ago (really just now)");
    assert!(off_days < 1, "a backdated message shows as sent {off_days} days ago");
}
