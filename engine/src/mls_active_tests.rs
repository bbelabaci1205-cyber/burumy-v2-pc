// The whole engine (not just the transport) on our own server + MLS, with
// the hidden `mls-active` switch: the same calls the app makes.
use std::sync::Arc;

use crate::Engine;
use crate::transport::Transport;

async fn server() -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(burumy_ds::http::serve(l, Arc::new({ let d = burumy_ds::Ds::new(); d.test_world(); d })));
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

/// 기기 목록 "마지막 사용" and 오래 안 쓴 기기 자동 로그아웃 (v2 server rule
/// 10), done by my phones themselves on MLS.
#[tokio::test]
async fn idle_phone_is_logged_out() {
    let base = server().await;
    let a = phone(&base, "idle_ann").await;
    let d = std::env::temp_dir().join(format!("burumy-engine-active-{}-idle-pc", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let pc = Engine::open(&base, &d, "pass").await.unwrap();
    let qr = pc.link_request().await.unwrap();
    a.link_send(&qr, "pc").await.unwrap();
    for _ in 0..5 {
        if pc.link_finish().await.unwrap() {
            break;
        }
    }
    for _ in 0..3 {
        a.sync_once().await.unwrap();
        pc.sync_once().await.unwrap();
    }
    let rows = a.t.devices().await.unwrap();
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(rows.iter().all(|r| r.last_seen_ms > 0), "both phones have a last use: {rows:?}");
    let pc_id = pc.t.device_id().unwrap().as_str().to_string();
    // Setting off: nothing happens, however old.
    let old = crate::format::now_ms() - 9 * 24 * 3600 * 1000;
    a.t.set_my_data(&format!("burumy.seen.{pc_id}"), serde_json::json!(old)).await.unwrap();
    a.sync_once().await.unwrap();
    assert_eq!(a.t.devices().await.unwrap().len(), 2);
    // 7 days: the pc, silent for 9, is taken out; this phone stays.
    a.set_privacy_value("device_idle_days", serde_json::json!(7)).await.unwrap();
    a.sync_once().await.unwrap();
    let left: Vec<String> = a.t.devices().await.unwrap().into_iter().map(|r| r.id).collect();
    assert_eq!(left, vec![a.t.device_id().unwrap().as_str().to_string()]);
}

/// 그룹 안 1:1 막기 (v2 server rule 8) kept by the phones on MLS.
#[tokio::test]
async fn no_member_dm_in_a_group() {
    let base = server().await;
    let a = phone(&base, "owner_nmd").await;
    let b = phone(&base, "bea_nmd").await;
    let c = phone(&base, "cal_nmd").await;
    let (bid, cid) = (b.user_id().unwrap(), c.user_id().unwrap());
    let g = a.create_group("동호회", &[bid.clone(), cid.clone()], false).await.unwrap();
    for e in [&b, &c] {
        e.sync_once().await.unwrap();
        e.join(&g).await.unwrap();
    }
    a.set_room_config(&g, "no_member_dm", "true").await.unwrap();
    for e in [&a, &b, &c] {
        e.sync_once().await.unwrap();
    }
    let e = b.create_dm(&cid).await.unwrap_err().to_string();
    assert!(e.contains("does not allow 1:1"), "{e}");
    // The owner may still write to a member.
    a.create_dm(&bid).await.unwrap();
    b.sync_once().await.unwrap();
    assert_eq!(b.invitations().await.len(), 1);
    // Switched off: members may again.
    a.set_room_config(&g, "no_member_dm", "false").await.unwrap();
    for e in [&a, &b, &c] {
        e.sync_once().await.unwrap();
    }
    b.create_dm(&cid).await.unwrap();
}

/// Unread counts on MLS are counted by the phone (the server never sees
/// messages): new messages count, reading or writing clears them.
#[tokio::test]
async fn unread_counts_on_the_phone() {
    let base = server().await;
    let a = phone(&base, "unr_ann").await;
    let b = phone(&base, "unr_bob").await;
    let room = a.create_dm(&b.user_id().unwrap()).await.unwrap();
    b.sync_once().await.unwrap();
    b.join(&room).await.unwrap();
    a.sync_once().await.unwrap();
    let unread = |e: &Engine| {
        let e = e.clone();
        let room = room.clone();
        async move { e.chat_list().await.unwrap().into_iter().find(|c| c.room_id == room.as_str()).map(|c| c.unread).unwrap_or(99) }
    };
    a.send_text(&room, "one").await.unwrap();
    a.send_text(&room, "two").await.unwrap();
    b.sync_once().await.unwrap();
    assert_eq!(unread(&b).await, 2);
    assert_eq!(b.notifications(10).await.unwrap().len(), 2);
    b.mark_read(&room).await.unwrap();
    assert_eq!(unread(&b).await, 0);
    a.send_text(&room, "three").await.unwrap();
    b.sync_once().await.unwrap();
    assert_eq!(unread(&b).await, 1);
    b.send_text(&room, "my answer").await.unwrap();
    assert_eq!(unread(&b).await, 0);
}

/// Channel web page on MLS (v2: reader account on Matrix): the admin's
/// phone hands the shown posts to our server; off forgets them all.
#[tokio::test]
async fn channel_web_page_on_our_server() {
    use burumy_mls_proto::{AddrWebGet, AddrWebPhoto};
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let ds = Arc::new({ let d = burumy_ds::Ds::new(); d.test_world(); d });
    tokio::spawn(burumy_ds::http::serve(l, ds.clone()));
    let a = phone(&base, "webamy").await;
    let ch = a.create_group("한강 러닝", &[], true).await.unwrap();
    a.set_public_link(&ch, "hangang_run").await.unwrap();
    a.set_web_page(&ch, true).await.unwrap();
    let get = || ds.addr_web_get(AddrWebGet { name: "hangang_run".into() }).unwrap();
    assert!(get().on && get().posts.is_empty());
    let id = a.send_text(&ch, "토요일 7시 출발").await.unwrap();
    let big = image::RgbImage::from_fn(1600, 1200, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x ^ y) % 256) as u8]));
    let mut png = Vec::new();
    big.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    a.web_post(&ch, &id, "토요일 7시 출발", 1_000, Some(("image/png".into(), png))).await.unwrap();
    let g = get();
    assert_eq!(g.posts.len(), 1);
    assert_eq!((g.posts[0].text.as_str(), g.posts[0].has_photo), ("토요일 7시 출발", true));
    let photo = ds.addr_web_photo(AddrWebPhoto { name: "hangang_run".into(), id: g.posts[0].id.clone() }).unwrap().photo;
    assert!(!photo.is_empty() && photo.len() <= burumy_mls_proto::MAX_WEB_PHOTO);
    // One post taken off, then the whole page off.
    a.web_unpost(&ch, &id).await.unwrap();
    assert!(get().on && get().posts.is_empty());
    a.web_post(&ch, &id, "다시", 2_000, None).await.unwrap();
    a.set_web_page(&ch, false).await.unwrap();
    assert!(!get().on && get().posts.is_empty());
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

/// 가입 심사 도우미 on MLS (v2: helper account on Matrix): the questions
/// ride in the link's card, the asker's phone checks quiz answers, and the
/// admin's phone lets in or turns down by the rules, writing the log.
#[tokio::test]
async fn join_helper_on_admin_phone() {
    let base = server().await;
    let a = phone(&base, "gateamy").await;
    let b = phone(&base, "gatebo").await;
    let c = phone(&base, "gatecy").await;
    let d = phone(&base, "gatedan").await;
    let room = a.create_group("러닝 크루", &[], false).await.unwrap();
    a.set_public_link(&room, "run_crew").await.unwrap();
    a.set_link_approval(&room, true).await.unwrap();
    assert!(b.gate_questions("public", "run_crew").await.unwrap().is_none());
    a.set_room_config(&room, "join_questions", r#"["왜 들어오고 싶어요?", {"q":"5km 기록?","choices":["30분 이상","30분 이하"],"right":1}]"#).await.unwrap();
    a.set_room_config(&room, "gate", r#"{"on":true,"words":["광고"]}"#).await.unwrap();
    a.set_gate_helper(&room, true).await.unwrap();
    assert_eq!(a.gate_helper_state(&room).await.unwrap().0, true);

    let qs: serde_json::Value = serde_json::from_str(&b.gate_questions("public", "run_crew").await.unwrap().unwrap()).unwrap();
    assert_eq!(qs.as_array().unwrap().len(), 2);
    assert!(qs[1].get("right").is_none() && qs[1]["check"].is_string());
    assert_eq!(b.gate_check("public", "run_crew", &["좋아서요".into(), "0".into()]).await.unwrap().unwrap(), vec![None, Some(false)]);
    assert_eq!(b.gate_check("public", "run_crew", &["좋아서요".into(), "1".into()]).await.unwrap().unwrap(), vec![None, Some(true)]);

    // Right answers: in without anyone tapping. Wrong quiz / banned word: out.
    b.join_link_with("public", "run_crew", &["같이 뛰고 싶어요".into(), "1".into()]).await.unwrap();
    c.join_link_with("public", "run_crew", &["같이 뛰고 싶어요".into(), "0".into()]).await.unwrap();
    d.join_link_with("public", "run_crew", &["광고 하러 왔어요".into(), "1".into()]).await.unwrap();
    a.sync_once().await.unwrap();
    for e in [&b, &c, &d] {
        e.sync_once().await.unwrap();
    }
    assert_eq!(b.knock_state(&room).await.unwrap(), "in");
    assert_ne!(c.knock_state(&room).await.unwrap(), "in");
    assert_ne!(d.knock_state(&room).await.unwrap(), "in");
    assert!(a.join_requests(&room).await.unwrap().is_empty());
    a.sync_once().await.unwrap();
    let log: serde_json::Value = serde_json::from_str(&a.gate_log(&room).await).unwrap();
    let verdicts: Vec<&str> = log["e"].as_array().unwrap().iter().map(|x| x["v"].as_str().unwrap()).collect();
    assert_eq!(verdicts, vec!["ok", "quiz", "words"], "{log}");
    assert!(log["e"][0]["u"].as_str().unwrap().starts_with("@gatebo:"), "{log}");
}

/// Rules to agree to before the quiz ride in the card too (2026-12-05),
/// and someone turned down 3 times in a day is not heard again (only a
/// changed app sends wrong answers: ours checks them before asking).
#[tokio::test]
async fn join_quiz_terms_and_guess_limit() {
    let base = server().await;
    let a = phone(&base, "quizamy").await;
    let b = phone(&base, "quizbo").await;
    let room = a.create_group("음악 모임", &[], false).await.unwrap();
    a.set_public_link(&room, "beat_club").await.unwrap();
    a.set_link_approval(&room, true).await.unwrap();
    a.set_room_config(&room, "join_questions", r#"[{"q":"BPM?","choices":["빠르기","길이"],"right":0}]"#).await.unwrap();
    a.set_room_config(&room, "gate", r#"{"on":true,"terms":"서로 존중해요.\n광고 금지예요."}"#).await.unwrap();
    // Too long rules: refused.
    assert!(a.set_room_config(&room, "gate", &serde_json::json!({ "on": true, "terms": "가".repeat(1001) }).to_string()).await.is_err());
    let v: serde_json::Value = serde_json::from_str(&b.gate_questions("public", "beat_club").await.unwrap().unwrap()).unwrap();
    assert_eq!(v["terms"], "서로 존중해요.\n광고 금지예요.");
    assert_eq!(v["qs"].as_array().unwrap().len(), 1);
    assert_eq!(b.gate_check("public", "beat_club", &["1".into()]).await.unwrap().unwrap(), vec![Some(false)]);
    assert_eq!(b.gate_check("public", "beat_club", &["0".into()]).await.unwrap().unwrap(), vec![Some(true)]);

    // A changed app guessing: three wrong tries are logged, then nothing.
    for _ in 0..5 {
        b.join_link_with("public", "beat_club", &["1".into()]).await.unwrap();
        a.sync_once().await.unwrap();
    }
    let log: serde_json::Value = serde_json::from_str(&a.gate_log(&room).await).unwrap();
    assert_eq!(log["e"].as_array().unwrap().len(), 3, "{log}");
    // Even the right answer waits for the day to pass.
    b.join_link_with("public", "beat_club", &["0".into()]).await.unwrap();
    a.sync_once().await.unwrap();
    b.sync_once().await.unwrap();
    assert_ne!(b.knock_state(&room).await.unwrap(), "in");
    assert!(a.join_requests(&room).await.unwrap().is_empty());
}

/// "Sent as my channel" (310) on MLS (v2: our server's send_as rule):
/// the channel admin's phone signs with the channel's address key, and a
/// reader who is not in the channel checks it with the address alone.
#[tokio::test]
async fn sent_as_my_channel_proof() {
    let base = server().await;
    let a = phone(&base, "spkamy").await;
    let b = phone(&base, "spkbo").await;
    let ch = a.create_group("아미 소식", &[], true).await.unwrap();
    a.set_public_link(&ch, "amy_news").await.unwrap();
    let g = a.create_group("수다방", &[b.user_id().unwrap()], false).await.unwrap();
    b.sync_once().await.unwrap();
    b.join(&g).await.unwrap();
    a.sync_once().await.unwrap();
    a.set_send_as(&g, &serde_json::json!({ "room": ch.as_str(), "addr": "amy_news" }).to_string()).unwrap();
    a.send_text(&g, "채널 이름으로 인사").await.unwrap();
    b.sync_once().await.unwrap();
    let m = b.messages(&g, 10).await.unwrap().into_iter().find(|m| m.body.as_deref() == Some("채널 이름으로 인사")).unwrap();
    let pa: serde_json::Value = serde_json::from_str(m.post_as.as_deref().unwrap()).unwrap();
    let proof = pa["proof"].to_string();
    let amy = a.user_id().unwrap();
    assert_eq!(b.check_send_as(&ch, "amy_news", &amy, &proof).await.unwrap(), Some(true));
    // Someone else claiming the same proof, another channel, or a
    // made-up signature: no.
    assert_eq!(b.check_send_as(&ch, "amy_news", &b.user_id().unwrap(), &proof).await.unwrap(), Some(false));
    let bad = serde_json::json!({ "until": pa["proof"]["until"], "sig": "AAAA" }).to_string();
    assert_eq!(b.check_send_as(&ch, "amy_news", &amy, &bad).await.unwrap(), Some(false));
    // A non-admin can't make one.
    assert!(b.t.speak_proof(&ch, "amy_news").await.is_err());
}

/// Channels on MLS are feeds (v2 parity #8): followers aren't members (no
/// one sees them), read the whole history, only admins post; edits and
/// deletions reach followers; the name comes as a state post.
#[tokio::test]
async fn channel_is_a_feed() {
    let base = server().await;
    let a = phone(&base, "feedamy").await;
    let b = phone(&base, "feedbo").await;
    let ch = a.create_group("아미 소식", &[], true).await.unwrap();
    assert_eq!(ch.as_str().split(':').next().unwrap().len(), 65, "room id = feed id");
    let first = a.send_text(&ch, "첫 소식").await.unwrap();
    a.send_text(&ch, "둘째 소식").await.unwrap();
    // Follow with the channel's link (address joins: next step).
    let admin_chat = a.t.with(async |d| Ok(d.chat_of_channel(ch.as_str().trim_start_matches('!').split(':').next().unwrap()).unwrap())).await.unwrap();
    let link = a.t.with(async |d| Ok(d.channel_link(&admin_chat)?)).await.unwrap();
    b.t.with(async |d| Ok(d.follow(&link)?)).await.unwrap();
    b.sync_once().await.unwrap();
    let list = b.chat_list().await.unwrap();
    let row = list.iter().find(|c| c.room_id == ch.as_str()).expect("channel in list");
    assert_eq!(row.name, "아미 소식");
    let msgs = b.messages(&ch, 20).await.unwrap();
    let bodies: Vec<_> = msgs.iter().filter_map(|m| m.body.clone()).collect();
    assert!(bodies.contains(&"첫 소식".to_string()) && bodies.contains(&"둘째 소식".to_string()), "{bodies:?}");
    assert!(b.send_text(&ch, "구독자 글").await.is_err(), "followers can't post");
    assert!(b.t.members(&ch, &[crate::transport::Membership::Joined]).await.unwrap().is_empty());
    // The admin deletes a post: gone for the follower too.
    a.delete_message(&ch, &first).await.unwrap();
    b.sync_once().await.unwrap();
    let msgs = b.messages(&ch, 20).await.unwrap();
    assert!(!msgs.iter().any(|m| m.body.as_deref() == Some("첫 소식")), "deleted post gone");
    // Through the channel's public address: following at once, no wait.
    a.set_public_link(&ch, "amy_feed").await.unwrap();
    let c = phone(&base, "feedcy").await;
    let (rid, asked) = c.join_link("public", "amy_feed").await.unwrap();
    assert_eq!((rid.as_str(), asked), (ch.as_str(), false));
    c.sync_once().await.unwrap();
    assert!(c.messages(&ch, 20).await.unwrap().iter().any(|m| m.body.as_deref() == Some("둘째 소식")));
    assert_eq!(c.search_public("아미", false, 10).await.unwrap()[0].room_id, ch.as_str());
    // Reactions: counted on each phone, one per person, mine marked.
    let second = msgs.iter().find(|m| m.body.as_deref() == Some("둘째 소식")).unwrap().event_id.clone();
    b.react(&ch, &second, "👍").await.unwrap();
    c.react(&ch, &second, "👍").await.unwrap();
    c.react(&ch, &second, "🔥").await.unwrap(); // changes Carol's, not adds
    let r = |m: &Vec<crate::Message>| m.iter().find(|m| m.event_id == second).unwrap().reactions.iter().map(|r| (r.key.clone(), r.count, r.mine.is_some())).collect::<Vec<_>>();
    assert_eq!(r(&a.messages(&ch, 20).await.unwrap()), vec![("👍".into(), 1, false), ("🔥".into(), 1, false)]);
    let mine = b.messages(&ch, 20).await.unwrap();
    assert!(r(&mine).contains(&("👍".into(), 1, true)));
    let my_id = mine.iter().find(|m| m.event_id == second).unwrap().reactions.iter().find(|x| x.mine.is_some()).unwrap().mine.clone().unwrap();
    b.delete_message(&ch, &my_id).await.unwrap();
    assert_eq!(r(&a.messages(&ch, 20).await.unwrap()), vec![("🔥".into(), 1, false)]);
    // Approval on: asking waits for an admin; the admin's yes sends the
    // keys to the asker's own inbox (the admins' chat stays admins only).
    a.set_link_approval(&ch, true).await.unwrap();
    let e = phone(&base, "feedeve").await;
    let (rid, asked) = e.join_link_with("public", "amy_feed", &["소식 받고 싶어요".into()]).await.unwrap();
    assert_eq!((rid.as_str(), asked), (ch.as_str(), true));
    assert_eq!(e.knock_state(&ch).await.unwrap(), "waiting");
    a.sync_once().await.unwrap();
    let reqs = a.join_requests(&ch).await.unwrap();
    assert_eq!(reqs.len(), 1, "{reqs:?}");
    a.answer_join_request(&ch, &reqs[0].0, true).await.unwrap();
    e.sync_once().await.unwrap();
    assert_eq!(e.knock_state(&ch).await.unwrap(), "in");
    assert!(e.messages(&ch, 20).await.unwrap().iter().any(|m| m.body.as_deref() == Some("둘째 소식")));
    assert_eq!(a.t.members(&ch, &[crate::transport::Membership::Joined]).await.unwrap().len(), 1, "only the admin in the admins' chat");
    // An invite link for one person: the second asker waits.
    a.set_link_approval(&ch, false).await.unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let link = a.make_invite_link(&ch, "한 명", 0, 1, now).await.unwrap();
    let f = phone(&base, "feedfin").await;
    let g = phone(&base, "feedgus").await;
    f.join_link("private", &link.code).await.unwrap();
    g.join_link("private", &link.code).await.unwrap();
    a.sync_once().await.unwrap();
    f.sync_once().await.unwrap();
    g.sync_once().await.unwrap();
    assert_eq!(f.knock_state(&ch).await.unwrap(), "in");
    assert_eq!(g.knock_state(&ch).await.unwrap(), "waiting");
    // Leaving = unfollowing.
    b.leave(&ch).await.unwrap();
    assert!(!b.chat_list().await.unwrap().iter().any(|c| c.room_id == ch.as_str()));
}

/// A new channel's first followers are asked (an invitation on their
/// phone), never put in the admins' chat; making someone an admin puts
/// them in it, and then they post too.
#[tokio::test]
async fn channel_invites_and_new_admin() {
    let base = server().await;
    let a = phone(&base, "chinvamy").await;
    let b = phone(&base, "chinvbo").await;
    let c = phone(&base, "chinvcy").await;
    let ch = a.create_group("동네 소식", &[b.user_id().unwrap(), c.user_id().unwrap()], true).await.unwrap();
    a.send_text(&ch, "환영해요").await.unwrap();
    b.sync_once().await.unwrap();
    let inv = b.invitations().await;
    assert_eq!(inv.len(), 1, "{inv:?}");
    assert_eq!(inv[0].room_id, ch.as_str());
    b.join(&ch).await.unwrap();
    b.sync_once().await.unwrap();
    assert!(b.messages(&ch, 10).await.unwrap().iter().any(|m| m.body.as_deref() == Some("환영해요")));
    assert_eq!(a.t.members(&ch, &[crate::transport::Membership::Joined]).await.unwrap().len(), 1);
    // Carol says no: nothing left.
    c.sync_once().await.unwrap();
    c.leave(&ch).await.unwrap();
    assert!(c.invitations().await.is_empty());
    // Bob becomes an admin: in the admins' chat, may post.
    a.set_admin(&ch, b.user_id().unwrap().as_str(), true).await.unwrap();
    b.sync_once().await.unwrap();
    b.join(&ch).await.unwrap();
    b.sync_once().await.unwrap();
    b.send_text(&ch, "부관리자 글").await.unwrap();
    a.sync_once().await.unwrap();
    assert!(a.messages(&ch, 10).await.unwrap().iter().any(|m| m.body.as_deref() == Some("부관리자 글")));
}

/// Channel posts: views counted once per person, comments under a post
/// (followers see who wrote, the server doesn't), found by message search.
#[tokio::test]
async fn channel_views_comments_search() {
    let base = server().await;
    let a = phone(&base, "viewamy").await;
    let b = phone(&base, "viewbo").await;
    let ch = a.create_group("아미 소식", &[], true).await.unwrap();
    a.send_text(&ch, "워크숍 장소 안내").await.unwrap();
    a.set_public_link(&ch, "amy_views").await.unwrap();
    b.join_link("public", "amy_views").await.unwrap();
    b.sync_once().await.unwrap();
    let hits = b.search_all("워크숍", "text", 200, 10).await.unwrap();
    assert_eq!(hits.len(), 1, "channel post found by search");
    let hits = b.search(&ch, "워크숍", 200).await.unwrap();
    assert_eq!(hits.len(), 1, "found in the channel");
    // Views: once per person, however often the post is shown.
    let post = hits[0].event_id.clone();
    let views = |m: Vec<crate::Message>| m.iter().find(|m| m.event_id == post).unwrap().views;
    b.messages(&ch, 20).await.unwrap();
    b.messages(&ch, 20).await.unwrap();
    assert_eq!(views(b.messages(&ch, 20).await.unwrap()), Some(1), "bo counted once");
    assert_eq!(views(a.messages(&ch, 20).await.unwrap()), Some(2), "amy too");
    // Comments: anyone following writes; I delete mine, the admin any.
    let n = b.comment_post(&ch, &post, "저도 가요").await.unwrap();
    a.comment_post(&ch, &post, "환영해요").await.unwrap();
    let list = a.post_comments(&ch, &post).await.unwrap();
    assert_eq!(list.iter().map(|c| (c.text.as_str(), c.mine, c.can_delete)).collect::<Vec<_>>(), vec![("저도 가요", false, true), ("환영해요", true, true)]);
    assert!(list[0].sender.starts_with("@viewbo"), "{}", list[0].sender);
    let seen = b.messages(&ch, 20).await.unwrap();
    assert_eq!(seen.iter().find(|m| m.event_id == post).unwrap().comments, Some(2));
    let blist = b.post_comments(&ch, &post).await.unwrap();
    assert!(blist[0].can_delete && !blist[1].can_delete, "a follower deletes only theirs");
    assert!(b.delete_comment(&ch, &post, blist[1].n).await.is_err());
    b.delete_comment(&ch, &post, n).await.unwrap();
    let left = a.post_comments(&ch, &post).await.unwrap();
    assert_eq!(left.len(), 1);
    a.delete_comment(&ch, &post, left[0].n).await.unwrap();
    assert!(b.post_comments(&ch, &post).await.unwrap().is_empty());
    // 공개 글 검색: posts the channel put on its web page.
    a.set_web_page(&ch, true).await.unwrap();
    a.web_post(&ch, &post, "워크숍 장소 안내", 1, None).await.unwrap();
    let c = phone(&base, "viewcy").await;
    let found = c.public_posts("워크숍").await.unwrap().unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].address.as_str(), found[0].name.as_str(), found[0].channel), ("amy_views", "아미 소식", true));
}

/// 차단 on MLS (v2: Matrix ignored users, dropped by the server): my phones
/// hide a blocked person's messages, notices, calls and invitations;
/// unblocking shows what they send next.
#[tokio::test]
async fn blocked_person_is_not_heard() {
    let base = server().await;
    let a = phone(&base, "minji").await;
    let b = phone(&base, "stalk").await;
    let (au, bu) = (a.user_id().unwrap(), b.user_id().unwrap());
    let dm = b.create_dm(&au).await.unwrap();
    a.sync_once().await.unwrap();
    let _ = a.join(&dm).await;
    b.sync_once().await.unwrap();
    b.send_text(&dm, "before").await.unwrap();
    a.sync_once().await.unwrap();

    a.block(&bu, true).await.unwrap();
    b.send_text(&dm, "why no answer").await.unwrap();
    let call = b.start_call(&dm, false).await.unwrap();
    let group = b.create_group("trap", &[au.clone()], false).await.unwrap();
    a.sync_once().await.unwrap();
    a.sync_once().await.unwrap();
    let got = texts(a.timeline(&dm, 50).await.unwrap());
    assert!(!got.iter().any(|t| t == "why no answer") && !got.iter().any(|t| t == "before"), "{got:?}");
    assert!(a.notifications(10).await.unwrap().iter().all(|n| !n.sender.contains("stalk")));
    assert!(a.ringing_calls().await.unwrap().iter().all(|c| c.call_id != call));
    assert!(!a.visible_invites().await.contains(&group));
    let row = a.chat_list().await.unwrap().into_iter().find(|c| c.room_id == dm.as_str());
    assert!(row.is_none_or(|r| r.unread == 0), "unread from a blocked person");

    a.block(&bu, false).await.unwrap();
    b.send_text(&dm, "after unblock").await.unwrap();
    a.sync_once().await.unwrap();
    assert!(texts(a.timeline(&dm, 50).await.unwrap()).iter().any(|t| t == "after unblock"));
}

/// 그룹 안 내 이름 · 이름 색 · 멤버 태그 on MLS (v2: my Matrix member
/// event): my own look state in that chat; others see it, the maker too.
#[tokio::test]
async fn my_look_in_one_group() {
    let base = server().await;
    let a = phone(&base, "owner").await;
    let b = phone(&base, "seojun").await;
    let bu = b.user_id().unwrap();
    let g = a.create_group("team", &[bu.clone()], false).await.unwrap();
    b.sync_once().await.unwrap();
    let _ = b.join(&g).await;
    a.sync_once().await.unwrap();
    b.set_my_room_look(&g, Some("Seojun (design)".into()), Some("blue".into())).await.unwrap();
    b.set_my_room_tag(&g, "designer").await.unwrap();
    a.set_my_room_look(&g, None, Some("green".into())).await.unwrap();
    a.sync_once().await.unwrap();
    b.sync_once().await.unwrap();
    let cols = a.name_colors(&g).await;
    assert!(cols.contains(&(bu.to_string(), "blue".into())), "{cols:?}");
    assert!(b.name_colors(&g).await.iter().any(|(_, c)| c == "green"));
    assert_eq!(a.member_tags(&g).await, vec![(bu.to_string(), "designer".into())]);
    let m = a.members(&g).await.unwrap();
    assert!(m.iter().any(|m| m.user_id == bu.as_str() && m.name == "Seojun (design)"), "{m:?}");
    // Back to normal: the colour goes, the name is my profile name again.
    b.set_my_room_look(&g, Some(String::new()), Some(String::new())).await.unwrap();
    a.sync_once().await.unwrap();
    assert!(!a.name_colors(&g).await.iter().any(|(u, _)| u == bu.as_str()));
}

/// 그룹 차단 목록 on MLS (v2: Matrix banned members): the admins see whom
/// they banned (also someone who had already left) and can lift it.
#[tokio::test]
async fn group_ban_list_and_unban() {
    let base = server().await;
    let a = phone(&base, "admin").await;
    let b = phone(&base, "spamr").await;
    let c = phone(&base, "leftr").await;
    let (bu, cu) = (b.user_id().unwrap(), c.user_id().unwrap());
    let g = a.create_group("club", &[bu.clone(), cu.clone()], false).await.unwrap();
    b.sync_once().await.unwrap();
    c.sync_once().await.unwrap();
    let _ = b.join(&g).await;
    let _ = c.join(&g).await;
    a.sync_once().await.unwrap();
    c.leave(&g).await.unwrap();
    a.sync_once().await.unwrap();
    a.set_banned(&g, bu.as_str(), true).await.unwrap();
    a.set_banned(&g, cu.as_str(), true).await.unwrap();
    let mut list = a.banned(&g).await.unwrap();
    list.sort();
    assert_eq!(list, vec![cu.to_string(), bu.to_string()]);
    assert!(!a.members(&g).await.unwrap().iter().any(|m| m.user_id == bu.as_str()));
    a.set_banned(&g, bu.as_str(), false).await.unwrap();
    assert_eq!(a.banned(&g).await.unwrap(), vec![cu.to_string()]);
}

/// 실시간 위치: the sender's updates move the place on the other phone
/// (was refused as an edit since the photo-edit rules, v2 too); a plain
/// place never moves.
#[tokio::test]
async fn live_location_moves() {
    let base = server().await;
    let a = phone(&base, "jimin").await;
    let b = phone(&base, "mommy").await;
    let dm = a.create_dm(&b.user_id().unwrap()).await.unwrap();
    b.sync_once().await.unwrap();
    let _ = b.join(&dm).await;
    a.sync_once().await.unwrap();
    let until = crate::format::now_ms() + 1_800_000;
    let id = a.send_live_location(&dm, 37.5, 127.0, None, until).await.unwrap();
    a.update_live_location(&dm, &id, 37.55, 127.05, None, until).await.unwrap();
    a.update_live_location(&dm, &id, 37.6, 127.1, None, until).await.unwrap();
    b.sync_once().await.unwrap();
    let t = b.timeline(&dm, 50).await.unwrap();
    let m = t.iter().find(|m| m.event_id == id).expect("live place");
    assert!(m.body.as_deref().is_some_and(|x| x.starts_with("geo:37.6")), "{:?}", m.body);
    assert!(!m.edited, "a moving place is not an edited message");
    assert_eq!(t.iter().filter(|m| m.kind == "location").count(), 1);
}

/// 사진 · 영상 폰에 보관 on MLS (v2: the Matrix media cache): a file opened
/// once is kept (still locked with its own key) and opens again without the
/// server; 저장 공간 rules drop copies; erasing the chat drops its copies.
#[tokio::test]
async fn files_kept_on_the_phone() {
    let base = server().await;
    let a = phone(&base, "sender").await;
    let b = phone(&base, "keeper").await;
    let dm = a.create_dm(&b.user_id().unwrap()).await.unwrap();
    b.sync_once().await.unwrap();
    let _ = b.join(&dm).await;
    a.sync_once().await.unwrap();
    let photo: Vec<u8> = (0..150_000u32).map(|i| (i % 251) as u8).collect();
    let id = a.send_file(&dm, "kid.jpg", "image/jpeg", photo.clone()).await.unwrap();
    b.sync_once().await.unwrap();
    let dir = std::env::temp_dir().join(format!("burumy-engine-active-{}-keeper", std::process::id())).join("media");
    let count = || std::fs::read_dir(&dir).map(|d| d.count()).unwrap_or(0);
    let (_, got, _) = b.download_file_with(&dm, &id, true).await.unwrap();
    assert_eq!(got, photo);
    assert_eq!(count(), 1, "kept once opened");
    // The copy is the server's locked pieces, never the photo itself.
    let copy = std::fs::read(std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path()).unwrap();
    assert!(!copy.windows(64).any(|w| w == &photo[1000..1064]));
    // Opens again from the copy (same bytes).
    assert_eq!(b.download_file_with(&dm, &id, true).await.unwrap().1, photo);
    // 저장 공간: keep files up to 100 KB only → this one goes.
    b.set_media_keep(Some(100_000), None).await.unwrap();
    assert_eq!(count(), 0);
    b.set_media_keep(None, None).await.unwrap();
    b.download_file_with(&dm, &id, true).await.unwrap();
    assert_eq!(count(), 1);
    // Erasing the chat on this phone drops its copies.
    b.t.clear_local_room(&dm).await.unwrap();
    assert_eq!(count(), 0);
}

/// Cards that carry a locked file (a long post, a sticker set, a photo
/// suggestion, an imported chat) work on the new engine too: the file's
/// place is an MLS one, not a Matrix one (gap sweep 2026-12-03).
#[tokio::test]
async fn cards_with_files() {
    let base = server().await;
    let a = phone(&base, "cardsend").await;
    let b = phone(&base, "cardget").await;
    let dm = a.create_dm(&b.user_id().unwrap()).await.unwrap();
    b.sync_once().await.unwrap();
    let _ = b.join(&dm).await;
    a.sync_once().await.unwrap();
    // A photo suggestion: the photo is sent up locked first.
    let pic: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
    let file = a.upload_encrypted(pic.clone()).await.unwrap();
    let data = serde_json::json!({ "file": serde_json::from_str::<serde_json::Value>(&file).unwrap(), "mime": "image/png" });
    a.create_card(&dm, "photo", &data.to_string()).await.unwrap();
    assert_eq!(b.download_encrypted(&file).await.unwrap(), pic);
    // A long post (its words go up as a locked file).
    let long: String = "부루미 긴 글. ".repeat(4000);
    let doc = serde_json::json!({ "title": "긴 글", "blocks": [{ "t": "p", "text": long }] });
    let id = a.send_article(&dm, &doc.to_string()).await.unwrap();
    b.sync_once().await.unwrap();
    let got = b.open_article(&dm, &id).await.unwrap();
    assert!(got.contains("부루미 긴 글"));
}

/// 아이디로 못 찾게 (Eric 2026-12-03): a stranger with only my ID finds
/// nothing and can't start a chat; my QR / 대화 링크 code can.
#[tokio::test]
async fn hidden_id_only_qr_or_link() {
    let base = server().await;
    let me = phone(&base, "hideid").await;
    let stranger = phone(&base, "nosy").await;
    let qr = phone(&base, "scanner").await;
    let my = me.user_id().unwrap();
    assert_eq!(stranger.search_people("hideid").await.unwrap().len(), 1);
    me.set_id_search_hidden(true).await.unwrap();
    assert_eq!(me.privacy().await["no_id_search"], true);
    assert!(stranger.search_people("hideid").await.unwrap().is_empty());
    assert!(stranger.create_dm(&my).await.is_err());
    let code = me.my_find_code().await;
    assert_eq!(code.len(), 32);
    qr.remember_find_code(my.as_str(), &code).await.unwrap();
    assert_eq!(qr.search_people("hideid").await.unwrap().len(), 1);
    qr.create_dm(&my).await.unwrap();
    me.set_id_search_hidden(false).await.unwrap();
    stranger.create_dm(&my).await.unwrap();
}

/// 반응 알림 (v1): a reaction on my message is news for me; mine and ones
/// on others' messages are not.
#[tokio::test]
async fn reaction_on_my_message_is_news() {
    let base = server().await;
    let a = phone(&base, "reactme").await;
    let b = phone(&base, "reacter").await;
    let dm = a.create_dm(&b.user_id().unwrap()).await.unwrap();
    b.sync_once().await.unwrap();
    let _ = b.join(&dm).await;
    a.sync_once().await.unwrap();
    let mine = a.send_text(&dm, "사진 봤어?").await.unwrap();
    let theirs = b.send_text(&dm, "응!").await.unwrap();
    a.sync_once().await.unwrap();
    b.sync_once().await.unwrap();
    a.take_reaction_news();
    b.react(&dm, &mine, "❤️").await.unwrap();
    a.react(&dm, &theirs, "👍").await.unwrap();
    a.sync_once().await.unwrap();
    let news = a.take_reaction_news();
    assert_eq!(news.len(), 1, "{news:?}");
    assert_eq!((news[0].key.as_str(), news[0].event_id.as_str(), news[0].user_id.as_str()), ("❤️", mine.as_str(), b.user_id().unwrap().as_str()));
    assert!(a.take_reaction_news().is_empty(), "taken once");
}

/// 방마다 다른 프로필 사진 (v1): my photo in one group only; others see it
/// there, and it goes back to my usual photo when taken off.
#[tokio::test]
async fn my_photo_in_one_group() {
    let base = server().await;
    let a = phone(&base, "roomphoto").await;
    let b = phone(&base, "roomviewer").await;
    let g = a.create_group("사진 모임", &[b.user_id().unwrap()], false).await.unwrap();
    b.sync_once().await.unwrap();
    let _ = b.join(&g).await;
    a.sync_once().await.unwrap();
    let pic: Vec<u8> = (0..3000u32).map(|i| (i % 199) as u8).collect();
    a.set_my_room_photo(&g, Some(pic.clone())).await.unwrap();
    b.sync_once().await.unwrap();
    let me = a.user_id().unwrap().to_string();
    assert_eq!(b.room_member_photo(&g, &me).await.unwrap(), Some(pic));
    a.set_my_room_photo(&g, None).await.unwrap();
    b.sync_once().await.unwrap();
    assert_eq!(b.room_member_photo(&g, &me).await.unwrap(), None);
}

/// 반응 끄기 (room config "reactions":"none") holds on MLS phones too: a
/// reaction from before stays, a new one is refused.
#[tokio::test]
async fn reactions_off_room() {
    let base = server().await;
    let a = phone(&base, "reactoff").await;
    let b = phone(&base, "reactguest").await;
    let g = a.create_group("반응 없는 방", &[b.user_id().unwrap()], false).await.unwrap();
    b.sync_once().await.unwrap();
    let _ = b.join(&g).await;
    a.sync_once().await.unwrap();
    let msg = a.send_text(&g, "공지예요").await.unwrap();
    b.sync_once().await.unwrap();
    b.react(&g, &msg, "👍").await.unwrap();
    a.sync_once().await.unwrap();
    a.set_room_config(&g, "reactions", "\"none\"").await.unwrap();
    b.sync_once().await.unwrap();
    assert!(b.react(&g, &msg, "🔥").await.is_err());
    a.sync_once().await.unwrap();
    let keys: Vec<String> = a.timeline(&g, 50).await.unwrap().into_iter().find(|m| m.event_id == msg).unwrap().reactions.into_iter().map(|r| r.key).collect();
    assert_eq!(keys, vec!["👍".to_string()]);
}
