// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Test only (`mls-local`): the people living in the test page, and the
//! chats they bring.
//!
//! Each person here is a whole phone of their own (an [`Engine`] on the
//! server inside the page), so everything they send goes the real way:
//! sealed by MLS, through the server code, opened by the person testing.
//! The app hands in a script (the v2 preview's example chats, see the app's
//! demo/mls_world.dart); without one a small default world is used (엄마,
//! 김민지, 박서준 and a group). The script plays a few steps on every sync of
//! the person's phone, so chats fill in while the app is already open, and
//! the people answer when the person writes to them.
use std::collections::BTreeMap;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, anyhow};
use burumy_mls::Event as MEvent;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Mutex, OnceCell};

use crate::Engine;
use crate::transport::{RoomId, UserId};

/// The server address that means "inside this page".
pub const LOCAL: &str = crate::transport::mls::here::LOCAL;
/// The people's phone databases: a made-up test world, nothing to protect.
const BOT_PASS: &str = "burumy local test friend";
/// Script steps per sync (the browser stays smooth).
const STEPS_PER_TURN: usize = 10;
#[cfg(target_arch = "wasm32")]
const SAVE_KEY: &str = "burumy-local-play-v8";

#[derive(Deserialize, Default)]
pub struct Script {
    #[serde(default)]
    people: BTreeMap<String, Person>,
    #[serde(default)]
    rooms: BTreeMap<String, Plan>,
    #[serde(default)]
    ops: Vec<Value>,
    /// Photos, videos, voice: one blob, ops point in with [offset, length].
    #[serde(skip)]
    media: Vec<u8>,
}

#[derive(Deserialize)]
struct Person {
    name: String,
    /// What they say back when the person writes (in turn).
    #[serde(default)]
    lines: Vec<String>,
    #[serde(default)]
    photo: Option<Media>,
}

#[derive(Deserialize)]
struct Plan {
    /// "dm", "group" or "channel".
    kind: String,
    #[serde(default)]
    name: String,
    /// Who makes the chat ("me" = the person).
    by: String,
    /// Everyone in it, `by` included.
    with: Vec<String>,
    #[serde(default)]
    about: String,
    #[serde(default)]
    photo: Option<Media>,
}

#[derive(Deserialize, Clone)]
struct Media {
    at: usize,
    len: usize,
    #[serde(default)]
    mime: String,
}

/// How far the world got (kept in the page with the phones).
#[derive(Serialize, Deserialize, Default)]
struct Play {
    /// The person's ID ("" = nobody signed up yet).
    me: String,
    /// Next script step.
    next: usize,
    /// Script chat → real chat.
    rooms: BTreeMap<String, String>,
    /// "chat/message" in the script → real message id.
    ids: BTreeMap<String, String>,
    /// How many answers each person gave (picks the next line).
    turns: BTreeMap<String, usize>,
    /// How many steps the script had when this world was played (0 = a
    /// world saved before this was kept: taken as played to the end).
    #[serde(default)]
    len: usize,
    /// Steps marked "catch_up" that happened (see [`catch_up`]).
    #[serde(default)]
    done: std::collections::BTreeSet<String>,
}

struct People {
    phones: BTreeMap<String, Engine>,
    /// News the phones got while the script was busy.
    inbox: Vec<(String, MEvent)>,
}

struct World {
    play: Mutex<Play>,
    people: Mutex<People>,
    busy: AtomicBool,
    #[cfg(target_arch = "wasm32")]
    saved: std::sync::Mutex<String>,
}

static SCRIPT: RwLock<Option<&'static Script>> = RwLock::new(None);
static WORLD: OnceCell<World> = OnceCell::const_new();

/// The app hands in the world to play (on the web: right after its first
/// screen; the world waits for it).
pub fn set_script(json: &str, media: Vec<u8>) -> Result<()> {
    let mut s: Script = serde_json::from_str(json).context("world script")?;
    s.media = media;
    // Kept for the page's whole life (one world per page).
    *SCRIPT.write().unwrap() = Some(Box::leak(Box::new(s)));
    Ok(())
}

fn script() -> &'static Script {
    if let Some(s) = *SCRIPT.read().unwrap() {
        return s;
    }
    let s: &'static Script = Box::leak(Box::new(serde_json::from_value(default_script()).unwrap_or_default()));
    *SCRIPT.write().unwrap() = Some(s);
    s
}

/// Without a script from the app: 엄마 and 민지 say hello in their own
/// chats, and 민지 starts a group with 서준.
pub(crate) fn default_script() -> Value {
    json!({
        "people": {
            "mom": { "name": "엄마", "lines": ["그래, 잘 받았어 😊", "밥은 챙겨 먹었니?", "오늘도 수고 많았어!", "엄마는 지금 시장 가는 중이야", "그래그래, 이따 전화할게"] },
            "minji": { "name": "김민지", "lines": ["잘 받았어요! 새 엔진으로 잠겨서 왔어요 🔒", "오 좋아요 👍", "지금 회의 끝났어요. 이따 얘기해요!", "ㅋㅋㅋ 진짜요?"] },
            "seojun": { "name": "박서준", "lines": ["확인했어요!", "ㅋㅋ 좋아요", "오 진짜요?", "내일 봬요 🙌"] }
        },
        "rooms": {
            "mom": { "kind": "dm", "by": "mom", "with": ["mom", "me"] },
            "minji": { "kind": "dm", "by": "minji", "with": ["minji", "me"] },
            "group": { "kind": "group", "name": "부루미 새 엔진 테스트방", "by": "minji", "with": ["minji", "seojun", "me"] }
        },
        "ops": [
            { "room": "mom", "from": "mom", "op": "text", "body": "새 부루미 써 보는 거야? 엄마한테 아무거나 보내 봐 😊" },
            { "room": "minji", "from": "minji", "op": "text", "body": "안녕하세요! 새 엔진(MLS)으로 보내는 첫 메시지예요 🔒" },
            { "room": "group", "from": "minji", "op": "text", "body": "다 같이 새 엔진 써 봐요! 여기 쓰면 민지가 답해요 😄" }
        ]
    })
}

async fn world() -> Result<&'static World> {
    WORLD
        .get_or_try_init(async || {
            #[allow(unused_mut)]
            let mut play = Play::default();
            #[cfg(target_arch = "wasm32")]
            if let Some(b) = crate::transport::mls::web_store_load(SAVE_KEY).await?
                && let Ok(p) = serde_json::from_slice(&b)
            {
                play = p;
            }
            Ok::<_, anyhow::Error>(World {
                play: Mutex::new(play),
                people: Mutex::new(People { phones: BTreeMap::new(), inbox: vec![] }),
                busy: AtomicBool::new(false),
                #[cfg(target_arch = "wasm32")]
                saved: Default::default(),
            })
        })
        .await
}

/// Someone signed up in the page: the world starts for them.
pub async fn start(user: &str) {
    let Ok(w) = world().await else { return };
    let mut p = w.play.lock().await;
    *p = Play { me: user.to_string(), len: script().ops.len(), ..Default::default() };
}

/// One turn of the world (on each sync of the person's phone): the people
/// read what came and answer, then the next few script steps happen.
pub async fn tick(me: &Engine) {
    if !me.local.load(Ordering::SeqCst) {
        return;
    }
    // In the page the app hands in the world right after its first screen
    // (opens faster, 2026-12-02); until then the people wait a turn.
    #[cfg(target_arch = "wasm32")]
    if SCRIPT.read().unwrap().is_none() {
        return;
    }
    let Ok(w) = world().await else { return };
    // The script itself syncs the person's phone: no turn inside a turn.
    if w.busy.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Err(e) = Box::pin(turn(w, me)).await {
        log(&format!("test world: {e:#}"));
    }
    w.busy.store(false, Ordering::SeqCst);
    save(w).await;
}

fn log(s: &str) {
    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&s.into());
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{s}");
}

async fn turn(w: &World, me: &Engine) -> Result<()> {
    let mut play = w.play.lock().await;
    if play.me.is_empty() || me.user_id().map(|u| u.localpart().to_string()).as_deref() != Some(play.me.as_str()) {
        return Ok(());
    }
    let mut people = w.people.lock().await;
    let s = script();
    // The script changed since this world was played (the app got new
    // chats): a finished world doesn't play the new script from where the
    // old one ended (that would be other chats' steps again); it only gets
    // the steps marked "catch_up" below.
    if play.len != s.ops.len() {
        if (play.len == 0 && play.next > 0) || (play.len > 0 && play.next >= play.len) {
            play.next = play.next.max(s.ops.len());
        }
        play.len = s.ops.len();
    }
    let mut n = 0;
    while play.next < s.ops.len() && n < STEPS_PER_TURN {
        let op = &s.ops[play.next];
        let at = play.next;
        n += play_step(me, &mut people, &mut play, op, at).await;
        play.next += 1;
        // Keep the world, the server and the phones in step after every
        // step: a reload in the middle of a turn used to bring back an
        // older server (phones then never got a turn again) and replay
        // steps (the same chat made again, empty).
        save_play(&play).await;
        crate::transport::mls::here::save().await;
    }
    if play.next >= s.ops.len() && n < STEPS_PER_TURN {
        catch_up(me, &mut people, &mut play, STEPS_PER_TURN - n).await;
    }
    answer(&mut people, &mut play).await
}

/// One script step, sent "as of" the preview's time (newest message =
/// now). Returns its cost; a step that can't happen is skipped (logged).
async fn play_step(me: &Engine, people: &mut People, play: &mut Play, op: &Value, at: usize) -> usize {
    burumy_mls::set_clock_back(op["ago"].as_u64().unwrap_or(0));
    // Boxed: a step is a big future (debug test threads overflowed their stack).
    let r = Box::pin(step(me, people, play, op)).await;
    burumy_mls::set_clock_back(0);
    if let Some(once) = op["catch_up"].as_str() {
        play.done.insert(once.to_string());
    }
    match r {
        Ok(cost) => cost,
        Err(e) => {
            log(&format!("test world step {at}: {e:#}"));
            1
        }
    }
}

/// A world played before the script got new chats (or a group's topic
/// list) gets those steps once, after the rest, in script order.
async fn catch_up(me: &Engine, people: &mut People, play: &mut Play, budget: usize) {
    let s = script();
    let mut n = 0;
    for (i, op) in s.ops.iter().enumerate() {
        if n >= budget {
            break;
        }
        match op["catch_up"].as_str() {
            Some(once) if !play.done.contains(once) => {
                n += play_step(me, people, play, op, i).await;
                save_play(play).await;
                crate::transport::mls::here::save().await;
            }
            _ => {}
        }
    }
}

fn uid(user: &str) -> Result<UserId> {
    UserId::parse(format!("@{user}:{LOCAL}"))
}

fn rid(id: &str) -> Result<RoomId> {
    RoomId::parse(id)
}

/// The phone of someone living in the page (made the first time).
async fn phone(people: &mut People, user: &str) -> Result<Engine> {
    if let Some(e) = people.phones.get(user) {
        return Ok(e.clone());
    }
    #[cfg(target_arch = "wasm32")]
    let dir = std::path::PathBuf::from(format!("burumy-local-v8-{user}"));
    #[cfg(not(target_arch = "wasm32"))]
    let dir = std::env::temp_dir().join(format!("burumy-local-{}-{user}", std::process::id()));
    let e = Engine::open(LOCAL, &dir, BOT_PASS).await?;
    // Their phone never plays the world itself.
    e.local.store(false, Ordering::SeqCst);
    // A phone saved just before a reload that the server never saved:
    // the server doesn't know them. Start that phone again.
    if e.is_logged_in() {
        let ds = crate::transport::mls::here::ds().await?;
        if ds.uik_get(burumy_mls_proto::UikGet { user: user.to_string(), find: None }).is_err() {
            let _ = e.logout().await;
        }
    }
    if !e.is_logged_in() {
        e.register(user, BOT_PASS, None).await?;
        crate::transport::mls::here::save().await;
        if let Some(p) = script().people.get(user) {
            e.set_my_name(&p.name).await?;
            if let Some(m) = &p.photo {
                e.set_my_photo(mime(m), bytes(m)?).await?;
            }
        }
    }
    people.phones.insert(user.to_string(), e.clone());
    Ok(e)
}

fn mime(m: &Media) -> &str {
    if m.mime.is_empty() { "image/png" } else { &m.mime }
}

fn bytes(m: &Media) -> Result<Vec<u8>> {
    script().media.get(m.at..m.at + m.len).map(<[u8]>::to_vec).ok_or_else(|| anyhow!("media out of range"))
}

/// The phone that sends as `who` ("me" = the person).
async fn sender(me: &Engine, people: &mut People, who: &str) -> Result<Engine> {
    if who == "me" { Ok(me.clone()) } else { phone(people, who).await }
}

/// A person's phone reads what came (kept for answering later).
async fn read_news(people: &mut People, user: &str) -> Result<()> {
    let e = phone(people, user).await?;
    let evs = e.t.with(async |d| Ok(d.sync().await?)).await?;
    people.inbox.extend(evs.into_iter().map(|ev| (user.to_string(), ev)));
    Ok(())
}

/// The real chat for a script chat (made, with everyone in, the first time).
async fn room(me: &Engine, people: &mut People, play: &mut Play, key: &str) -> Result<(RoomId, usize)> {
    if let Some(r) = play.rooms.get(key) {
        return Ok((rid(r)?, 0));
    }
    let plan = script().rooms.get(key).ok_or_else(|| anyhow!("no chat {key}"))?;
    if plan.kind == "saved" {
        let r = me.saved_room(true).await?.ok_or_else(|| anyhow!("no saved chat"))?;
        play.rooms.insert(key.to_string(), r.to_string());
        return Ok((r, 1));
    }
    let name = |u: &str| {
        if u == "me" { play.me.clone() } else { u.to_string() }
    };
    let maker = sender(me, people, &plan.by).await?;
    let others: Vec<String> = plan.with.iter().filter(|u| **u != plan.by).cloned().collect();
    for u in &others {
        if u != "me" {
            phone(people, u).await?;
        }
    }
    let invite = others.iter().map(|u| uid(&name(u))).collect::<Result<Vec<_>>>()?;
    if plan.kind == "community" {
        // A community: made by `by`, everyone in it gets its key (the
        // app does that through shared chats; here the phones just take it),
        // and anyone may add their own chats (as in the preview).
        let r = maker.create_community(&plan.name, &plan.about).await.context("community")?;
        maker.set_community_add_all(&r, true).await?;
        if !invite.is_empty() {
            maker.invite_users(&r, &invite.iter().map(|u| u.to_string()).collect::<Vec<_>>()).await?;
        }
        let keys = maker.community_keys(&r).await.ok_or_else(|| anyhow!("no community key"))?;
        let given = json!({ "community": r.as_str(), "k": keys.k });
        let by = uid(&name(&plan.by))?.to_string();
        for u in &others {
            let e = if u == "me" {
                me.sync_quiet().await?;
                me.clone()
            } else {
                read_news(people, u).await?;
                phone(people, u).await?
            };
            e.take_community_key(&by, &given).await?;
            e.join(&r).await.with_context(|| format!("{u} joins the community"))?;
        }
        play.rooms.insert(key.to_string(), r.to_string());
        return Ok((r, 1 + others.len() / 4));
    }
    let r = match plan.kind.as_str() {
        "dm" => maker.create_dm(invite.first().ok_or_else(|| anyhow!("dm without anyone"))?).await?,
        k => maker.create_group(&plan.name, &invite, k == "channel").await.context("make")?,
    };
    // Known from now on, even if someone's "yes" below fails: a failed
    // join must not make the next step create the chat again.
    play.rooms.insert(key.to_string(), r.to_string());
    if let Some(m) = &plan.photo {
        maker.set_room_photo(&r, mime(m), bytes(m)?).await?;
    }
    if !plan.about.is_empty() {
        maker.set_room_about(&r, &plan.about).await?;
    }
    // Everyone else says yes (the person too: the chats are just there).
    for u in &others {
        if u == "me" {
            me.sync_quiet().await?;
            me.join(&r).await.context("i join")?;
        } else {
            read_news(people, u).await?;
            phone(people, u).await?.join(&r).await.with_context(|| format!("{u} joins"))?;
        }
    }
    play.rooms.insert(key.to_string(), r.to_string());
    Ok((r, 1 + others.len() / 4))
}

fn s<'a>(op: &'a Value, k: &str) -> &'a str {
    op[k].as_str().unwrap_or_default()
}

fn media_of(op: &Value) -> Result<Media> {
    let m = &op["media"];
    let at = m[0].as_u64().ok_or_else(|| anyhow!("no media"))? as usize;
    let len = m[1].as_u64().unwrap_or(0) as usize;
    Ok(Media { at, len, mime: m[2].as_str().unwrap_or_default().to_string() })
}

/// The preview's files inside a card ({"$upload": [at, len, mime]}), in order.
fn card_files(v: &Value, out: &mut Vec<Value>) {
    match v {
        Value::Object(o) => match o.get("$upload") {
            Some(m) => out.push(m.clone()),
            None => o.values().for_each(|x| card_files(x, out)),
        },
        Value::Array(a) => a.iter().for_each(|x| card_files(x, out)),
        _ => {}
    }
}

fn put_card_files(v: &mut Value, sent: &mut impl Iterator<Item = Value>) {
    match v {
        Value::Object(o) if o.contains_key("$upload") => {
            if let Some(f) = sent.next() {
                *v = f;
            }
        }
        Value::Object(o) => o.values_mut().for_each(|x| put_card_files(x, sent)),
        Value::Array(a) => a.iter_mut().for_each(|x| put_card_files(x, sent)),
        _ => {}
    }
}

/// One script step. Returns how much of the turn it used.
async fn step(me: &Engine, people: &mut People, play: &mut Play, op: &Value) -> Result<usize> {
    let key = s(op, "room");
    let (r, cost) = room(me, people, play, key).await?;
    // The sender's phone catches up first (what it answers or reacts to
    // must have arrived; a group change by someone else too).
    let from = s(op, "from");
    if from == "me" {
        me.sync_quiet().await?;
    } else {
        read_news(people, from).await?;
    }
    let e = sender(me, people, from).await?;
    let target = |k: &str| play.ids.get(&format!("{key}/{}", s(op, k))).cloned();
    // 주제 (tip 527): this step's message goes into its topic (cleared again
    // when the step ends, whatever happens).
    struct InTopic(String);
    impl Drop for InTopic {
        fn drop(&mut self) {
            crate::topic::set(&self.0, None);
        }
    }
    let _in_topic = (!s(op, "topic").is_empty()).then(|| {
        crate::topic::set(r.as_str(), Some(s(op, "topic")));
        InTopic(r.as_str().to_string())
    });
    let made = match s(op, "op") {
        "" => None,
        // A room setting (e.g. the topics fingerprint) and a hidden note
        // (the encrypted topic list) from an admin's phone.
        "config" => {
            e.set_room_config(&r, s(op, "key"), &op["value"].to_string()).await?;
            None
        }
        "signal" => {
            e.send_signal(&r, s(op, "kind"), &op["data"].to_string()).await?;
            None
        }
        "text" => {
            let body = s(op, "body");
            Some(match target("reply") {
                Some(to) if !s(op, "quote").is_empty() => e.reply_quote(&r, &to, body, s(op, "quote"), s(op, "quote_name")).await?,
                Some(to) => e.reply(&r, &to, body).await?,
                None => e.send_text(&r, body).await?,
            })
        }
        "file" => {
            let m = media_of(op)?;
            let (name, mime, data) = (s(op, "name"), mime(&m), bytes(&m)?);
            Some(if op["once"].as_bool() == Some(true) {
                e.send_view_once(&r, name, mime, data).await?
            } else {
                e.send_file_opts(&r, name, mime, data, s(op, "caption"), op["above"].as_bool() == Some(true)).await?
            })
        }
        "voice" => {
            let m = media_of(op)?;
            let wave: Vec<u16> = op["wave"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64().map(|x| x as u16)).collect()).unwrap_or_default();
            Some(e.send_voice(&r, mime(&m), bytes(&m)?, op["ms"].as_u64().unwrap_or(1000), &wave).await?)
        }
        "sticker" => Some(e.send_sticker(&r, s(op, "sticker")).await?),
        "bubble" => {
            let m = media_of(op)?;
            Some(e.send_bubble(&r, s(op, "kind"), mime(&m), bytes(&m)?).await?)
        }
        "poll" => {
            let answers: Vec<String> = op["answers"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
            let quiz = op["quiz"].as_u64().map(|x| x as u32);
            let close = op["close_at"].as_u64().unwrap_or(0);
            Some(
                e.create_poll(
                    &r,
                    s(op, "question"),
                    &answers,
                    op["anonymous"].as_bool() == Some(true),
                    op["multiple"].as_bool() == Some(true),
                    quiz,
                    s(op, "explain"),
                    close,
                    "",
                    vec![],
                )
                .await?,
            )
        }
        "vote" => {
            let poll = target("to").ok_or_else(|| anyhow!("vote: no poll"))?;
            let choices: Vec<String> = op["choices"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
            e.vote(&r, &poll, &choices).await?;
            None
        }
        "react" => {
            let to = target("to").ok_or_else(|| anyhow!("react: no message"))?;
            e.react(&r, &to, s(op, "key")).await?;
            None
        }
        "edit" => {
            let to = target("to").ok_or_else(|| anyhow!("edit: no message"))?;
            e.edit_in(&r, &to, s(op, "body"), false).await?;
            None
        }
        "pin" => {
            let to = target("to").ok_or_else(|| anyhow!("pin: no message"))?;
            e.pin(&r, &to, true).await?;
            None
        }
        "story" => {
            // To the 1:1 chat with the person (a friend's story), a group's
            // own story, or a member's story for one group only.
            let (mime, data) = match op.get("media") {
                Some(_) => {
                    let m = media_of(op)?;
                    (m.mime.clone(), bytes(&m)?)
                }
                None => (String::new(), vec![]),
            };
            let hours = op["hours"].as_u64().unwrap_or(24) as u32;
            let extras: Vec<String> = op["extra"].as_str().map(|x| vec![x.to_string()]).unwrap_or_default();
            let (only, room): (Vec<String>, String) = if op["group"].as_bool() == Some(true) {
                (vec![], r.to_string())
            } else if op["member"].as_bool() == Some(true) {
                (vec![], format!("members:{r}"))
            } else if s(op, "from") == "me" {
                (vec![], String::new())
            } else {
                (vec![r.to_string()], String::new())
            };
            e.post_stories(&mime, data, s(op, "caption"), &only, hours, &extras, &room).await?;
            None
        }
        "chat" => {
            let on = |k: &str| op[k].as_bool() == Some(true);
            if on("pinned") {
                e.set_chat_pinned(&r, true).await?;
            }
            if on("archived") {
                e.set_chat_archived(&r, true).await?;
            }
            if on("muted") {
                e.set_chat_muted(&r, true).await?;
            }
            None
        }
        "timer" => {
            e.set_timer(&r, op["secs"].as_u64().unwrap_or(0)).await?;
            None
        }
        "meetup" => Some(e.create_meetup(&r, s(op, "title"), op["starts"].as_u64().unwrap_or(0), op["ends"].as_u64().unwrap_or(0), s(op, "place")).await?),
        "card" => {
            // A card pointing at a message (고정 알림) names it by its script id.
            let mut data: Value = serde_json::from_str(s(op, "data"))?;
            // Files inside the card (a sticker set, a photo suggestion, an
            // import's parts) come as the preview's bytes: sent up locked
            // now, the card carries their place and key like the app's.
            let mut files = vec![];
            card_files(&data, &mut files);
            let mut sent = vec![];
            for m in files {
                let m = media_of(&json!({ "media": m }))?;
                sent.push(serde_json::from_str::<Value>(&e.upload_encrypted(bytes(&m)?).await?)?);
            }
            put_card_files(&mut data, &mut sent.into_iter());
            if let Some(id) = data["id"].as_str().and_then(|i| play.ids.get(&format!("{key}/{i}"))) {
                data["id"] = json!(id);
            }
            Some(e.create_card(&r, s(op, "kind"), &data.to_string()).await?)
        }
        "location" => {
            let (lat, lon) = (op["lat"].as_f64().unwrap_or(37.5665), op["lon"].as_f64().unwrap_or(126.978));
            Some(e.send_location(&r, lat, lon, op["accuracy"].as_f64()).await?)
        }
        "community_admin" => {
            // The admin key goes along (the app sends it; this phone takes it now).
            let who = s(op, "user");
            let user = uid(&if who == "me" { play.me.clone() } else { who.to_string() })?.to_string();
            e.set_community_admin(&r, &user, true).await?;
            let keys = e.community_keys(&r).await.ok_or_else(|| anyhow!("no community key"))?;
            let given = json!({ "community": r.as_str(), "k": keys.k, "a": keys.a });
            let by = uid(&if from == "me" { play.me.clone() } else { from.to_string() })?.to_string();
            if who == "me" {
                me.take_community_key(&by, &given).await?;
            } else {
                phone(people, who).await?.take_community_key(&by, &given).await?;
            }
            None
        }
        // A public address, and "an admin says yes" (들어오기 전 퀴즈,
        // 2026-12-05: someone else's group the person can ask to join).
        "public_link" => {
            e.set_public_link(&r, s(op, "code")).await?;
            None
        }
        "approval" => {
            e.set_link_approval(&r, true).await?;
            None
        }
        "link" => {
            // An open chat: anyone with the link comes straight in.
            e.new_private_link(&r).await?;
            None
        }
        "community_add" => {
            let (chat, _) = Box::pin(room(me, people, play, s(op, "chat"))).await?;
            let e = sender(me, people, from).await?;
            e.add_to_community_with(&r, &chat, op["hidden"].as_bool() == Some(true), false, op["members"].as_u64()).await?;
            None
        }
        "call" => {
            // A call from the past: rang, maybe answered, ended.
            let ago = op["ago"].as_u64().unwrap_or(0);
            let call = e.start_call(&r, op["video"].as_bool() == Some(true)).await?;
            let to = s(op, "to");
            let answered = op["secs"].as_u64().filter(|_| s(op, "state") == "ended");
            if let Some(secs) = answered {
                if to == "me" {
                    me.sync_quiet().await?;
                } else {
                    read_news(people, to).await?;
                }
                let other = sender(me, people, to).await?;
                other.answer_call(&r, &call).await?;
                burumy_mls::set_clock_back(ago.saturating_sub(secs));
            } else {
                burumy_mls::set_clock_back(ago.saturating_sub(30));
            }
            let e = sender(me, people, from).await?;
            e.hangup_call(&r, &call, if s(op, "state") == "declined" { "decline" } else { "end" }).await?;
            None
        }
        other => return Err(anyhow!("unknown step {other}")),
    };
    if let (Some(id), Some(ev)) = (op["id"].as_str(), made) {
        play.ids.insert(format!("{key}/{id}"), ev);
    }
    Ok(cost + 1)
}

/// A story or feed post (sent to many chats at once), not a message to
/// one chat.
fn is_broadcast(c: &Value) -> bool {
    [
        crate::STORY_FIELD,
        crate::STORY_EXTRA_FIELD,
        crate::FEED_FIELD,
        crate::ROOM_STORY_FIELD,
        crate::MEMBER_STORY_FIELD,
    ]
    .iter()
    .any(|f| c.get(*f).is_some())
}

/// The people read what came: say yes to chats the person made with them,
/// and answer the person's own messages (in a group only one answers).
async fn answer(people: &mut People, play: &mut Play) -> Result<()> {
    let users: Vec<String> = people.phones.keys().cloned().collect();
    for u in &users {
        read_news(people, u).await?;
        let e = phone(people, u).await?;
        e.t.with(async |d| {
            for (chat, _) in d.invites() {
                d.accept_invite(&chat).await?;
            }
            Ok(())
        })
        .await?;
    }
    let scripted: std::collections::HashSet<&str> = play.ids.values().map(|v| v.trim_start_matches('$')).collect();
    let news = std::mem::take(&mut people.inbox);
    let mut replies: Vec<(String, String, String)> = vec![];
    for (u, ev) in news {
        let MEvent::Message { chat, id, from, kind, body, state_key: None, .. } = ev else {
            continue;
        };
        if kind != "m.room.message" || burumy_mls::user_of(&from) != play.me || scripted.contains(id.trim_start_matches('$')) {
            continue;
        }
        let e = phone(people, &u).await?;
        let members = e.t.with(async |d| Ok(d.members(&chat)?)).await.unwrap_or_default();
        let _ = e.t.with(async |d| Ok(d.mark_read(&chat, &id).await?)).await;
        // In a group, the first person (by ID) in it answers.
        let mut bots: Vec<&str> = members.iter().map(|m| burumy_mls::user_of(m)).filter(|m| *m != play.me).collect();
        bots.sort();
        if members.len() > 2 && bots.first() != Some(&u.as_str()) {
            continue;
        }
        let c: Value = serde_json::from_slice(&body).unwrap_or_default();
        // My story or feed post reaches every friend's 1:1 chat as a
        // message: not something said to them, so nobody answers it (it
        // made "사진 잘 받았어요 📷" the last line of most chats).
        if is_broadcast(&c) {
            continue;
        }
        let line = match c["msgtype"].as_str() {
            Some("m.image") => "사진 잘 받았어요 📷".to_string(),
            Some("m.video") => "영상 잘 받았어요 🎬".to_string(),
            Some("m.audio") => "음성 잘 들었어요 🎧".to_string(),
            Some("m.file") => "파일 잘 받았어요 📎".to_string(),
            _ => {
                let own = script().people.get(&u).map(|p| p.lines.as_slice()).unwrap_or_default();
                let lines: Vec<&str> = if own.is_empty() {
                    vec!["네, 잘 받았어요 🙂", "좋아요!", "ㅎㅎ 알겠어요", "이따 얘기해요!"]
                } else {
                    own.iter().map(String::as_str).collect()
                };
                let t = play.turns.entry(u.clone()).or_default();
                *t += 1;
                lines[(*t - 1) % lines.len()].to_string()
            }
        };
        replies.push((u, chat, line));
    }
    for (u, chat, line) in replies {
        let e = phone(people, &u).await?;
        e.send_text(&rid(&format!("!{chat}:{LOCAL}"))?, &line).await?;
    }
    Ok(())
}

/// Browser: keep how far the world got, and the server's data.
async fn save(w: &World) {
    save_play(&*w.play.lock().await).await;
    crate::transport::mls::here::save().await;
}

/// Browser: keep how far the world got (when it changed).
async fn save_play(play: &Play) {
    #[cfg(target_arch = "wasm32")]
    {
        let Ok(w) = world().await else { return };
        let s = serde_json::to_string(play).unwrap_or_default();
        if *w.saved.lock().unwrap() != s && crate::transport::mls::web_store_save(SAVE_KEY, s.as_bytes()).await.is_ok() {
            *w.saved.lock().unwrap() = s;
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = play;
}

#[cfg(test)]
mod broadcast_tests {
    use super::is_broadcast;

    #[test]
    fn stories_and_feed_posts_get_no_answer() {
        assert!(is_broadcast(&serde_json::json!({"msgtype": "m.image", crate::STORY_FIELD: {"until": 1}})));
        assert!(is_broadcast(&serde_json::json!({"msgtype": "m.text", crate::FEED_FIELD: true})));
        assert!(!is_broadcast(&serde_json::json!({"msgtype": "m.image", "body": "a.jpg"})));
    }
}

// ------------------------------------------------- QR 새 기기 로그인 (12-04)

/// 미리보기 only: a pretend new phone lying next to mine. It shows a real
/// link QR (made through the server in this page); once my phone scans it
/// and says yes, it really becomes one of my phones (kept in memory only,
/// so a reload forgets it; my phone still lists it until I unlink it).
enum NewPhone {
    Waiting(burumy_mls::LinkRequest),
    Linked(Box<crate::transport::mls::Dev>),
}
static NEW_PHONE: Mutex<Option<NewPhone>> = Mutex::const_new(None);

/// The pretend new phone's QR (a fresh one each call).
pub async fn new_phone_qr() -> Result<String> {
    let ds = crate::transport::mls::here::server_for(LOCAL).await?;
    let r = crate::transport::mls::Dev::link_request_as(&ds, burumy_mls::LinkKind::Phone).await?;
    let qr = r.qr.clone();
    *NEW_PHONE.lock().await = Some(NewPhone::Waiting(r));
    Ok(qr)
}

/// True once my phone's answer reached the pretend new phone.
pub async fn new_phone_finish() -> Result<bool> {
    let mut g = NEW_PHONE.lock().await;
    let Some(NewPhone::Waiting(req)) = g.as_mut() else {
        return Ok(matches!(*g, Some(NewPhone::Linked(_))));
    };
    let ds = crate::transport::mls::here::server_for(LOCAL).await?;
    let db = burumy_mls::Db::in_memory("preview-new-phone")?;
    match crate::transport::mls::Dev::finish_link(req, ds, db).await? {
        Ok(d) => {
            *g = Some(NewPhone::Linked(Box::new(d)));
            Ok(true)
        }
        Err(_) => Ok(false),
    }
}
