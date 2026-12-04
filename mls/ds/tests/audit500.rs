// 500명 실전 검수 · 보안검수 (Eric 2026-12-04): attacks the 300/500-person
// rehearsal (realworld.rs) does not cover. Each test is one attack, written
// so it FAILS while the hole is open.
//   CW*  silent ping (Careless Whisper): can a stranger or contact learn that
//        my phone is on, without me seeing anything?
//   CH*  channel abuse: views / reactions / comments by people who
//        should not be able to change the numbers.
//   RL*  the Oblivious HTTP relay path (A-1).
// Run: cargo test --release -p burumy_ds --test audit500
mod common;
use std::sync::Arc;

use burumy_ds::Ds;
use burumy_mls::{Device, Event};
use burumy_mls_proto::*;
use common::{Local, mem};

fn from_user(ev: &[Event], user: &str) -> Vec<String> {
    let pre = format!("{user}/");
    ev.iter()
        .filter_map(|e| match e {
            Event::Message { from, kind, .. } if from.starts_with(&pre) => Some(kind.clone()),
            Event::Typing { from, .. } if from.starts_with(&pre) => Some("typing".into()),
            Event::ReadMark { user: u, .. } if u == user => Some("read".into()),
            Event::ToDevice { from, kind, .. } if from.starts_with(&pre) => Some(kind.clone()),
            _ => None,
        })
        .collect()
}

fn reaction_to(target: &str) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({ "m.relates_to": { "rel_type": "m.annotation", "event_id": target, "key": "👍" } })).unwrap()
}
fn edit_of(target: &str) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({ "msgtype": "m.text", "body": "* x", "m.new_content": { "msgtype": "m.text", "body": "x" }, "m.relates_to": { "rel_type": "m.replace", "event_id": target } })).unwrap()
}

/// CW1: a stranger puts me in a chat (message request). I don't answer.
/// My phone syncs many times. The stranger must get NOTHING from my phone
/// (no profile key, no commit, no read mark): otherwise every sync of mine
/// is a "she's online now" ping, and my name/photo leak before I said yes.
#[tokio::test]
async fn cw1_stranger_request_gets_nothing_back() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut v = Device::create("victim", "phone", ds.clone(), mem()).await.unwrap();
    v.set_profile(br#"{"name":"Victim Secret Name"}"#).await.unwrap();
    let mut m = Device::create("mallory", "phone", ds.clone(), mem()).await.unwrap();
    let chat = m.create_chat().await.unwrap();
    m.add(&chat, &["victim"]).await.unwrap();
    m.send(&chat, "m.room.message", br#"{"msgtype":"m.text","body":"hi"}"#).await.unwrap();
    for _ in 0..3 {
        v.sync().await.unwrap();
    }
    assert_eq!(v.invites().len(), 1, "shown as a request");
    let got = m.sync().await.unwrap();
    let back = from_user(&got, "victim");
    let profile = m.profile("victim").await.unwrap();
    eprintln!("CW1 stranger got from victim: {back:?}; profile readable: {}", profile.is_some());
    assert!(back.is_empty(), "stranger got {back:?} from my phone before I said yes");
    assert!(profile.is_none(), "stranger can read my name/photo before I said yes");
    // After my yes, they may see my name.
    let c = v.invites()[0].0.clone();
    v.accept_invite(&c).await.unwrap();
    m.sync().await.unwrap();
    let p = m.profile("victim").await.unwrap().map(|b| String::from_utf8_lossy(&b).into_owned());
    assert!(p.is_some_and(|p| p.contains("Victim Secret Name")), "name shows after yes");
}

/// CW2: the stranger keeps poking the request chat with things that show
/// nothing on screen (reactions / edits / deletes of messages that don't
/// exist, typing, read marks). My phone must answer none of them.
#[tokio::test]
async fn cw2_stranger_invisible_pokes_get_no_answer() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut v = Device::create("victim", "phone", ds.clone(), mem()).await.unwrap();
    let mut m = Device::create("mallory", "phone", ds.clone(), mem()).await.unwrap();
    let chat = m.create_chat().await.unwrap();
    m.add(&chat, &["victim"]).await.unwrap();
    v.sync().await.unwrap();
    m.sync().await.unwrap();
    let mut answers = vec![];
    for k in 0..10 {
        let fake = format!("$nope{k}");
        m.send(&chat, "m.reaction", &reaction_to(&fake)).await.unwrap();
        m.send(&chat, "m.room.message", &edit_of(&fake)).await.unwrap();
        let _ = m.redact(&chat, &fake[1..]).await;
        let _ = m.typing(&chat, true).await;
        let _ = m.mark_read(&chat, &fake[1..]).await;
        v.sync().await.unwrap();
        answers.extend(from_user(&m.sync().await.unwrap(), "victim"));
    }
    eprintln!("CW2 answers to 50 invisible pokes: {}", answers.len());
    assert!(answers.is_empty(), "my phone answered invisible pokes: {answers:?}");
}

/// CW3: a contact (chat accepted) sends 30 reactions to messages that don't
/// exist while I'm not looking at the chat. No automatic answer (we have no
/// delivery receipts; read marks only when I open the chat).
#[tokio::test]
async fn cw3_contact_invisible_pokes_get_no_answer() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut v = Device::create("victim", "phone", ds.clone(), mem()).await.unwrap();
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["victim"]).await.unwrap();
    v.sync().await.unwrap();
    let c = v.invites()[0].0.clone();
    v.accept_invite(&c).await.unwrap();
    v.send(&c, "m.room.message", br#"{"msgtype":"m.text","body":"hello"}"#).await.unwrap();
    a.sync().await.unwrap();
    v.sync().await.unwrap();
    a.sync().await.unwrap();
    let mut answers = vec![];
    for k in 0..30 {
        a.send(&chat, "m.reaction", &reaction_to(&format!("$ghost{k}"))).await.unwrap();
        v.sync().await.unwrap();
        answers.extend(from_user(&a.sync().await.unwrap(), "victim"));
    }
    eprintln!("CW3 answers to 30 ghost reactions: {answers:?}");
    assert!(answers.is_empty(), "contact learns when my phone is on: {answers:?}");
}

/// CW4: the server's answer to a sender is the same whether my phone is on
/// (fetching every second) or off for days, so a sender can't time it.
#[tokio::test]
async fn cw4_server_answer_same_online_or_offline() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut on = Device::create("online", "phone", ds.clone(), mem()).await.unwrap();
    let _off = Device::create("offline", "phone", ds.clone(), mem()).await.unwrap();
    on.sync().await.unwrap();
    let q_on = server.claim(Claim { user: "online".into(), find: None, pass: None, ask: None }).unwrap().devices[0].intro.clone();
    let q_off = server.claim(Claim { user: "offline".into(), find: None, pass: None, ask: None }).unwrap().devices[0].intro.clone();
    let r_on = server.send(Send { qid: q_on.qid, token: q_on.token, blob: vec![7; 512] });
    let r_off = server.send(Send { qid: q_off.qid, token: q_off.token, blob: vec![7; 512] });
    assert_eq!(format!("{r_on:?}"), format!("{r_off:?}"));
}

// ---------------- channels ----------------

async fn channel_with_post(server: &Arc<Ds>) -> (Device<Local>, String, String, Vec<u8>, u64) {
    let ds = Local(server.clone());
    let mut a = Device::create("chanowner", "phone", ds.clone(), mem()).await.unwrap();
    let admins = a.create_channel().await.unwrap();
    let link = a.channel_link(&admins).unwrap();
    a.channel_post(&admins, "m.room.message", b"post").await.unwrap();
    let feed = hex::decode(&a.channel_of_chat(&admins).unwrap()).unwrap();
    let seq = server.feed_read(FeedRead { id: feed.clone(), after: 0 }).unwrap().items[0].seq;
    (a, admins, link, feed, seq)
}

fn views(server: &Ds, feed: &[u8], seq: u64) -> (u64, u64, u64) {
    let p = &server.feed_stats(FeedStats { id: feed.to_vec(), seqs: vec![seq] }).unwrap().posts[0];
    (p.views, p.reactions, p.comments)
}

async fn follower(server: &Arc<Ds>, link: &str, name: &str) -> (Device<Local>, String) {
    let mut f = Device::create(name, "phone", Local(server.clone()), mem()).await.unwrap();
    let ch = f.follow(link).unwrap();
    f.sync().await.unwrap(); // gets today's pass
    (f, ch)
}

/// CH1: one person shows the same post 1000 times: through the relay with
/// no pass (the server sees no address), and with their real day pass.
/// Fixed 12-03 with anonymous day passes (Eric: 익명 표).
#[tokio::test]
async fn ch1_one_person_cant_pump_views() {
    let server = Arc::new(Ds::new());
    let (_a, _ad, link, feed, seq) = channel_with_post(&server).await;
    let (f, _) = follower(&server, &link, "follower").await;
    let pass = f.channel_pass();
    assert!(pass.is_some(), "sync gave a pass");
    for _ in 0..1000 {
        let _ = server.feed_view_from(FeedView { id: feed.clone(), seq, pass: None }, None);
        let _ = server.feed_view_from(FeedView { id: feed.clone(), seq, pass: pass.clone() }, None);
    }
    let (v, _, _) = views(&server, &feed, seq);
    eprintln!("CH1 views after 2x1000 shows by one person via relay: {v}");
    assert_eq!(v, 1);
    // A made-up pass is refused.
    let mut fake = pass.clone().unwrap();
    fake.ticket[0] ^= 1;
    assert!(server.feed_view_from(FeedView { id: feed.clone(), seq, pass: Some(fake) }, None).is_err());
}

/// CH1b: without the relay, behind our own proxy, no pass: per-address limit holds.
#[tokio::test]
async fn ch1b_per_address_limit_direct() {
    let server = Arc::new(Ds::new());
    let (_a, _ad, _l, feed, seq) = channel_with_post(&server).await;
    for _ in 0..1000 {
        let _ = server.feed_view_from(FeedView { id: feed.clone(), seq, pass: None }, Some("203.0.113.9"));
    }
    let (v, _, _) = views(&server, &feed, seq);
    eprintln!("CH1b views from one address x1000: {v}");
    assert!(v < 10);
}

/// CH1c: one account can't get more than PASSES_PER_DAY passes a day.
#[tokio::test]
async fn ch1c_passes_per_day_limited() {
    let server = Arc::new(Ds::new());
    let (_a, _ad, link, _feed, _seq) = channel_with_post(&server).await;
    let (mut f, _) = follower(&server, &link, "follower").await;
    let mut got = 1;
    for _ in 0..20 {
        // Forget today's pass and ask again.
        f.forget_passes_for_test();
        if f.refill_pass_if_needed().await.is_ok() {
            got += 1;
        }
    }
    eprintln!("CH1c passes one account got in a day: {got}");
    assert_eq!(got, PASSES_PER_DAY as usize);
}

/// CH2: one person adds 1000 reactions with made-up handles.
#[tokio::test]
async fn ch2_one_person_cant_pump_reactions() {
    let server = Arc::new(Ds::new());
    let (_a, _ad, link, feed, seq) = channel_with_post(&server).await;
    let (f, ch) = follower(&server, &link, "follower").await;
    let pass = f.channel_pass();
    for k in 0u32..1000 {
        let mut h = [0u8; 32];
        h[..4].copy_from_slice(&k.to_be_bytes());
        let _ = server.feed_react(FeedReact { id: feed.clone(), seq, handle: h.to_vec(), blob: vec![1; REACT_BLOB], pass: if k % 2 == 0 { pass.clone() } else { None } });
    }
    let (_, r, _) = views(&server, &feed, seq);
    eprintln!("CH2 reaction count after 1000 fake handles: {r}");
    assert_eq!(r, 1);
    // A real follower: react, change, take back, put back: all fine.
    let (g, gch) = follower(&server, &link, "follower2").await;
    g.channel_react(&gch, seq, Some("👍")).await.unwrap();
    g.channel_react(&gch, seq, Some("❤️")).await.unwrap();
    g.channel_react(&gch, seq, None).await.unwrap();
    g.channel_react(&gch, seq, Some("🔥")).await.unwrap();
    let _ = ch;
    assert_eq!(views(&server, &feed, seq).1, 2);
}

/// CH3: one person posts 1000 junk comments: real comments must still be
/// readable and junk is capped per pass.
#[tokio::test]
async fn ch3_comment_flood() {
    let server = Arc::new(Ds::new());
    let (_a, _ad, link, feed, seq) = channel_with_post(&server).await;
    let (m, _) = follower(&server, &link, "mallory").await;
    let pass = m.channel_pass();
    let mut stored = 0;
    for k in 0u32..1000 {
        let mut h = [9u8; 32];
        h[..4].copy_from_slice(&k.to_be_bytes());
        if server.feed_comment(FeedComment { id: feed.clone(), seq, handle: h.to_vec(), blob: vec![3; 200], pass: pass.clone() }).is_ok() {
            stored += 1;
        }
    }
    let nopass = server.feed_comment(FeedComment { id: feed.clone(), seq, handle: vec![1; 32], blob: vec![3; 200], pass: None }).is_ok();
    let (f, ch) = follower(&server, &link, "follower").await;
    f.channel_comment(&ch, seq, "진짜 댓글").await.unwrap();
    let seen = f.channel_comments(&ch, seq, 0).await.unwrap();
    let real = seen.iter().any(|c| c.text == "진짜 댓글");
    eprintln!("CH3 junk stored {stored}/1000 (no-pass accepted {nopass}); real comment readable: {real}");
    assert!(real, "a real comment is buried under junk");
    assert_eq!(stored, PASS_COMMENTS_PER_DAY as usize);
    assert!(!nopass);
}

/// CH4: someone who only knows a PRIVATE channel's feed number (not the
/// link with its key) learns nothing: posts are sealed.
#[tokio::test]
async fn ch4_private_channel_posts_sealed() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("chanowner", "phone", ds.clone(), mem()).await.unwrap();
    let admins = a.create_private_channel().await.unwrap();
    a.channel_post(&admins, "m.room.message", "비밀 공지 SECRET".as_bytes()).await.unwrap();
    let feed = hex::decode(&a.channel_of_chat(&admins).unwrap()).unwrap();
    let items = server.feed_read(FeedRead { id: feed, after: 0 }).unwrap().items;
    assert!(items.iter().all(|i| !String::from_utf8_lossy(&i.blob).contains("SECRET")));
}

mod hex {
    pub fn decode(s: &str) -> Option<Vec<u8>> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
    }
}

/// CW5: the stranger puts me in a request chat, then leaves it at once
/// ("remove me" proposal). If my phone carries out the leave, that commit
/// is a ping too; the stranger can repeat it with a new chat each time.
#[tokio::test]
async fn cw5_stranger_leave_trick_gets_no_answer() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut v = Device::create("victim", "phone", ds.clone(), mem()).await.unwrap();
    let mut m = Device::create("mallory", "phone", ds.clone(), mem()).await.unwrap();
    let mut answers = 0;
    for _ in 0..3 {
        let chat = m.create_chat().await.unwrap();
        m.add(&chat, &["victim"]).await.unwrap();
        v.sync().await.unwrap();
        m.leave(&chat).await.unwrap();
        let before = server.audit_stored_envelopes().len();
        v.sync().await.unwrap();
        let after = server.audit_stored_envelopes().len();
        answers += after.saturating_sub(before);
    }
    eprintln!("CW5 envelopes my phone sent after the stranger's leave trick: {answers}");
    assert_eq!(answers, 0);
}

// ---------------- relay (A-1) ----------------

/// A TCP pass-through that keeps a copy of every byte sent through it.
async fn tap(to: String) -> (String, Arc<std::sync::Mutex<Vec<u8>>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let seen: Arc<std::sync::Mutex<Vec<u8>>> = Arc::default();
    let s = seen.clone();
    let to = to.trim_start_matches("http://").to_string();
    tokio::spawn(async move {
        loop {
            let Ok((c, _)) = l.accept().await else { return };
            let s = s.clone();
            let to = to.clone();
            tokio::spawn(async move {
                let Ok(u) = tokio::net::TcpStream::connect(&to).await else { return };
                let (mut cr, mut cw) = c.into_split();
                let (mut ur, mut uw) = u.into_split();
                let up = async move {
                    let mut b = vec![0u8; 65536];
                    loop {
                        let n = cr.read(&mut b).await.unwrap_or(0);
                        if n == 0 { let _ = uw.shutdown().await; return; }
                        s.lock().unwrap().extend_from_slice(&b[..n]);
                        if uw.write_all(&b[..n]).await.is_err() { return; }
                    }
                };
                let down = async move { let _ = tokio::io::copy(&mut ur, &mut cw).await; };
                tokio::join!(up, down);
            });
        }
    });
    (url, seen)
}

fn has(hay: &[u8], needle: &str) -> bool {
    hay.windows(needle.len()).any(|w| w == needle.as_bytes())
}

/// RL1-RL3: two phones that use the relay do everything (sign-up, chat,
/// photo, profile, channel). (1) Every call reaches our server only as a
/// sealed relay call: nothing goes around the relay (that would show our
/// server the phone's internet address). (2) What the relay company sees
/// has no ID, name or text. (3) 8 sign-ups through one relay all work
/// (the relay is one address for everyone).
#[tokio::test]
async fn rl_everything_goes_sealed_through_the_relay() {
    use burumy_ds::{http::serve_with_gateway, ohttp_gw, relay};
    use burumy_mls::HttpDs;
    let gw = Arc::new(ohttp_gw::from_file_text(&burumy_ds::opkey::hex(&burumy_ds::opkey::random32())).unwrap());
    let keys = ohttp_gw::public_list(&gw);
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let real = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(serve_with_gateway(l, Arc::new(Ds::new()), Some(gw)));
    // server side tap (what our server receives), relay, phone side tap
    // (what the relay company receives).
    let (srv, at_server) = tap(real.clone()).await;
    let rl = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let relay_url = format!("http://{}", rl.local_addr().unwrap());
    tokio::spawn(relay::serve(rl, format!("{srv}/v0/ohttp")));
    let (relay_in, at_relay) = tap(relay_url.clone()).await;
    let via = || HttpDs::with_relay(&srv, &relay_in, &keys).unwrap();

    let mut a = Device::create("relayalice", "phone", via(), burumy_mls::Db::in_memory("t").unwrap()).await.unwrap();
    let mut b = Device::create("relaybobby", "phone", via(), burumy_mls::Db::in_memory("t").unwrap()).await.unwrap();
    a.set_profile(r#"{"name":"앨리스 PROFILE-NAME"}"#.as_bytes()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["relaybobby"]).await.unwrap();
    b.sync().await.unwrap();
    let c = b.invites()[0].0.clone();
    b.accept_invite(&c).await.unwrap();
    a.sync().await.unwrap();
    a.send(&chat, "m.room.message", "SECRET-RELAY-TEXT 안녕".as_bytes()).await.unwrap();
    let photo: Vec<u8> = (0..100_000u32).map(|i| (i % 7) as u8).collect();
    let r = a.upload(&photo).await.unwrap();
    let ev = b.sync().await.unwrap();
    assert!(ev.iter().any(|e| matches!(e, Event::Message { body, .. } if has(body, "SECRET-RELAY-TEXT"))));
    assert_eq!(b.download(&r).await.unwrap(), photo);
    let admins = a.create_channel().await.unwrap();
    let link = a.channel_link(&admins).unwrap();
    a.channel_post(&admins, "m.room.message", b"CHANNEL-POST-TEXT").await.unwrap();
    let ch = b.follow(&link).unwrap();
    b.sync().await.unwrap();
    let _ = b.channel_view(&ch, 1).await;
    let _ = b.profile("relayalice").await;

    // (3) more sign-ups through the same relay.
    let mut ok = 0;
    for k in 0..8 {
        if Device::create(&format!("relayuser{k:02}"), "phone", via(), burumy_mls::Db::in_memory("t").unwrap()).await.is_ok() {
            ok += 1;
        }
    }

    let s = at_server.lock().unwrap().clone();
    let text = String::from_utf8_lossy(&s);
    let lines: Vec<&str> = text.lines().filter(|l| l.starts_with("POST ") || l.starts_with("GET ")).collect();
    let around: Vec<&&str> = lines.iter().filter(|l| !l.starts_with("POST /v0/ohttp ")).collect();
    let r = at_relay.lock().unwrap().clone();
    let leaks: Vec<&str> = ["relayalice", "relaybobby", "SECRET-RELAY-TEXT", "PROFILE-NAME", "CHANNEL-POST-TEXT", "/v0/"]
        .into_iter()
        .filter(|n| has(&r, n) || (*n != "/v0/" && has(&s, n)))
        .collect();
    eprintln!("RL calls at server: {} (around the relay: {around:?}); words seen by relay/server wire: {leaks:?}; sign-ups via relay {ok}/8", lines.len());
    assert!(around.is_empty(), "calls went around the relay: {around:?}");
    assert!(leaks.is_empty(), "readable on the wire: {leaks:?}");
    assert_eq!(ok, 8);
}

/// CW6: my chat with a contact is OPEN on screen, so the app marks it read
/// whenever something new arrives. The contact sends 20 reactions to
/// messages that don't exist: my phone must not send a read mark for each.
#[tokio::test]
async fn cw6_open_chat_no_mark_per_invisible_poke() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut v = Device::create("victim", "phone", ds.clone(), mem()).await.unwrap();
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["victim"]).await.unwrap();
    v.sync().await.unwrap();
    let c = v.invites()[0].0.clone();
    v.accept_invite(&c).await.unwrap();
    a.sync().await.unwrap();
    let real = a.send(&chat, "m.room.message", br#"{"msgtype":"m.text","body":"hello"}"#).await.unwrap();
    v.sync().await.unwrap();
    v.mark_read(&c, &real).await.unwrap(); // I read it: one mark is fine.
    a.sync().await.unwrap();
    let mut marks = 0;
    for k in 0..20 {
        let rid = a.send(&chat, "m.reaction", &reaction_to(&format!("$ghost{k}"))).await.unwrap();
        v.sync().await.unwrap();
        // What the app does with the chat open: mark the newest event read.
        v.mark_read(&c, &rid).await.unwrap();
        marks += from_user(&a.sync().await.unwrap(), "victim").iter().filter(|k| *k == "read").count();
    }
    eprintln!("CW6 read marks sent back for 20 ghost reactions with chat open: {marks}");
    assert_eq!(marks, 0);
    // A real new message still gets its mark.
    let real2 = a.send(&chat, "m.room.message", br#"{"msgtype":"m.text","body":"again"}"#).await.unwrap();
    v.sync().await.unwrap();
    v.mark_read(&c, &real2).await.unwrap();
    assert_eq!(from_user(&a.sync().await.unwrap(), "victim").iter().filter(|k| *k == "read").count(), 1);
}
