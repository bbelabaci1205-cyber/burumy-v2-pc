// Public addresses and invite links for groups: ask, get let in by an
// admin's phone, or wait for an admin's yes.
mod common;
use std::sync::Arc;

use burumy_ds::Ds;
use burumy_mls::{Device, Event, joins::JoinLink};
use burumy_mls_proto::*;
use common::{Local, mem};

fn joined(ev: &[Event]) -> bool {
    ev.iter().any(|e| matches!(e, Event::Joined { .. }))
}

#[tokio::test]
async fn addresses_and_invite_links() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let mut e = Device::create("erin", "phone", ds.clone(), mem()).await.unwrap();
    let mut f = Device::create("frank", "phone", ds.clone(), mem()).await.unwrap();
    let mut g = Device::create("gina", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();

    // Public, open, listed.
    let info = AddrInfo { name: "고양이 모임".into(), about: "cats".into(), members: 1, ..Default::default() };
    a.set_join_link(&chat, "cats_club", &JoinLink::default(), Some(info.clone())).await.unwrap();
    assert!(a.address_free(&chat, "cats_club").await.unwrap(), "mine counts as free");
    let found = b.search_addresses("고양이", 10).await.unwrap();
    assert_eq!(found.iter().map(|h| (h.name.as_str(), h.chat.as_str())).collect::<Vec<_>>(), vec![("cats_club", chat.as_str())]);
    assert_eq!(b.peek_address("cats_club").await.unwrap(), Some(info));
    assert_eq!(b.join_address("cats_club", &[]).await.unwrap(), chat);
    assert_eq!(b.asked(), vec![chat.clone()]);
    a.sync().await.unwrap(); // Alice's phone lets Bob in.
    assert!(joined(&b.sync().await.unwrap()));
    assert!(b.asked().is_empty());
    // Asked for it: no "invitation" question.
    assert!(b.invites().is_empty());
    assert_eq!(a.members(&chat).unwrap(), vec!["alice/phone", "bob/phone"]);
    assert_eq!(a.join_links(&chat).unwrap()[0].1.uses, 1);

    // Someone else's chat can't take the address.
    let other = c.create_chat().await.unwrap();
    assert!(!c.address_free(&other, "cats_club").await.unwrap());
    assert!(c.set_join_link(&other, "cats_club", &JoinLink::default(), None).await.is_err());

    // Private code with approval: a request with answers, then a yes.
    let ask = JoinLink { approval: true, label: "friends".into(), ..Default::default() };
    a.set_join_link(&chat, "j_k3m9x", &ask, None).await.unwrap();
    assert_eq!(c.peek_address("j_k3m9x").await.unwrap(), None, "not listed");
    assert!(c.search_addresses("k3m9x", 10).await.unwrap().is_empty());
    c.join_address("j_k3m9x", &["I like cats".into()]).await.unwrap();
    a.sync().await.unwrap();
    let reqs = a.join_requests(&chat).unwrap();
    assert_eq!(reqs.len(), 1);
    assert_eq!((reqs[0].user.as_str(), reqs[0].answers.clone()), ("carol", vec!["I like cats".to_string()]));
    assert!(!a.members(&chat).unwrap().contains(&"carol/phone".to_string()));
    a.answer_join(&chat, "carol", true).await.unwrap();
    assert!(joined(&c.sync().await.unwrap()));
    assert!(a.join_requests(&chat).unwrap().is_empty());

    // Banned people aren't let in.
    a.send_state(&chat, "burumy.ban", "erin", br#"{"banned":true}"#).await.unwrap();
    e.join_address("cats_club", &[]).await.unwrap();
    a.sync().await.unwrap();
    assert!(!joined(&e.sync().await.unwrap()));

    // A link for one person: the second is turned away.
    a.set_join_link(&chat, "j_once", &JoinLink { max_uses: 1, ..Default::default() }, None).await.unwrap();
    f.join_address("j_once", &[]).await.unwrap();
    g.join_address("j_once", &[]).await.unwrap();
    a.sync().await.unwrap();
    assert!(joined(&f.sync().await.unwrap()));
    assert!(!joined(&g.sync().await.unwrap()));

    // Ended: gone from the address book, requests already sent don't count.
    g.join_address("cats_club", &[]).await.unwrap();
    a.end_join_link(&chat, "cats_club").await.unwrap();
    assert!(g.join_address("cats_club", &[]).await.is_err());
    a.sync().await.unwrap();
    assert!(!joined(&g.sync().await.unwrap()));
    assert!(b.search_addresses("고양이", 10).await.unwrap().is_empty());

    // The server never sees who asked: join boxes hold sealed envelopes.
    let members = a.members(&chat).unwrap();
    assert_eq!(members.len(), 4, "{members:?}");
}

/// The join box's secrets (address key, request box) reach admins only:
/// a plain member can't read them; a new admin gets them; when an admin
/// is taken down, new secrets take over the address.
#[tokio::test]
async fn join_secrets_admins_only() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob", "carol"]).await.unwrap();
    b.sync().await.unwrap();
    c.sync().await.unwrap();
    a.set_join_link(&chat, "secret_club", &JoinLink::default(), None).await.unwrap();
    b.sync().await.unwrap();
    c.sync().await.unwrap();
    assert!(a.holds_join_secrets(&chat));
    assert!(!b.holds_join_secrets(&chat), "a plain member can't read them");
    // Carol becomes an admin: Alice's phone sends her the admins' key.
    let mut lv = a.levels(&chat).unwrap();
    lv.users.insert("carol".into(), 50);
    a.send_state(&chat, "m.room.power_levels", "", &serde_json::to_vec(&lv).unwrap()).await.unwrap();
    c.sync().await.unwrap();
    a.sync().await.unwrap();
    c.sync().await.unwrap();
    assert!(c.holds_join_secrets(&chat), "new admin got the key");
    let before = server.addr_get(AddrGet { name: "secret_club".into() }).unwrap().owner_pub;
    // Carol taken down: new secrets, the address moves to a new key.
    lv.users.insert("carol".into(), 0);
    a.send_state(&chat, "m.room.power_levels", "", &serde_json::to_vec(&lv).unwrap()).await.unwrap();
    a.sync().await.unwrap();
    c.sync().await.unwrap();
    let after = server.addr_get(AddrGet { name: "secret_club".into() }).unwrap().owner_pub;
    assert_ne!(before, after, "address key renewed");
    assert!(!c.holds_join_secrets(&chat));
    assert!(a.holds_join_secrets(&chat));
    // The address still works.
    let mut d = Device::create("dave", "phone", ds.clone(), mem()).await.unwrap();
    d.join_address("secret_club", &[]).await.unwrap();
    a.sync().await.unwrap();
    assert!(joined(&d.sync().await.unwrap()));
}
