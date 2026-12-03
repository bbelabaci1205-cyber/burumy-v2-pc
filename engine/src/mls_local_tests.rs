// The new engine's test world inside the page (`mls-local`): sign up on the
// server "local", the people in it bring their chats, answer when written to.
use crate::Engine;
use crate::transport::{Membership, Transport};

fn texts(v: Vec<crate::Message>) -> Vec<String> {
    v.into_iter().filter(|m| m.kind == "text").filter_map(|m| m.body).collect()
}

#[tokio::test]
async fn friends_answer_inside_the_page() {
    let _g = ONE_WORLD.lock().await;
    crate::local_world::set_script(&crate::local_world::default_script().to_string(), vec![]).unwrap();
    let d = std::env::temp_dir().join(format!("burumy-engine-local-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let e = Engine::open("local", &d, "pass").await.unwrap();
    e.register("eric", "unused-pass-1", None).await.unwrap();
    e.sync_once().await.unwrap();
    // The chats are just there (no invitations to say yes to).
    assert!(e.t.rooms(Membership::Invited).is_empty());
    let joined = e.t.rooms(Membership::Joined);
    assert_eq!(joined.len(), 3, "엄마, 민지, group");
    // 엄마's chat: her hello, then my message, then her answer.
    let mut mom = None;
    for r in &joined {
        let t = texts(e.timeline(r, 50).await.unwrap());
        if t.first().is_some_and(|s| s.contains("엄마")) {
            mom = Some(r.clone());
        }
    }
    let mom = mom.expect("엄마's chat");
    // Names come from the friends' own sealed profiles.
    assert_eq!(e.t.room_display_name(&mom).await.as_deref(), Some("엄마"));
    e.send_text(&mom, "엄마 안녕").await.unwrap();
    for _ in 0..3 {
        e.sync_once().await.unwrap();
    }
    let t = texts(e.timeline(&mom, 50).await.unwrap());
    assert_eq!(t.len(), 3, "{t:?}");
    assert_eq!(t[1], "엄마 안녕");
    assert_eq!(t[2], "그래, 잘 받았어 😊");
    // A chat I start with 서준 myself: he says yes and answers.
    let seojun = crate::transport::UserId::parse("@seojun:local").unwrap();
    let dm = e.create_dm(&seojun).await.unwrap();
    for _ in 0..2 {
        e.sync_once().await.unwrap();
    }
    e.send_text(&dm, "서준씨 내일 봐요").await.unwrap();
    for _ in 0..3 {
        e.sync_once().await.unwrap();
    }
    assert_eq!(texts(e.timeline(&dm, 50).await.unwrap()), vec!["서준씨 내일 봐요", "확인했어요!"]);
}

/// A script from the app (the v2 preview's chats): every kind of step goes
/// through for real, in order, a few per sync.
#[tokio::test]
async fn the_app_world_plays_for_real() {
    // One world per process: wait for the default-world test to finish.
    let _g = ONE_WORLD.lock().await;
    let png = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../app/assets/demo/photo.png")).unwrap();
    let n = png.len();
    let script = serde_json::json!({
        "people": {
            "mina": { "name": "김민지", "lines": ["네!"] },
            "leo": { "name": "박서준" },
            "news": { "name": "부루미 소식", "photo": { "at": 0, "len": n, "mime": "image/png" } }
        },
        "rooms": {
            "r0": { "kind": "dm", "by": "mina", "with": ["mina", "me"] },
            "team": { "kind": "group", "name": "디자인 팀", "by": "mina", "with": ["mina", "leo", "me"], "about": "시안 공유방", "photo": { "at": 0, "len": n } },
            "ch": { "kind": "channel", "name": "부루미 소식", "by": "news", "with": ["news", "me"] },
            "mine": { "kind": "group", "name": "내가 만든 방", "by": "me", "with": ["me", "leo"] }
        },
        "ops": [
            { "room": "r0", "from": "mina", "id": "a", "op": "text", "body": "안녕하세요!", "ago": 86400 },
            { "room": "r0", "from": "me", "id": "b", "op": "text", "body": "반가워요", "reply": "a" },
            { "room": "r0", "from": "me", "id": "img", "op": "file", "name": "photo.png", "media": [0, n, "image/png"], "caption": "주말 사진" },
            { "room": "r0", "from": "mina", "id": "vo", "op": "file", "name": "p.png", "media": [0, n, "image/png"], "once": true },
            { "room": "r0", "from": "me", "id": "vc", "op": "voice", "media": [0, n, "audio/ogg"], "ms": 12000, "wave": [100, 500, 900] },
            { "room": "r0", "from": "mina", "op": "react", "to": "img", "key": "❤️" },
            { "room": "r0", "from": "mina", "id": "e", "op": "text", "body": "내일 3시?" },
            { "room": "r0", "from": "mina", "op": "edit", "to": "e", "body": "내일 4시에 볼까요?" },
            { "room": "team", "from": "leo", "id": "p", "op": "poll", "question": "점심?", "answers": ["김밥", "라면"] },
            { "room": "team", "from": "mina", "op": "vote", "to": "p", "choices": ["a1"] },
            { "room": "team", "from": "mina", "id": "pin", "op": "text", "body": "시안 올렸어요" },
            { "room": "team", "from": "mina", "op": "pin", "to": "pin" },
            { "room": "team", "from": "leo", "op": "location", "lat": 37.5, "lon": 127.0 },
            { "room": "ch", "from": "news", "op": "text", "body": "부루미 새 소식이에요" },
            { "room": "mine", "from": "me", "op": "text", "body": "내 방이에요" },
            { "room": "r0", "from": "mina", "op": "nonsense" },
            { "room": "r0", "from": "mina", "op": "text", "body": "끝" }
        ]
    });
    crate::local_world::set_script(&script.to_string(), png).unwrap();
    let d = std::env::temp_dir().join(format!("burumy-engine-world-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let e = Engine::open("local", &d, "pass").await.unwrap();
    e.register("eric2", "unused-pass-1", None).await.unwrap();
    for _ in 0..4 {
        e.sync_once().await.unwrap();
    }
    let joined = e.t.rooms(Membership::Joined);
    assert_eq!(joined.len(), 4, "dm, group, channel, my own group");
    let mut by_name = std::collections::BTreeMap::new();
    for r in &joined {
        by_name.insert(e.t.room_display_name(r).await.unwrap_or_default(), r.clone());
    }
    let dm = &by_name["김민지"];
    let t = e.timeline(dm, 50).await.unwrap();
    let kinds: Vec<&str> = t.iter().map(|m| m.kind.as_str()).collect();
    assert_eq!(kinds, ["text", "text", "image", "image", "audio", "text", "text"], "{t:#?}");
    assert_eq!(t[1].reply_to.as_deref(), Some(t[0].event_id.as_str()));
    // Sent "as of" a day earlier (the preview's own times).
    let now = crate::format::now_ms();
    assert!(t[0].ts < now - 86_000_000 && t[1].ts > now - 600_000, "{} {}", t[0].ts, t[1].ts);
    assert!(t[1].mine && t[2].mine && !t[3].mine);
    assert_eq!(t[2].caption.as_deref(), Some("주말 사진"));
    assert!(t[3].view_once);
    assert_eq!(t[4].voice.as_ref().map(|v| v.duration_ms), Some(12000));
    assert_eq!(t[2].reactions.len(), 1);
    assert_eq!(t[5].body.as_deref(), Some("내일 4시에 볼까요?"));
    assert!(t[5].edited);
    assert_eq!(t[6].body.as_deref(), Some("끝"), "a broken step is skipped");
    let team = &by_name["디자인 팀"];
    let t = e.timeline(team, 50).await.unwrap();
    let poll = t.iter().find_map(|m| m.poll.as_ref()).expect("poll");
    assert_eq!(poll.voters, 1);
    assert!(t.iter().any(|m| m.kind == "location"), "{t:#?}");
    assert_eq!(e.room_about(team).await, "시안 공유방");
    assert!(by_name.contains_key("부루미 소식"));
    assert!(by_name.contains_key("내가 만든 방"));
    // The people still answer the person.
    e.send_text(dm, "고마워요").await.unwrap();
    for _ in 0..3 {
        e.sync_once().await.unwrap();
    }
    let t = e.timeline(dm, 50).await.unwrap();
    assert_eq!(t.last().and_then(|m| m.body.as_deref()), Some("네!"));
}

static ONE_WORLD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The real preview world from the app (made by the app's
/// test/mls_world_test.dart into a file): every step goes through. Run by
/// hand: BURUMY_WORLD=/path/world (reads world.json + world.bin).
#[tokio::test]
#[ignore]
async fn the_preview_world_plays() {
    let _g = ONE_WORLD.lock().await;
    let base = std::env::var("BURUMY_WORLD").expect("BURUMY_WORLD");
    let json = std::fs::read_to_string(format!("{base}.json")).unwrap();
    let media = std::fs::read(format!("{base}.bin")).unwrap();
    // Chats of others in the community are not mine to be in.
    let rooms = serde_json::from_str::<serde_json::Value>(&json).unwrap()["rooms"]
        .as_object()
        .unwrap()
        .values()
        .filter(|r| r["with"].as_array().is_some_and(|w| w.iter().any(|u| u == "me")))
        .count();
    crate::local_world::set_script(&json, media).unwrap();
    let d = std::env::temp_dir().join(format!("burumy-engine-preview-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let e = Engine::open("local", &d, "pass").await.unwrap();
    e.register("eric3", "unused-pass-1", None).await.unwrap();
    let t0 = std::time::Instant::now();
    for i in 0..200 {
        e.sync_once().await.unwrap();
        if e.t.rooms(Membership::Joined).len() >= rooms && i > 60 {
            break;
        }
    }
    eprintln!("took {:?}", t0.elapsed());
    for r in e.t.rooms(Membership::Joined) {
        // Every chat has a name (my saved messages get theirs from the app).
        let saved = e.saved_room(false).await.unwrap();
        assert!(Some(&r) == saved.as_ref() || e.is_community(&r).await || !e.t.room_display_name(&r).await.unwrap_or_default().is_empty());
    }
    // The preview's community, with every chat in it (the hidden one too:
    // I own it).
    for c in e.communities().await {
        eprintln!("community {} {} chats {:?}", c.name, c.role, c.chats.iter().map(|x| (&x.name, x.hidden, &x.state, x.members)).collect::<Vec<_>>());
    }
    let calls = e.call_log(10).await.unwrap();
    eprintln!("calls {:?}", calls.iter().map(|c| (&c.state, c.started_at, c.ended_at)).collect::<Vec<_>>());
    assert_eq!(e.t.rooms(Membership::Joined).len(), rooms);
}

/// A world played before the script grew (Eric 2026-12-03: a group made
/// before 주제 came had no topic tabs): only the steps marked "catch_up"
/// come, once, and the old chats get nothing twice.
#[tokio::test]
async fn an_older_world_catches_up_once() {
    let _g = ONE_WORLD.lock().await;
    let old = serde_json::json!({
        "people": { "mina": { "name": "김민지" }, "leo": { "name": "박서준" } },
        "rooms": {
            "r0": { "kind": "dm", "by": "mina", "with": ["mina", "me"] },
            "club": { "kind": "group", "name": "과학 동아리", "by": "me", "with": ["me", "mina", "leo"] }
        },
        "ops": [
            { "room": "r0", "from": "mina", "op": "text", "body": "하나" },
            { "room": "club", "from": "leo", "op": "text", "body": "안녕" },
            { "room": "r0", "from": "mina", "op": "text", "body": "둘" }
        ]
    });
    crate::local_world::set_script(&old.to_string(), vec![]).unwrap();
    let d = std::env::temp_dir().join(format!("burumy-engine-catchup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let e = Engine::open("local", &d, "pass").await.unwrap();
    e.register("eric3", "unused-pass-1", None).await.unwrap();
    for _ in 0..3 {
        e.sync_once().await.unwrap();
    }
    // The app now hands in a longer script: the topic list for the club
    // and a whole new group, in the middle of the old steps.
    let new = serde_json::json!({
        "people": { "mina": { "name": "김민지" }, "leo": { "name": "박서준" }, "yuna": { "name": "유나" } },
        "rooms": {
            "r0": { "kind": "dm", "by": "mina", "with": ["mina", "me"] },
            "club": { "kind": "group", "name": "과학 동아리", "by": "me", "with": ["me", "mina", "leo"] },
            "trip": { "kind": "group", "name": "제주 여행 모임", "by": "yuna", "with": ["yuna", "me"] }
        },
        "ops": [
            { "room": "trip", "from": "yuna", "op": "text", "body": "제주 가요", "catch_up": "trip#0" },
            { "room": "r0", "from": "mina", "op": "text", "body": "하나" },
            { "room": "club", "from": "me", "op": "config", "key": "topics", "value": { "h": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" }, "catch_up": "topics:club:config" },
            { "room": "club", "from": "leo", "op": "text", "body": "안녕" },
            { "room": "trip", "from": "yuna", "op": "text", "body": "일정 올려요", "topic": "tplan", "catch_up": "trip#1" },
            { "room": "r0", "from": "mina", "op": "text", "body": "둘" }
        ]
    });
    crate::local_world::set_script(&new.to_string(), vec![]).unwrap();
    for _ in 0..4 {
        e.sync_once().await.unwrap();
    }
    let joined = e.t.rooms(Membership::Joined);
    let mut by_name = std::collections::BTreeMap::new();
    for r in &joined {
        by_name.insert(e.t.room_display_name(r).await.unwrap_or_default(), r.clone());
    }
    assert_eq!(joined.len(), 3, "{by_name:?}");
    let trip = e.timeline(&by_name["제주 여행 모임"], 50).await.unwrap();
    let bodies: Vec<_> = trip.iter().filter_map(|m| m.body.clone()).collect();
    assert_eq!(bodies, ["제주 가요", "일정 올려요"]);
    assert_eq!(trip[1].topic.as_deref(), Some("tplan"));
    let dm = e.timeline(&by_name["김민지"], 50).await.unwrap();
    let bodies: Vec<_> = dm.iter().filter_map(|m| m.body.clone()).collect();
    assert_eq!(bodies, ["하나", "둘"], "old steps never come again");
    let club = &by_name["과학 동아리"];
    let cfg: serde_json::Value = serde_json::from_str(&e.room_config(club).await).unwrap();
    assert_eq!(cfg["topics"], serde_json::json!({ "h": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" }), "{cfg}");
    // More syncs: nothing comes twice.
    for _ in 0..3 {
        e.sync_once().await.unwrap();
    }
    assert_eq!(e.timeline(&by_name["제주 여행 모임"], 50).await.unwrap().len(), trip.len());
}
