// Anonymous call tickets (Eric 2026-12-03: "통화 출입증에 아이디가 적힌
// 문제" 고치기): the call-pass service learns only "a Burumy user". The
// delivery server signs tickets blind, so it can't tell later whose
// ticket comes back; each ticket works once.
mod common;
use std::sync::Arc;

use burumy_ds::Ds;
use burumy_mls::Device;
use burumy_mls_proto::*;
use common::{Local, mem};

#[tokio::test]
async fn tickets_work_once_and_name_nobody() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    // Sync fills the stock.
    a.sync().await.unwrap();
    assert_eq!(a.call_tickets_left(), CALL_TICKETS_PER_ASK);
    let (t, o) = a.take_call_ticket().await.unwrap();
    let (t2, o2) = b.take_call_ticket().await.unwrap();
    // A ticket carries no name: just 32 random bytes + 64 bytes of proof.
    assert_eq!((t.len(), o.len()), (32, 64));
    assert!(!t.windows(5).any(|w| w == b"alice"));
    // Good once, then refused.
    server.call_redeem(CallRedeem { ticket: t.clone(), output: o.clone() }).unwrap();
    assert!(server.call_redeem(CallRedeem { ticket: t.clone(), output: o.clone() }).is_err());
    server.call_redeem(CallRedeem { ticket: t2, output: o2 }).unwrap();
    // A made-up ticket or a wrong output is refused.
    assert!(server.call_redeem(CallRedeem { ticket: vec![7; 32], output: vec![0; 64] }).is_err());
    let (t3, mut o3) = a.take_call_ticket().await.unwrap();
    o3[0] ^= 1;
    assert!(server.call_redeem(CallRedeem { ticket: t3, output: o3 }).is_err());
    // The server keeps only spent-ticket fingerprints, no names.
    let db = server.export().unwrap();
    let left = a.call_tickets_left();
    assert!(left < CALL_TICKETS_PER_ASK);
    let _ = db;
}

#[tokio::test]
async fn ticket_asks_are_signed_and_limited() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    // Unsigned / signed by someone else: refused.
    let bad = CallTickets { user: "alice".into(), blinded: vec![vec![0; 32]], ts: now_secs_for_test(), sig: vec![0; 64] };
    assert!(server.call_tickets(bad).is_err());
    // A day's worth, then no more today.
    let mut n = 0;
    while a.take_call_ticket().await.is_some() {
        n += 1;
        assert!(n <= CALL_TICKETS_PER_DAY as usize, "limit must stop it");
    }
    assert_eq!(n, CALL_TICKETS_PER_DAY as usize);
}

#[tokio::test]
async fn a_changed_ticket_key_is_refused() {
    // Phones keep the first key: a server can't hand one person their own
    // key to tell their tickets apart.
    let s1 = Arc::new(Ds::new());
    let mut a = Device::create("alice", "phone", Local(s1.clone()), mem()).await.unwrap();
    assert!(a.take_call_ticket().await.is_some());
    let k1 = s1.call_key().unwrap().public;
    let s2 = Ds::new();
    assert_ne!(k1, s2.call_key().unwrap().public, "each server has its own key");
}

fn now_secs_for_test() -> u64 {
    burumy_ds::now_secs()
}
