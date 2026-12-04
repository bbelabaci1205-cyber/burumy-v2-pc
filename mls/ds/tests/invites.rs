// 하루 초대 200명 (v1/v2 rule) on the new engine: adding someone takes an
// anonymous invite pass (200 a day per account); people who asked to come
// in (invite link, join request) and my own new phones take none. The
// server never learns who added whom.
mod common;
use std::sync::Arc;

use burumy_ds::{Ds, DsError};
use burumy_mls::{Device, Event, invites::INVITES_USED_UP, joins::JoinLink};
use burumy_mls_proto::*;
use common::{Local, mem};

fn joined(ev: &[Event]) -> bool {
    ev.iter().any(|e| matches!(e, Event::Joined { .. }))
}

async fn link(a: &mut Device<Local>, ds: &Local, name: &str) -> Device<Local> {
    let mut req = Device::link_request(ds).await.unwrap();
    let ds2 = match Device::finish_link(&mut req, ds.clone(), mem()).await.unwrap() {
        Ok(_) => panic!("too early"),
        Err(d) => d,
    };
    a.send_link(&req.qr, name).await.unwrap();
    let l = match Device::finish_link(&mut req, ds2, mem()).await.unwrap() {
        Ok(l) => l,
        Err(_) => panic!("link not received"),
    };
    a.sync().await.unwrap();
    l
}

#[tokio::test]
async fn two_hundred_invites_a_day() {
    let server = Arc::new(Ds::new());
    server.invite_rules(true);
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let _d = Device::create("dave", "phone", ds.clone(), mem()).await.unwrap();

    // A normal invite: one pass, nothing to see for the person.
    let g = a.create_chat().await.unwrap();
    a.add(&g, &["bob"]).await.unwrap();
    assert!(joined(&b.sync().await.unwrap()) || !b.invites().is_empty());

    // Straight to the server with no pass, or a pass used twice: refused.
    let no = server.claim(Claim { user: "dave".into(), find: None, pass: None, ask: None });
    assert_eq!(no.err(), Some(DsError::TooMany));
    let p = c.invite_pass_for_test().await.unwrap().unwrap();
    assert!(server.claim(Claim { user: "dave".into(), find: None, pass: Some(p.clone()), ask: None }).is_ok());
    assert_eq!(server.claim(Claim { user: "dave".into(), find: None, pass: Some(p), ask: None }).err(), Some(DsError::Forbidden));
    // A made-up ask (not signed by dave) is no way in, and says nothing
    // about whether an ID exists.
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let fake = Ask { until: now + 3600, nonce: vec![1; 16], sig: vec![0; 64] };
    for who in ["dave", "nobody_here"] {
        assert_eq!(server.claim(Claim { user: who.into(), find: None, pass: None, ask: Some(fake.clone()) }).err(), Some(DsError::Forbidden));
    }

    // Carol uses up today's invites (one went above).
    for _ in 1..INVITE_PASSES_PER_DAY {
        assert!(c.invite_pass_for_test().await.unwrap().is_some());
    }
    let cg = c.create_chat().await.unwrap();
    let err = c.add(&cg, &["dave"]).await.unwrap_err().to_string();
    assert!(err.contains(INVITES_USED_UP), "{err}");

    // People who ask to come in through her invite link still get in, and
    // her own new phone too: neither uses an invite.
    c.set_join_link(&cg, "carols_club", &JoinLink::default(), None).await.unwrap();
    b.join_address("carols_club", &[]).await.unwrap();
    c.sync().await.unwrap();
    assert!(joined(&b.sync().await.unwrap()));
    assert!(c.members(&cg).unwrap().contains(&"bob/phone".to_string()));
    // With an admin's yes too.
    c.set_join_link(&cg, "j_carol2", &JoinLink { approval: true, ..Default::default() }, None).await.unwrap();
    a.join_address("j_carol2", &[]).await.unwrap();
    c.sync().await.unwrap();
    c.answer_join(&cg, "alice", true).await.unwrap();
    assert!(c.members(&cg).unwrap().contains(&"alice/phone".to_string()));
    let mut laptop = link(&mut c, &ds, "laptop").await;
    laptop.sync().await.unwrap();
    assert!(c.members(&cg).unwrap().contains(&"carol/laptop".to_string()));
}
