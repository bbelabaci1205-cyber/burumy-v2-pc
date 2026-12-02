// The whole engine (not just the transport) on our own server + MLS, with
// the hidden `mls-active` switch: the same calls the app makes.
use std::sync::Arc;

use crate::Engine;
use crate::transport::Transport;

async fn server() -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(burumy_ds::http::serve(l, Arc::new(burumy_ds::Ds::new())));
    base
}

async fn phone(base: &str, name: &str) -> Engine {
    let d = std::env::temp_dir().join(format!("burumy-engine-active-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let e = Engine::open(base, &d, "pass").await.unwrap();
    e.register(name, "unused-pass-1", None).await.unwrap();
    e
}

#[tokio::test]
async fn chat_then_delete_for_both() {
    let base = server().await;
    let a = phone(&base, "alice").await;
    let b = phone(&base, "bob").await;
    let room = a.create_dm(&b.user_id().unwrap()).await.unwrap();
    b.sync_once().await.unwrap();

    a.send_text(&room, "hello from the engine").await.unwrap();
    b.sync_once().await.unwrap();
    let got: Vec<Option<String>> = b.timeline(&room, 50).await.unwrap().into_iter().filter(|m| m.kind == "text").map(|m| m.body).collect();
    assert_eq!(got, vec![Some("hello from the engine".to_string())]);

    // 둘 다 삭제: Alice's phone forgets the chat, Bob's phone erases its copy.
    a.delete_for_both(&room).await.unwrap();
    assert!(a.t.room_info(&room).is_none());
    b.sync_once().await.unwrap();
    let left: Vec<_> = b.timeline(&room, 50).await.unwrap_or_default().into_iter().filter(|m| m.kind == "text").collect();
    assert!(left.is_empty(), "bob still has {left:?}");
}

fn texts(v: Vec<crate::Message>) -> Vec<String> {
    v.into_iter().filter(|m| m.kind == "text").filter_map(|m| m.body).collect()
}

/// Hide password and delete password on MLS: the hidden 1:1 vanishes in a
/// normal session and shows in the hide session; the group on the delete
/// list is erased here and left quietly later, and the others see it.
#[tokio::test]
async fn hide_and_delete_passwords() {
    use crate::lock::Role;
    let base = server().await;
    let a = phone(&base, "amy").await;
    let b = phone(&base, "ben").await;
    let c = phone(&base, "cat").await;
    let ben = b.user_id().unwrap();
    let dm = a.create_dm(&ben).await.unwrap();
    let group = a.t.create_room(crate::transport::NewRoom { name: Some("trio".into()), invite: vec![ben.clone(), c.user_id().unwrap()], ..Default::default() }).await.unwrap();
    b.sync_once().await.unwrap();
    c.sync_once().await.unwrap();
    b.send_text(&dm, "secret hi").await.unwrap();
    b.send_text(&group, "group hi").await.unwrap();
    a.sync_once().await.unwrap();
    assert_eq!(texts(a.timeline(&dm, 50).await.unwrap()), vec!["secret hi"]);

    a.set_quiet_lists(vec![ben.to_string()], vec![group.to_string()]).await.unwrap();
    // Hide password once: hiding turns on.
    a.start_session(Role::Hide).await.unwrap();
    assert_eq!(texts(a.timeline(&dm, 50).await.unwrap()), vec!["secret hi"]);
    // Normal password: the hidden chat shows nothing.
    a.start_session(Role::Normal).await.unwrap();
    assert!(a.timeline(&dm, 50).await.unwrap().is_empty());

    // Delete password: the group is gone from this phone at once.
    a.start_session(Role::Delete).await.unwrap();
    assert!(a.timeline(&group, 50).await.unwrap_or_default().is_empty());
    // ~14 days later the phone quietly leaves; here: now.
    a.leave_now_for_test().await.unwrap();
    assert_eq!(a.run_due_leaves().await.unwrap(), Some(group.to_string()));
    b.sync_once().await.unwrap();
    c.sync_once().await.unwrap();
    b.sync_once().await.unwrap();
    let who: Vec<String> = b.t.members(&group, &[crate::transport::Membership::Joined]).await.unwrap().iter().map(|m| m.user.to_string()).collect();
    assert!(!who.contains(&a.user_id().unwrap().to_string()), "{who:?}");
}

/// Public address, search, asking to join and an admin's yes, on MLS:
/// the same engine calls as on Matrix.
#[tokio::test]
async fn public_address_and_join_requests() {
    let base = server().await;
    let a = phone(&base, "pubamy").await;
    let b = phone(&base, "pubbo").await;
    let c = phone(&base, "pubcy").await;
    let room = a.t.create_room(crate::transport::NewRoom { name: Some("고양이 모임".into()), ..Default::default() }).await.unwrap();
    a.set_public_link(&room, "cats_club").await.unwrap();

    let found = b.search_public("고양이", false, 10).await.unwrap();
    assert_eq!(found.iter().map(|p| (p.address.as_str(), p.room_id.as_str())).collect::<Vec<_>>(), vec![("cats_club", room.as_str())]);
    let peek = b.peek_address("cats_club").await.unwrap();
    assert_eq!((peek.name.as_str(), peek.members, peek.approval), ("고양이 모임", 1, false));
    assert!(peek.photo.is_empty());

    // A room photo: strangers see a small copy (search answer carries it).
    let big = image::RgbImage::from_fn(1024, 768, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x ^ y) % 256) as u8]));
    let mut png = Vec::new();
    big.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    assert!(png.len() > burumy_mls::joins::MAX_ADDR_PHOTO);
    a.set_room_photo(&room, "image/png", png).await.unwrap();
    let peek = b.peek_address("cats_club").await.unwrap();
    assert!(!peek.photo.is_empty() && peek.photo.len() <= burumy_mls::joins::MAX_ADDR_PHOTO);
    let small = image::load_from_memory(&peek.photo).unwrap();
    assert!(small.width() <= 320 && small.height() <= 320);

    // Open link: asking, then Alice's phone lets Bob in on its sync.
    let (rid, asked) = b.join_link("public", "cats_club").await.unwrap();
    assert_eq!((rid.as_str(), asked), (room.as_str(), true));
    assert_eq!(b.knock_state(&room).await.unwrap(), "waiting");
    a.sync_once().await.unwrap();
    b.sync_once().await.unwrap();
    assert_eq!(b.knock_state(&room).await.unwrap(), "in");

    // Approval on: Carol's answers wait for an admin's yes.
    a.set_link_approval(&room, true).await.unwrap();
    c.join_link_with("public", "cats_club", &["고양이 좋아해요".into()]).await.unwrap();
    a.sync_once().await.unwrap();
    let reqs = a.join_requests(&room).await.unwrap();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].2, vec!["고양이 좋아해요".to_string()]);
    assert_eq!(c.knock_state(&room).await.unwrap(), "waiting");
    a.answer_join_request(&room, &reqs[0].0, true).await.unwrap();
    assert!(a.join_requests(&room).await.unwrap().is_empty());
    c.sync_once().await.unwrap();
    assert_eq!(c.knock_state(&room).await.unwrap(), "in");

    // An extra invite link for one person: the second asker stays out,
    // and the link shows 1 use.
    let d = phone(&base, "pubdee").await;
    let e = phone(&base, "pubeve").await;
    a.set_link_approval(&room, false).await.unwrap();
    let link = a.make_invite_link(&room, "for dee", 0, 1, std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()).await.unwrap();
    d.join_link("private", &link.code).await.unwrap();
    e.join_link("private", &link.code).await.unwrap();
    a.sync_once().await.unwrap();
    d.sync_once().await.unwrap();
    e.sync_once().await.unwrap();
    assert_eq!(d.knock_state(&room).await.unwrap(), "in");
    assert_eq!(e.knock_state(&room).await.unwrap(), "waiting");
    assert_eq!(a.invite_links(&room).await[0].uses, 1);
    // Cancelled: it stops opening.
    a.revoke_invite_link(&room, &link.code).await.unwrap();
    assert!(e.join_link("private", &link.code).await.is_err());

    // No link any more: gone from search, the address stops working.
    a.remove_link(&room).await.unwrap();
    assert!(b.search_public("고양이", false, 10).await.unwrap().is_empty());
    assert!(c.peek_address("cats_club").await.is_err());
}

/// Being put in a group by someone is an invitation (like on Matrix): it
/// shows with who sent it, and a tap joins.
#[tokio::test]
async fn group_invitation_then_yes() {
    let base = server().await;
    let a = phone(&base, "invamy").await;
    let b = phone(&base, "invbo").await;
    let ben = b.user_id().unwrap();
    let room = a.t.create_room(crate::transport::NewRoom { name: Some("book club".into()), invite: vec![ben], ..Default::default() }).await.unwrap();
    b.sync_once().await.unwrap();
    assert_eq!(b.invited_rooms(), vec![room.clone()]);
    assert!(!b.joined_room_ids().contains(&room));
    let inv = b.invitations().await;
    assert_eq!(inv.len(), 1);
    assert_eq!(inv[0].inviter, a.user_id().unwrap().to_string());
    b.join(&room).await.unwrap();
    assert!(b.joined_room_ids().contains(&room));
    assert!(b.invited_rooms().is_empty());

    // "Only my contacts may add me": Bob turns down Cy's group with the
    // fixed mark, and Cy's phone sees why (it can send the link instead).
    let c = phone(&base, "invcy").await;
    let other = c.t.create_room(crate::transport::NewRoom { name: Some("ads".into()), invite: vec![b.user_id().unwrap()], ..Default::default() }).await.unwrap();
    b.sync_once().await.unwrap();
    assert_eq!(b.invited_rooms(), vec![other.clone()]);
    b.decline_blocked(&other).await.unwrap();
    assert!(b.invited_rooms().is_empty() && !b.joined_room_ids().contains(&other));
    c.sync_once().await.unwrap();
    c.sync_once().await.unwrap();
    assert_eq!(c.invites_blocked(&other).await, vec![b.user_id().unwrap().to_string()]);

    // A 1:1 chat: an invitation too (the app opens it on its own); no =
    // gone from my list.
    let dm = c.create_dm(&b.user_id().unwrap()).await.unwrap();
    b.sync_once().await.unwrap();
    assert_eq!(b.invited_rooms(), vec![dm.clone()]);
    assert!(b.invitations().await.iter().any(|i| i.direct && i.room_id == dm.as_str()));
    b.decline(&dm).await.unwrap();
    assert!(b.invited_rooms().is_empty() && !b.joined_room_ids().contains(&dm));
}

/// QR로 PC 연결 on MLS: the PC shows a link request, my phone answers it
/// sealed to the PC; the PC is me, gets my chats and their history.
#[tokio::test]
async fn pc_signs_in_with_my_phones_qr() {
    let base = server().await;
    let a = phone(&base, "ann").await;
    let b = phone(&base, "bo").await;
    let room = a.create_dm(&b.user_id().unwrap()).await.unwrap();
    b.sync_once().await.unwrap();
    b.join(&room).await.unwrap();
    a.send_text(&room, "before the pc").await.unwrap();
    b.sync_once().await.unwrap();

    let d = std::env::temp_dir().join(format!("burumy-engine-active-{}-ann-pc", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let pc = Engine::open(&base, &d, "pass").await.unwrap();
    let qr = pc.link_request().await.unwrap();
    assert!(!pc.link_finish().await.unwrap(), "nothing sent yet");
    a.link_send(&qr, "pc").await.unwrap();
    let mut done = false;
    for _ in 0..5 {
        if pc.link_finish().await.unwrap() {
            done = true;
            break;
        }
    }
    assert!(done);
    assert_eq!(pc.user_id(), a.user_id());
    // My phone hears "done" and adds the PC to my chats with their history.
    for _ in 0..3 {
        a.sync_once().await.unwrap();
        pc.sync_once().await.unwrap();
        b.sync_once().await.unwrap();
    }
    assert_eq!(texts(pc.timeline(&room, 50).await.unwrap()), vec!["before the pc"]);
    b.send_text(&room, "hi both").await.unwrap();
    pc.sync_once().await.unwrap();
    assert_eq!(texts(pc.timeline(&room, 50).await.unwrap()), vec!["before the pc", "hi both"]);
    pc.send_text(&room, "from the pc").await.unwrap();
    b.sync_once().await.unwrap();
    assert_eq!(texts(b.timeline(&room, 50).await.unwrap()), vec!["before the pc", "hi both", "from the pc"]);
}

/// A level change made by reading the levels and writing them back (as
/// 커뮤니티 "everyone may add" does) keeps the owner the owner.
#[tokio::test]
async fn levels_read_and_written_back_keep_the_owner() {
    let base = server().await;
    let a = phone(&base, "lvamy").await;
    let b = phone(&base, "lvbo").await;
    let id = a.create_community("design crew", "").await.unwrap();
    a.set_community_add_all(&id, true).await.unwrap();
    let lv = a.t.levels(&id).await.unwrap();
    assert_eq!(lv.for_user(a.user_id().unwrap().as_str()), 100);
    a.invite_users(&id, &[b.user_id().unwrap().to_string()]).await.unwrap();
}
