// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! [`Transport`] on our own server + MLS (mls/core, RFC 9420 via OpenMLS).
//!
//! Built only with the `mls` feature; `transport::Active` stays Matrix until
//! the switch (`mls-active`, later). Ids keep the shapes the app knows:
//! room "!<chat hex>:<server>", user "@<name>:<server>", event "$<id>".
//! What MLS does differently (see docs/TRANSPORT.md "Optional for MLS" and
//! mls/docs/DESIGN.md):
//! - invitations: someone else putting me in a chat makes it "invited"
//!   (my phone stays quiet there); `join` says yes, `leave` says no. Chats I
//!   asked for, my own phones' and ones after recovery need no yes;
//! - log-in on a second device is by QR link from my phone, not password;
//! - public addresses, search and asking to join live in addr.rs (an admin's
//!   phone lets people in on its next sync); password change waits for the
//!   v2 login server and returns an error the app shows as "not available";
//! - QR log-in on a computer needs the app to show the new device's link
//!   request (core `link_request`) instead of a login-service code: the
//!   identity key must go phone to computer sealed, never through a server;
//! - profile photos and room photos are encrypted files; their "address" is
//!   an `mls-media:` link that carries the key.
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use base64::Engine as _;
use burumy_mls::{Db, Device, Event as MEvent, Levels as MLevels, MediaRef as MMedia, StoredMsg};
use serde_json::{Value, json};
use tokio::sync::Mutex;

use super::*;

#[cfg(test)]
mod tests;
#[cfg(target_arch = "wasm32")]
mod web_store;
#[cfg(all(target_arch = "wasm32", feature = "mls-local"))]
pub(crate) use web_store::{load as web_store_load, save as web_store_save};

pub(crate) type Dev = Device<here::Server>;
mod addr;
mod keep;
mod chan;
pub mod here;
mod seen;

const DB_FILE: &str = "burumy-mls.db";
const DIRECT: &str = "burumy.direct";
const BANNED: &str = "burumy.ban";
const BLOCKED: &str = "burumy.blocked";
const MEDIA_PREFIX: &str = "mls-media:";

#[derive(Clone)]
pub struct MlsTransport(Arc<Inner>);

struct Inner {
    server: String,
    host: String,
    path: PathBuf,
    pass: String,
    dev: Mutex<Option<Dev>>,
    snap: RwLock<Snap>,
    typing: std::sync::Mutex<BTreeMap<RoomId, BTreeSet<UserId>>>,
    /// New device waiting for my phone to answer its QR.
    link: Mutex<Option<burumy_mls::LinkRequest>>,
    /// Last time this phone noted itself as used (seen.rs).
    seen_at: std::sync::Mutex<u64>,
    /// 저장 공간 rules for the files kept on this phone (keep.rs).
    keep: std::sync::Mutex<keep::KeepRules>,
    /// Browser: database changes already saved to IndexedDB.
    #[cfg(target_arch = "wasm32")]
    saved: std::sync::Mutex<u64>,
}

/// What the sync (non-async) methods answer from.
#[derive(Default, Clone)]
struct Snap {
    user: Option<String>,
    device: Option<String>,
    rooms: BTreeMap<RoomId, RoomInfo>,
    recovery: bool,
    /// Channels I run: feed hex -> admins' chat hex (chan.rs).
    chan_admin: BTreeMap<String, String>,
    /// Every channel I follow or run (feed hex).
    chan_follow: BTreeSet<String>,
    /// Channels an admin asked me to follow: feed hex -> who asked.
    chan_invited: BTreeMap<String, String>,
}

fn host_of(server: &str) -> String {
    let s = server.split("://").nth(1).unwrap_or(server);
    s.split(['/', ':']).next().unwrap_or(s).to_string()
}

fn random_name() -> String {
    use rand::Rng;
    let n: u32 = rand::thread_rng().r#gen();
    format!("d{n:08x}")
}

fn content_of(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap_or_else(|_| json!({ "b64": base64::engine::general_purpose::STANDARD.encode(body) }))
}

fn unhex(h: &str) -> Vec<u8> {
    (0..h.len() / 2).filter_map(|i| u8::from_str_radix(h.get(2 * i..2 * i + 2)?, 16).ok()).collect()
}

/// How this phone reaches our server. Step 11: with the build settings
/// BURUMY_RELAY_URL and BURUMY_OHTTP_KEYS (hex, from `burumy-ds
/// ohttp-keygen`), every call goes sealed through the relay, so our server
/// never sees the phone's network address. A broken setting stops the app
/// from connecting rather than quietly going direct.
fn ds_for(server: &str) -> Result<burumy_mls::HttpDs> {
    match (option_env!("BURUMY_RELAY_URL"), option_env!("BURUMY_OHTTP_KEYS")) {
        (Some(relay), Some(keys)) if !relay.is_empty() => {
            burumy_mls::HttpDs::with_relay(server, relay, &unhex(keys)).map_err(|_| anyhow!("BURUMY_OHTTP_KEYS is not a key config"))
        }
        _ => Ok(burumy_mls::HttpDs::new(server)),
    }
}

/// Per-run settings of a freshly opened phone. Time blur (step 11) stays on
/// in the app; the engine's own tests turn it off so they needn't wait
/// (the MLS server tests check the blur itself).
fn tune(d: &mut Dev, server: &str) {
    // The test world inside a page has nobody to hide timing from.
    #[cfg(feature = "mls-local")]
    let here = server == here::LOCAL;
    #[cfg(not(feature = "mls-local"))]
    let here = server.is_empty();
    d.set_send_spread(if cfg!(test) || here { 0 } else { burumy_mls::SPREAD_MS });
    d.set_trust_sender_clock(here);
    // My mailbox changes by itself every 7-14 days (12-03: built in step
    // 11 but never called), so the server can't tie months of letters to
    // one phone. Off in the engine's own tests.
    d.set_auto_rotate(if cfg!(test) { 0 } else { 7 });
}

fn media_link(r: &MMedia) -> Result<String> {
    Ok(format!("{MEDIA_PREFIX}{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(serde_json::to_vec(r)?)))
}
fn media_from_link(s: &str) -> Option<MMedia> {
    let b = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(s.strip_prefix(MEDIA_PREFIX)?).ok()?;
    serde_json::from_slice(&b).ok()
}

impl MlsTransport {
    fn rid(&self, hex: &str) -> RoomId {
        RoomId::from_trusted(&format!("!{hex}:{}", self.0.host))
    }
    /// The chat behind a room id. A channel I run stands for its admins'
    /// chat (chan.rs); a channel I only follow has no chat (its feed hex).
    fn hex(&self, r: &RoomId) -> Result<String> {
        let s = r.as_str().strip_prefix('!').ok_or_else(|| anyhow!("bad room id"))?;
        let h = s.split_once(':').map(|(h, _)| h).unwrap_or(s);
        Ok(self.0.snap.read().unwrap().chan_admin.get(h).cloned().unwrap_or_else(|| h.to_string()))
    }
    /// Room id of a chat (a channel's admins' chat shows as the channel).
    fn rid_of(&self, d: &Dev, hex: &str) -> RoomId {
        self.rid(&d.channel_of_chat(hex).unwrap_or_else(|| hex.to_string()))
    }
    fn uid(&self, user: &str) -> UserId {
        UserId::from_trusted(&format!("@{user}:{}", self.0.host))
    }
    fn name(u: &UserId) -> String {
        u.localpart().to_string()
    }

    /// Fields of a member line that my own look (burumy.look) carries.
    const LOOK_FIELDS: [&'static str; 4] = ["displayname", "app.burumy.color", "app.burumy.tag", "app.burumy.photo"];
    /// Puts that person's look for this chat into their member line.
    fn with_look(&self, d: &Dev, hex: &str, v: &mut Value) {
        if v["content"]["membership"] != "join" {
            return;
        }
        let Some(user) = v["state_key"].as_str().and_then(|k| UserId::parse(k).ok()).map(|u| Self::name(&u)) else { return };
        let Some(look) = d.state(hex, burumy_mls::room::LOOK, &user).ok().flatten().filter(|m| !m.redacted) else { return };
        let look = content_of(&look.body);
        for f in Self::LOOK_FIELDS {
            // Words, or the photo's place and key (an object).
            match look.get(f).filter(|x| x.as_str().is_some_and(|t| !t.is_empty()) || x.is_object()) {
                Some(x) => v["content"][f] = x.clone(),
                None => {
                    if let Some(o) = v["content"].as_object_mut() {
                        o.remove(f);
                    }
                }
            }
        }
    }

    /// 차단 (block): people I blocked, by full user id. On Matrix our
    /// server stops their messages (ignored users); here my phones do.
    fn blocked_in(d: &Dev) -> BTreeSet<String> {
        d.my_data(BLOCKED)
            .and_then(|b| serde_json::from_slice::<Vec<String>>(&b).ok())
            .map(|v| v.into_iter().collect())
            .unwrap_or_default()
    }
    /// A message from someone I blocked (state, such as their join or
    /// leave line, still shows, as on Matrix).
    fn from_blocked(&self, blocked: &BTreeSet<String>, m: &StoredMsg) -> bool {
        m.state_key.is_none() && !blocked.is_empty() && blocked.contains(self.uid(burumy_mls::user_of(&m.from)).as_str())
    }

    /// 반응 없음 (tip 450): since when the admins switched reactions off in
    /// this chat (None = allowed). On Matrix our server refused new
    /// ones; here every phone drops the reactions sent after that.
    /// The switch's place in this phone's history (later = after it).
    fn reactions_off_since(d: &Dev, hex: &str) -> Option<i64> {
        let m = d.state(hex, crate::ROOM_CONFIG, "").ok().flatten().filter(|m| !m.redacted)?;
        if content_of(&m.body)["reactions"] != "none" {
            return None;
        }
        Some(d.message(hex, &m.id).ok().flatten().map_or(0, |x| x.n))
    }

    /// Not shown: from someone I blocked, or a reaction after reactions
    /// were switched off.
    fn dropped(&self, blocked: &BTreeSet<String>, off: Option<i64>, m: &StoredMsg) -> bool {
        self.from_blocked(blocked, m) || (m.kind == "m.reaction" && off.is_some_and(|n| m.n > n))
    }

    /// A stored message as the engine's Event.
    fn event(&self, hex: &str, m: &StoredMsg) -> Event {
        let (user, device) = m.from.split_once('/').unwrap_or((m.from.as_str(), ""));
        let mut j = json!({
            "event_id": format!("${}", m.id),
            "sender": self.uid(user).to_string(),
            "origin_server_ts": m.ts * 1000,
            "type": m.kind,
            "content": if m.redacted { json!({}) } else { content_of(&m.body) },
            "unsigned": if m.redacted { json!({ "redacted_because": {} }) } else { json!({}) },
        });
        if let Some(k) = &m.state_key {
            // Member lines are keyed by user name inside the engine of MLS;
            // the app knows them by full user id.
            let k = if m.kind == kinds::MEMBER { self.uid(k).to_string() } else { k.clone() };
            j["state_key"] = json!(k);
        }
        Event::from_json(self.rid(hex).as_str(), j, true, false, (!device.is_empty()).then(|| device.to_string()))
    }

    fn state_json(&self, hex: &str, m: &StoredMsg) -> Value {
        self.event(hex, m).json
    }

    pub(crate) async fn with<R>(&self, f: impl AsyncFnOnce(&mut Dev) -> Result<R>) -> Result<R> {
        let mut g = self.0.dev.lock().await;
        let d = g.as_mut().ok_or_else(|| anyhow!("not logged in"))?;
        let r = f(d).await;
        self.refresh(d);
        self.persist(d).await;
        r
    }

    /// The saved phone database, if there is one.
    async fn saved_db(&self) -> Result<Option<Db>> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !self.0.path.exists() {
                return Ok(None);
            }
            Ok(Some(Db::open(&self.0.path, &self.0.pass)?))
        }
        #[cfg(target_arch = "wasm32")]
        {
            match web_store::load(&self.0.path.to_string_lossy()).await? {
                Some(b) => Ok(Some(Db::import(&b, &self.0.pass)?)),
                None => Ok(None),
            }
        }
    }
    fn new_db(&self) -> Result<Db> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            Ok(Db::open(&self.0.path, &self.0.pass)?)
        }
        #[cfg(target_arch = "wasm32")]
        {
            Ok(Db::in_memory(&self.0.pass)?)
        }
    }
    /// Browser: save the (sealed) database to IndexedDB when it changed.
    /// Phones and computers write their file directly, nothing to do.
    async fn persist(&self, d: &Dev) {
        #[cfg(target_arch = "wasm32")]
        {
            let n = d.db_changes();
            if *self.0.saved.lock().unwrap() == n {
                return;
            }
            match d.db_export() {
                Ok(b) if web_store::save(&self.0.path.to_string_lossy(), &b).await.is_ok() => *self.0.saved.lock().unwrap() = n,
                _ => {}
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = d;
    }

    /// Rebuild what the sync methods answer from.
    fn refresh(&self, d: &Dev) {
        let mut rooms = BTreeMap::new();
        let mut chan_admin = BTreeMap::new();
        for hex in d.chats() {
            let info = self.info_of(d, &hex);
            match d.channel_of_chat(&hex) {
                Some(feed) => {
                    rooms.insert(self.rid(&feed), info);
                    chan_admin.insert(feed, hex);
                }
                None => {
                    rooms.insert(self.rid(&hex), info);
                }
            }
        }
        let chan_follow: BTreeSet<String> = d.following().into_iter().collect();
        for feed in &chan_follow {
            if !chan_admin.contains_key(feed) {
                // Asked, not let in yet: waiting (like a knock).
                let info = if d.channel_let_in(feed) { Self::follower_info(d, feed) } else { Self::asked_info() };
                rooms.insert(self.rid(feed), info);
            }
        }
        let mut chan_invited = BTreeMap::new();
        for inv in d.channel_invites() {
            rooms.entry(self.rid(&inv.channel)).or_insert_with(|| RoomInfo {
                name: Some(inv.name.clone()),
                membership: Some(Membership::Invited),
                join_rule: Some("public".into()),
                ..Default::default()
            });
            chan_invited.insert(inv.channel, inv.from);
        }
        // Put in by someone else: an invitation until I say yes.
        for (hex, _) in d.invites() {
            if let Some(i) = rooms.get_mut(&self.rid_of(d, &hex)) {
                i.membership = Some(Membership::Invited);
            }
        }
        // Chats I asked to join through a link: "knocked" until I'm in.
        for hex in d.asked() {
            rooms.entry(self.rid(&hex)).or_insert_with(Self::asked_info);
        }
        let mut s = self.0.snap.write().unwrap();
        s.user = Some(d.user.clone());
        s.device = Some(d.device.clone());
        s.rooms = rooms;
        s.recovery = d.has_recovery();
        s.chan_admin = chan_admin;
        s.chan_follow = chan_follow;
        s.chan_invited = chan_invited;
    }

    fn st(d: &Dev, hex: &str, kind: &str, key: &str) -> Option<Value> {
        d.state(hex, kind, key).ok().flatten().filter(|m| !m.redacted).map(|m| content_of(&m.body))
    }

    fn info_of(&self, d: &Dev, hex: &str) -> RoomInfo {
        let users: BTreeSet<String> = d.members(hex).unwrap_or_default().iter().map(|m| burumy_mls::user_of(m).to_string()).collect();
        let direct: Vec<UserId> = Self::st(d, hex, DIRECT, "")
            .and_then(|v| v["users"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|u| u.as_str())
            .filter(|u| *u != d.user)
            .map(|u| self.uid(u))
            .collect();
        let pinned = Self::st(d, hex, kinds::PINNED, "")
            .and_then(|v| v["pinned"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|e| e.as_str().map(EventId::from_trusted))
            .collect();
        RoomInfo {
            name: Self::st(d, hex, kinds::NAME, "").and_then(|v| v["name"].as_str().map(str::to_string)),
            topic: Self::st(d, hex, kinds::TOPIC, "").and_then(|v| v["topic"].as_str().map(str::to_string)),
            avatar_url: Self::st(d, hex, kinds::AVATAR, "").and_then(|v| v["url"].as_str().map(str::to_string)),
            direct_targets: direct,
            creators: d.creator(hex).ok().filter(|c| !c.is_empty()).map(|c| vec![self.uid(&c)]).unwrap_or_default(),
            joined_count: users.len() as u64,
            invited_count: 0,
            membership: Some(Membership::Joined),
            join_rule: Some(Self::st(d, hex, kinds::JOIN_RULE, "").and_then(|v| v["join_rule"].as_str().map(str::to_string)).unwrap_or("invite".into())),
            unread: 0,
            pinned,
        }
    }

    fn levels_out(&self, l: &MLevels, creator: &str) -> Levels {
        let mut out = Levels {
            owners: if creator.is_empty() { vec![] } else { vec![self.uid(creator).to_string()] },
            users: l.users.iter().map(|(u, v)| (self.uid(u).to_string(), *v)).collect(),
            users_default: l.users_default,
            events: l.events.clone(),
            events_default: l.events_default,
            state_default: l.state_default,
            invite: l.invite,
            kick: l.kick,
            ban: l.kick,
            redact: l.redact,
            other: BTreeMap::new(),
        };
        // The engine below MLS treats the maker as 100 unless levels say otherwise.
        out.owners.retain(|o| !out.users.contains_key(o) || out.users[o] >= 100);
        out
    }
    fn levels_in(l: &Levels) -> MLevels {
        MLevels {
            users: l.users.iter().filter_map(|(u, v)| UserId::parse(u).ok().map(|u| (Self::name(&u), *v))).collect(),
            users_default: l.users_default,
            events: l.events.clone(),
            events_default: l.events_default,
            state_default: l.state_default,
            redact: l.redact,
            kick: l.kick.max(l.ban),
            invite: l.invite,
        }
    }

    async fn profile_json(&self, user: &str) -> Result<Value> {
        let p = self.with(async |d| Ok(d.profile(user).await?)).await?;
        Ok(p.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| json!({})))
    }
    async fn edit_profile(&self, f: impl FnOnce(&mut Value)) -> Result<()> {
        let me = self.user_id().ok_or_else(|| anyhow!("not logged in"))?;
        let mut p = self.profile_json(me.localpart()).await?;
        if !p.is_object() {
            p = json!({});
        }
        f(&mut p);
        let b = serde_json::to_vec(&p)?;
        self.with(async |d| Ok(d.set_profile(&b).await?)).await
    }

    /// My ID without the server part ("alice").
    async fn my_name(&self) -> Result<String> {
        let g = self.0.dev.lock().await;
        let d = g.as_ref().ok_or_else(|| anyhow!("not logged in"))?;
        Ok(burumy_mls::user_of(&d.identity()).to_string())
    }

}

impl Transport for MlsTransport {
    // ----- 1. Opening, account, login ------------------------------------
    async fn open(server: &str, data_dir: &Path, store_passphrase: &str) -> Result<Self> {
        // In the browser the "file" is SQLite's own browser storage.
        #[cfg(not(target_arch = "wasm32"))]
        std::fs::create_dir_all(data_dir)?;
        let path = data_dir.join(DB_FILE);
        let t = MlsTransport(Arc::new(Inner {
            server: server.trim_end_matches('/').to_string(),
            host: host_of(server),
            path: path.clone(),
            pass: store_passphrase.to_string(),
            dev: Mutex::new(None),
            snap: RwLock::new(Snap::default()),
            typing: std::sync::Mutex::new(BTreeMap::new()),
            link: Mutex::new(None),
            seen_at: std::sync::Mutex::new(0),
            keep: std::sync::Mutex::new(keep::KeepRules::default()),
            #[cfg(target_arch = "wasm32")]
            saved: std::sync::Mutex::new(0),
        }));
        if let Some(db) = t.saved_db().await?
            && let Some(mut d) = Device::open(here::server_for(&t.0.server).await?, db)?
        {
            tune(&mut d, &t.0.server);
            t.refresh(&d);
            #[cfg(target_arch = "wasm32")]
            {
                *t.0.saved.lock().unwrap() = d.db_changes();
            }
            *t.0.dev.lock().await = Some(d);
        }
        Ok(t)
    }
    async fn register(&self, username: &str, password: &str, _token: Option<&str>) -> Result<()> {
        // This phone's own keys are made here; the password seals the copy
        // a new phone logs in with (login.rs; the server never sees it).
        let mut g = self.0.dev.lock().await;
        if g.is_some() {
            bail!("already signed in on this device");
        }
        let mut d = Device::create(username, &random_name(), here::server_for(&self.0.server).await?, self.new_db()?).await?;
        tune(&mut d, &self.0.server);
        if !password.is_empty() {
            // Best effort: a server without log-in still signs up.
            let rk = burumy_mls::login::login_key(username, password)?;
            // (Errors here are not shown: log-in falls back to the QR.)
            let _ = d.set_login_key(0, Some(rk)).await;
        }
        self.refresh(&d);
        self.persist(&d).await;
        *g = Some(d);
        Ok(())
    }
    async fn login(&self, username: &str, password: &str, _device_name: &str) -> Result<()> {
        let mut g = self.0.dev.lock().await;
        if g.is_some() {
            bail!("already signed in on this device");
        }
        let user = username.trim().trim_start_matches('@').split(':').next().unwrap_or_default().to_lowercase();
        let rk = burumy_mls::login::login_key(&user, password)?;
        let (mut d, kind) = match Device::login(&user, &rk, &random_name(), here::server_for(&self.0.server).await?, self.new_db()?).await {
            Ok(x) => x,
            Err(burumy_mls::Error::WrongPassword(left)) => bail!("wrong password ({left} tries left)"),
            Err(burumy_mls::Error::Ds(e)) if e.code == 423 => bail!("password log-in locked"),
            Err(burumy_mls::Error::Ds(e)) if e.code == 404 => bail!("no password log-in for this account (QR link)"),
            Err(e) => return Err(e.into()),
        };
        let _ = kind;
        tune(&mut d, &self.0.server);
        self.refresh(&d);
        self.persist(&d).await;
        *g = Some(d);
        Ok(())
    }
    async fn set_login_password(&self, kind: u8, password: Option<&str>) -> Result<()> {
        let user = self.my_name().await?;
        let rk = match password {
            Some(p) => Some(burumy_mls::login::login_key(&user, p)?),
            None => None,
        };
        self.with(async |d| Ok(d.set_login_key(kind, rk.clone()).await?)).await
    }
    async fn set_login_skip(&self, kind: u8, skip: &[RoomId]) -> Result<()> {
        let skip: Vec<String> = skip.iter().filter_map(|r| self.hex(r).ok()).collect();
        self.with(async |d| Ok(d.set_login_skip(kind, skip.clone())?)).await
    }
    async fn login_password_is(&self, password: &str) -> Option<bool> {
        let user = self.my_name().await.ok()?;
        let rk = burumy_mls::login::login_key(&user, password).ok()?;
        let g = self.0.dev.lock().await;
        let d = g.as_ref()?;
        if !d.has_login() {
            return None;
        }
        Some(d.login_key_is(0, &rk))
    }
    async fn login_token(&self, _token: &str, _device_name: &str) -> Result<()> {
        bail!("QR log-in for MLS goes through link_request / link_finish")
    }
    async fn name_check(&self, id: &str) -> Result<String> {
        use burumy_mls::DsApi;
        let r = here::server_for(&self.0.server).await?.name_check(burumy_mls_proto::NameCheck { id: id.to_string() }).await?;
        Ok(match (r.why.as_str(), r.claim.as_str()) {
            ("reserved", "owner" | "sale") => format!("reserved_{}", r.claim),
            (w, _) => w.to_string(),
        })
    }
    async fn link_request(&self) -> Result<String> {
        if self.0.dev.lock().await.is_some() {
            bail!("already signed in on this device");
        }
        // A phone app says "phone"; a PC app or a browser says "PC", so my
        // phone names it pc… and 'PC에서 숨기기' covers it.
        let kind = if cfg!(any(target_os = "ios", target_os = "android")) { burumy_mls::LinkKind::Phone } else { burumy_mls::LinkKind::Pc };
        let r = Dev::link_request_as(&here::server_for(&self.0.server).await?, kind).await?;
        let qr = r.qr.clone();
        *self.0.link.lock().await = Some(r);
        Ok(qr)
    }
    async fn link_finish(&self) -> Result<bool> {
        let mut g = self.0.dev.lock().await;
        if g.is_some() {
            return Ok(true);
        }
        let mut l = self.0.link.lock().await;
        let Some(req) = l.as_mut() else { bail!("no QR shown") };
        let Ok(mut d) = Dev::finish_link(req, here::server_for(&self.0.server).await?, self.new_db()?).await? else {
            return Ok(false);
        };
        *l = None;
        tune(&mut d, &self.0.server);
        self.refresh(&d);
        self.persist(&d).await;
        *g = Some(d);
        Ok(true)
    }
    async fn link_send(&self, qr: &str, device_name: &str) -> Result<()> {
        self.with(async |d| Ok(d.send_link(qr, device_name).await?)).await
    }
    async fn pc_hidden(&self) -> Result<Vec<RoomId>> {
        let ids = self.with(async |d| Ok(d.pc_hidden())).await?;
        let g = self.0.dev.lock().await;
        Ok(ids.iter().map(|c| g.as_ref().map(|d| self.rid_of(d, c)).unwrap_or_else(|| self.rid(c))).collect())
    }
    async fn set_pc_hidden(&self, room: &RoomId, on: bool) -> Result<()> {
        let id = self.hex(room)?;
        self.with(async |d| Ok(d.set_pc_hidden(&id, on).await?)).await
    }
    async fn lock_my_pcs(&self) -> Result<()> {
        self.with(async |d| Ok(d.lock_my_pcs().await?)).await
    }
    async fn my_pcs(&self) -> Result<Vec<String>> {
        self.with(async |d| Ok(d.my_pcs())).await
    }
    async fn link_send_skipping(&self, qr: &str, device_name: &str, skip: &[RoomId]) -> Result<()> {
        let skip: Vec<String> = skip.iter().filter_map(|r| self.hex(r).ok()).collect();
        self.with(async |d| Ok(d.send_link_skipping(qr, device_name, skip.clone()).await?)).await
    }
    async fn prepare_keys(&self, _password: &str) -> Result<()> {
        Ok(())
    }
    fn session_json(&self) -> Result<String> {
        let s = self.0.snap.read().unwrap();
        Ok(json!({ "user": s.user, "device": s.device, "mls": true }).to_string())
    }
    async fn restore(&self, _session_json: &str) -> Result<()> {
        let mut g = self.0.dev.lock().await;
        if g.is_none() {
            let db = self.saved_db().await?.ok_or_else(|| anyhow!("no saved device"))?;
            let mut d = Device::open(here::server_for(&self.0.server).await?, db)?.ok_or_else(|| anyhow!("no saved device"))?;
            tune(&mut d, &self.0.server);
            // A PC follows my phone's orders (chats kept off it, lock,
            // unlink) before it shows anything. Offline: next sync.
            let _ = d.pc_presync().await;
            self.refresh(&d);
            *g = Some(d);
        }
        Ok(())
    }
    fn is_logged_in(&self) -> bool {
        self.0.snap.read().unwrap().user.is_some()
    }
    fn user_id(&self) -> Option<UserId> {
        self.0.snap.read().unwrap().user.as_deref().map(|u| self.uid(u))
    }
    fn device_id(&self) -> Option<DeviceId> {
        self.0.snap.read().unwrap().device.clone()
    }
    async fn identity_token(&self) -> Result<String> {
        // Signed with my identity key; the services check it at our
        // server's /_matrix/federation/v1/openid/userinfo (same shape).
        self.with(async |d| Ok(d.identity_token().await?)).await
    }
    async fn standing(&self, appeal: Option<String>) -> Result<Option<AccountStanding>> {
        let s = self
            .with(async |d| Ok(match &appeal { Some(t) => d.appeal(t).await?, None => d.standing().await? }))
            .await?;
        Ok(Some(AccountStanding { paused: s.paused, until: s.until, why: s.why, appeal: s.appeal, answer: s.answer, appeal_after: s.appeal_after }))
    }
    async fn notice(&self) -> Result<Option<ServiceNotice>> {
        let n = self.with(async |d| Ok(d.notice().await?)).await?;
        Ok((!n.text.is_empty()).then_some(ServiceNotice { text: n.text, kind: n.kind, until: n.until }))
    }
    async fn call_ticket(&self) -> Result<Option<String>> {
        use base64::Engine as _;
        let e = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let t = self.with(async |d| Ok(d.take_call_ticket().await)).await?;
        Ok(t.map(|(t, o)| format!("ct1.{}.{}", e.encode(t), e.encode(o))))
    }

    // ----- 2. Live updates -------------------------------------------------
    async fn next_batch(&self, timeout_ms: u64) -> Result<Batch> {
        // Phones and computers wait here for news; the browser asks once
        // (the web app already polls on its own timer).
        #[cfg(not(target_arch = "wasm32"))]
        let evs = {
            let start = Instant::now();
            loop {
                let evs = self.with(async |d| Ok(d.sync().await?)).await?;
                let left = Duration::from_millis(timeout_ms).saturating_sub(start.elapsed());
                if !evs.is_empty() || left.is_zero() {
                    break evs;
                }
                tokio::time::sleep(left.min(Duration::from_millis(1000))).await;
            }
        };
        #[cfg(target_arch = "wasm32")]
        let evs = {
            let _ = timeout_ms;
            self.with(async |d| Ok(d.sync().await?)).await?
        };
        self.after_sync_seen().await;
        let mut b = Batch::default();
        let mut typing_changed = BTreeSet::new();
        let mut close_ordered = false;
        let g = self.0.dev.lock().await;
        for e in evs {
            match e {
                MEvent::Message { chat, id, .. } => {
                    let Some(d) = g.as_ref() else { continue };
                    let room = self.rid_of(d, &chat);
                    // A channel's timeline is its feed: the admins' chat
                    // only tells that its settings may have changed.
                    if d.channel_of_chat(&chat).is_some() {
                        b.rooms.entry(room).or_default();
                        continue;
                    }
                    if let Some(m) = d.message(&chat, &id).ok().flatten() {
                        if self.dropped(&Self::blocked_in(d), Self::reactions_off_since(d, &chat), &m) {
                            continue;
                        }
                        b.rooms.entry(room).or_default().push(self.event(&chat, &m));
                    }
                }
                MEvent::Joined { chat } | MEvent::MembersChanged { chat } | MEvent::HistoryArrived { chat, .. } => {
                    let room = g.as_ref().map(|d| self.rid_of(d, &chat)).unwrap_or_else(|| self.rid(&chat));
                    b.rooms.entry(room).or_default();
                }
                MEvent::Removed { chat } => b.left.push(g.as_ref().map(|d| self.rid_of(d, &chat)).unwrap_or_else(|| self.rid(&chat))),
                MEvent::ChannelInvited { channel } => {
                    b.invited.entry(self.rid(&channel)).or_default();
                }
                MEvent::ChannelPost { channel, seq, id, from, ts, kind, body } => {
                    let room = self.rid(&channel);
                    let e = b.rooms.entry(room).or_default();
                    if !kind.starts_with(burumy_mls::channel::STATE_POST) {
                        let p = burumy_mls::channel::ChannelPostRow { seq, id, from, ts, kind, body, redacted: false };
                        e.push(self.post_event(&channel, &p));
                    }
                }
                MEvent::Typing { chat, from, on } => {
                    let room = self.rid(&chat);
                    let user = self.uid(burumy_mls::user_of(&from));
                    let mut t = self.0.typing.lock().unwrap();
                    let set = t.entry(room.clone()).or_default();
                    if on {
                        set.insert(user);
                    } else {
                        set.remove(&user);
                    }
                    typing_changed.insert(room);
                }
                MEvent::ToDevice { from, kind, body, .. } => {
                    let (user, device) = from.split_once('/').unwrap_or((from.as_str(), ""));
                    let sender = self.uid(user);
                    let content = content_of(&body);
                    b.to_device.push(DeviceMessage {
                        json: json!({ "sender": sender.to_string(), "type": kind, "content": content }),
                        sender,
                        sender_device: Some(device.to_string()),
                        kind,
                        content,
                        encrypted: true,
                    });
                }
                // Redactions also come as their own m.room.redaction message.
                MEvent::Redacted { .. }
                | MEvent::ReadMark { .. }
                | MEvent::MyDataChanged { .. }
                | MEvent::IdentityChanged { .. }
                | MEvent::IdentityProblem { .. }
                | MEvent::JoinRefused { .. }
                | MEvent::RuleBroken { .. } => {}
                MEvent::PhoneJoined { device, kind } => b.phones_joined.push((device, kind)),
                MEvent::CloseOrdered => close_ordered = true,
                MEvent::LockNow => b.lock_now = true,
                MEvent::Unlinked => b.unlinked = true,
            }
        }
        {
            let t = self.0.typing.lock().unwrap();
            for room in typing_changed {
                b.typing.insert(room.clone(), t.get(&room).map(|s| s.iter().cloned().collect()).unwrap_or_default());
            }
        }
        drop(g);
        if close_ordered {
            // My account password was typed at a log-in screen (Eric 12-04
            // "틀린 척하고 조용히 닫기"): close quietly like the app lock's
            // account password, then this device signs out. The in-page
            // test world uses the short timer.
            let fast = self.0.server == "local";
            if self.quiet_close(fast).await.is_ok() {
                b.unlinked = true;
            }
        }
        Ok(b)
    }

    // ----- 3. Rooms (local reads) ------------------------------------------
    fn rooms(&self, membership: Membership) -> Vec<RoomId> {
        self.0.snap.read().unwrap().rooms.iter().filter(|(_, i)| i.membership == Some(membership)).map(|(r, _)| r.clone()).collect()
    }
    fn has_room(&self, room: &RoomId) -> bool {
        self.0.snap.read().unwrap().rooms.contains_key(room)
    }
    fn room_info(&self, room: &RoomId) -> Option<RoomInfo> {
        self.0.snap.read().unwrap().rooms.get(room).cloned()
    }
    async fn room_display_name(&self, room: &RoomId) -> Option<String> {
        let info = self.room_info(room)?;
        if info.name.is_some() {
            return info.name;
        }
        let hex = self.hex(room).ok()?;
        let me = self.user_id()?;
        // The others' own names (their sealed profiles), else their ids.
        let others: Vec<String> = self
            .with(async |d| {
                let users: BTreeSet<String> = d.members(&hex)?.iter().map(|m| burumy_mls::user_of(m).to_string()).filter(|u| *u != me.localpart()).collect();
                let mut out = vec![];
                for u in users {
                    let p = d.profile(&u).await.ok().flatten().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
                    out.push(p.and_then(|v| v["name"].as_str().map(str::to_string)).unwrap_or(u));
                }
                Ok(out)
            })
            .await
            .ok()?;
        Some(others.join(", "))
    }
    async fn inviter(&self, room: &RoomId) -> Option<UserId> {
        let hex = self.hex(room).ok()?;
        if let Some(from) = self.0.snap.read().unwrap().chan_invited.get(&hex) {
            return Some(self.uid(from));
        }
        let who = self.with(async |d| Ok(d.invites())).await.ok()?.into_iter().find(|(c, _)| *c == hex)?.1;
        Some(self.uid(&who))
    }
    async fn is_direct(&self, room: &RoomId) -> Result<bool> {
        Ok(self.room_info(room).is_some_and(|i| !i.direct_targets.is_empty()))
    }
    async fn is_encrypted(&self, _room: &RoomId) -> Result<bool> {
        Ok(true)
    }
    async fn members(&self, room: &RoomId, which: &[Membership]) -> Result<Vec<MemberInfo>> {
        // Followers see nobody (not even the admins' list).
        if let Some(feed) = self.feed_of(room)
            && self.chan_admin_chat(&feed).is_none()
        {
            return Ok(vec![]);
        }
        let hex = self.hex(room)?;
        let mut knocked = if which.contains(&Membership::Knocked) { self.knocked(&hex).await? } else { vec![] };
        // 차단한 사람 (Matrix: banned members): kept as BANNED state here.
        if which.contains(&Membership::Banned) {
            let banned = self
                .with(async |d| {
                    Ok(d.state_all(&hex)?
                        .into_iter()
                        .filter(|m| m.kind == BANNED && !m.redacted && content_of(&m.body)["banned"] == true)
                        .filter_map(|m| m.state_key.map(|k| (k, m.ts)))
                        .collect::<Vec<_>>())
                })
                .await?;
            knocked.extend(banned.into_iter().map(|(u, ts)| MemberInfo {
                user: self.uid(&u),
                display_name: None,
                avatar_url: None,
                membership: Membership::Banned,
                level: 0,
                since: ts * 1000,
                reason: None,
            }));
        }
        if !which.contains(&Membership::Joined) {
            return Ok(knocked);
        }
        let (users, levels, creator) = self
            .with(async |d| {
                let users: BTreeSet<String> = d.members(&hex)?.iter().map(|m| burumy_mls::user_of(m).to_string()).collect();
                // Names and photos from each person's own (sealed) profile;
                // since when from their join line in this chat.
                let mut named = BTreeMap::new();
                for u in users {
                    let p = d.profile(&u).await.ok().flatten().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
                    // The maker has no join line: since the chat began.
                    let since = d
                        .state(&hex, kinds::MEMBER, &u)
                        .ok()
                        .flatten()
                        .or_else(|| d.state(&hex, kinds::CREATE, "").ok().flatten().filter(|_| d.creator(&hex).is_ok_and(|c| c == u)))
                        .map(|m| m.ts * 1000)
                        .unwrap_or(0);
                    // My name in this chat only (burumy.look) wins over my profile name.
                    let look = d.state(&hex, burumy_mls::room::LOOK, &u).ok().flatten().filter(|m| !m.redacted);
                    let name = look
                        .and_then(|m| content_of(&m.body)["displayname"].as_str().filter(|x| !x.is_empty()).map(str::to_string))
                        .or_else(|| p.as_ref().and_then(|v| v["name"].as_str().map(str::to_string)));
                    let photo = p.as_ref().and_then(|v| v["avatar_url"].as_str().map(str::to_string));
                    named.insert(u, (name, photo, since));
                }
                Ok((named, d.levels(&hex)?, d.creator(&hex)?))
            })
            .await?;
        let lv = self.levels_out(&levels, &creator);
        Ok(users
            .into_iter()
            .map(|(u, (name, photo, since))| {
                let id = self.uid(&u);
                MemberInfo {
                    level: lv.for_user(id.as_str()),
                    user: id,
                    display_name: name,
                    avatar_url: photo,
                    membership: Membership::Joined,
                    since,
                    reason: None,
                }
            })
            .chain(knocked.drain(..))
            .collect())
    }
    async fn member(&self, room: &RoomId, user: &UserId) -> Result<Option<MemberInfo>> {
        Ok(self.members(room, &[Membership::Joined, Membership::Knocked]).await?.into_iter().find(|m| m.user == *user))
    }
    async fn levels(&self, room: &RoomId) -> Result<Levels> {
        if let Some(feed) = self.feed_of(room)
            && self.chan_admin_chat(&feed).is_none()
        {
            return Ok(Self::follower_levels());
        }
        let hex = self.hex(room)?;
        let (l, c) = self.with(async |d| Ok((d.levels(&hex)?, d.creator(&hex)?))).await?;
        Ok(self.levels_out(&l, &c))
    }
    async fn state(&self, room: &RoomId, kind: &str, key: &str) -> Result<Option<Value>> {
        if let Some(feed) = self.feed_of(room)
            && self.chan_admin_chat(&feed).is_none()
        {
            return self.chan_state(&feed, kind, key).await;
        }
        let hex = self.hex(room)?;
        let key = if kind == kinds::MEMBER { UserId::parse(key).map(|u| Self::name(&u)).unwrap_or(key.to_string()) } else { key.to_string() };
        let mut v = self
            .with(async |d| {
                let mut v = d.state(&hex, kind, &key)?.map(|m| self.state_json(&hex, &m));
                // The chat's maker has no join line: still a member.
                if kind == kinds::MEMBER
                    && v.is_none()
                    && d.creator(&hex).is_ok_and(|c| c == key)
                    && d.members(&hex).is_ok_and(|ms| ms.iter().any(|m| burumy_mls::user_of(m) == key))
                {
                    v = Some(json!({ "type": kinds::MEMBER, "state_key": self.uid(&key).to_string(), "sender": self.uid(&key).to_string(), "content": { "membership": "join" } }));
                }
                if kind == kinds::MEMBER
                    && let Some(v) = &mut v
                {
                    self.with_look(d, &hex, v);
                }
                Ok(v)
            })
            .await?;
        if let Some(v) = &mut v {
            self.add_link_uses(&hex, kind, &key, v).await;
            // Levels read the way they are written back (user IDs, not the
            // bare names kept inside): a read-change-write keeps everyone.
            if kind == kinds::LEVELS {
                v["content"] = serde_json::to_value(self.levels(room).await?)?;
            }
        }
        Ok(v)
    }
    async fn state_all(&self, room: &RoomId, kind: &str) -> Result<Vec<Value>> {
        if let Some(feed) = self.feed_of(room)
            && self.chan_admin_chat(&feed).is_none()
        {
            return Ok(self.chan_state(&feed, kind, "").await?.into_iter().collect());
        }
        let hex = self.hex(room)?;
        let (all, mut out) = self
            .with(async |d| {
                let all = d.state_all(&hex)?;
                let mut out: Vec<Value> = all.iter().filter(|m| m.kind == kind).map(|m| self.state_json(&hex, m)).collect();
                if kind == kinds::MEMBER {
                    // The chat's maker has no join line: still a member.
                    if let Ok(c) = d.creator(&hex) {
                        let cu = self.uid(&c).to_string();
                        if !out.iter().any(|v| v["state_key"] == cu.as_str())
                            && d.members(&hex).is_ok_and(|ms| ms.iter().any(|m| burumy_mls::user_of(m) == c))
                        {
                            out.push(json!({ "type": kinds::MEMBER, "state_key": cu, "sender": cu, "content": { "membership": "join" } }));
                        }
                    }
                    for v in &mut out {
                        self.with_look(d, &hex, v);
                    }
                }
                Ok((all, out))
            })
            .await?;
        // A leave line gets the leaver's own reason (and is shown as theirs).
        if kind == kinds::MEMBER {
            for m in all.iter().filter(|m| m.kind == burumy_mls::room::LEAVE_REASON && !m.redacted) {
                let who = burumy_mls::user_of(&m.from);
                if m.state_key.as_deref() != Some(who) {
                    continue;
                }
                let uid = self.uid(who).to_string();
                let reason = content_of(&m.body)["reason"].clone();
                for v in out.iter_mut().filter(|v| v["state_key"] == uid.as_str() && v["content"]["membership"] == "leave") {
                    v["content"]["reason"] = reason.clone();
                    v["sender"] = uid.clone().into();
                }
            }
        }
        for v in &mut out {
            let key = v["state_key"].as_str().unwrap_or_default().to_string();
            self.add_link_uses(&hex, kind, &key, v).await;
        }
        Ok(out)
    }
    async fn state_fresh(&self, room: &RoomId, kind: &str, key: &str) -> Result<Option<Value>> {
        Ok(self.state(room, kind, key).await?.map(|j| j["content"].clone()))
    }
    async fn state_all_fresh(&self, room: &RoomId, kind: &str) -> Result<Vec<Value>> {
        self.state_all(room, kind).await
    }
    async fn cached_events(&self, room: &RoomId) -> Result<Vec<Event>> {
        if let Some(feed) = self.feed_of(room) {
            return self.chan_events(&feed, 1000).await;
        }
        let hex = self.hex(room)?;
        let (h, blocked, off) = self.with(async |d| Ok((d.history(&hex, 0, 1000)?, Self::blocked_in(d), Self::reactions_off_since(d, &hex)))).await?;
        Ok(h.iter().filter(|m| !self.dropped(&blocked, off, m)).map(|m| self.event(&hex, m)).collect())
    }
    async fn event(&self, room: &RoomId, id: &EventId) -> Result<Event> {
        if let Some(feed) = self.feed_of(room) {
            return self.chan_event(&feed, id).await;
        }
        let hex = self.hex(room)?;
        let mid = id.as_str().trim_start_matches('$').to_string();
        let m = self.with(async |d| Ok(d.message(&hex, &mid)?)).await?.ok_or_else(|| anyhow!("no such event"))?;
        Ok(self.event(&hex, &m))
    }
    async fn latest_from_server(&self, room: &RoomId, limit: u32) -> Result<Vec<Event>> {
        if let Some(feed) = self.feed_of(room) {
            return Ok(self.chan_events(&feed, limit).await?.into_iter().rev().collect());
        }
        let hex = self.hex(room)?;
        let (h, blocked, off) = self.with(async |d| Ok((d.history(&hex, 0, limit)?, Self::blocked_in(d), Self::reactions_off_since(d, &hex)))).await?;
        Ok(h.iter().rev().filter(|m| !self.dropped(&blocked, off, m)).map(|m| self.event(&hex, m)).collect())
    }
    async fn load_older(&self, _room: &RoomId, _limit: u16) -> Result<bool> {
        // Everything kept is local already; nothing older on any server.
        Ok(true)
    }
    async fn read_mark(&self, room: &RoomId, user: &UserId) -> Result<Option<(EventId, u64)>> {
        if self.feed_of(room).is_some() {
            return Ok(None); // nobody's reading shows in a channel
        }
        let hex = self.hex(room)?;
        let marks = self.with(async |d| Ok(d.read_marks(&hex)?)).await?;
        Ok(marks.get(user.localpart()).map(|(id, ts)| (EventId::from_trusted(&format!("${id}")), ts * 1000)))
    }

    fn helper_accounts(&self) -> bool {
        false
    }
    async fn feed_stats(&self, room: &RoomId, ids: &[String]) -> Option<BTreeMap<String, FeedStat>> {
        let feed = self.feed_of(room)?;
        self.chan_stats(&feed, ids).await.ok()
    }
    async fn feed_comments(&self, room: &RoomId, post: &str) -> Result<Vec<FeedComment>> {
        let feed = self.feed_of(room).ok_or_else(|| anyhow!("not a channel"))?;
        self.chan_comments(&feed, post).await
    }
    async fn feed_comment(&self, room: &RoomId, post: &str, text: &str) -> Result<u64> {
        let feed = self.feed_of(room).ok_or_else(|| anyhow!("not a channel"))?;
        self.chan_comment(&feed, post, text).await
    }
    async fn feed_uncomment(&self, room: &RoomId, post: &str, n: u64) -> Result<()> {
        let feed = self.feed_of(room).ok_or_else(|| anyhow!("not a channel"))?;
        self.chan_uncomment(&feed, post, n).await
    }
    async fn public_posts(&self, term: &str) -> Result<Option<Vec<PublicPostHit>>> {
        let hits = self.with(async |d| Ok(d.search_web_posts(term).await?)).await?;
        Ok(Some(
            hits.into_iter()
                .map(|h| PublicPostHit { address: h.name, name: h.info.name, text: h.text, ts: h.ts * 1000, members: h.info.members, channel: h.info.channel })
                .collect(),
        ))
    }
    async fn my_read_upto(&self, room: &RoomId) -> Option<Option<(EventId, u64)>> {
        if let Some(feed) = self.feed_of(room) {
            let id = self.with(async |d| Ok(d.my_chat_data(&feed, "read").and_then(|b| String::from_utf8(b).ok()))).await.ok()?;
            let p = match id {
                Some(i) => self.with(async |d| Ok(d.channel_post_by_id(&feed, &i)?)).await.ok()?,
                None => None,
            };
            return Some(p.map(|p| (EventId::from_trusted(&format!("${}", p.id)), p.ts * 1000)));
        }
        let hex = self.hex(room).ok()?;
        let mark = self
            .with(async |d| {
                let me = d.user.clone();
                let shown = d.read_marks(&hex)?.get(&me).map(|(id, _)| id.clone());
                let private = d.my_chat_data(&hex, "read").and_then(|b| String::from_utf8(b).ok());
                // The later of the two in this chat (by local order).
                let at = |id: &Option<String>| id.as_ref().and_then(|i| d.message(&hex, i).ok().flatten());
                Ok(match (at(&shown), at(&private)) {
                    (Some(a), Some(b)) => Some(if b.n > a.n { b } else { a }),
                    (a, b) => a.or(b),
                })
            })
            .await
            .ok()?;
        Some(mark.map(|m| (EventId::from_trusted(&format!("${}", m.id)), m.ts * 1000)))
    }

    // ----- 4. Sending into a room -------------------------------------------
    async fn send(&self, room: &RoomId, kind: &str, content: Value) -> Result<EventId> {
        if let Some(feed) = self.feed_of(room) {
            return self.chan_send(&feed, kind, content).await;
        }
        let hex = self.hex(room)?;
        if kind == "m.reaction" && self.with(async |d| Ok(Self::reactions_off_since(d, &hex))).await?.is_some() {
            anyhow::bail!("reactions are off in this chat");
        }
        let b = serde_json::to_vec(&content)?;
        let id = self.with(async |d| Ok(d.send(&hex, kind, &b).await?)).await?;
        Ok(EventId::from_trusted(&format!("${id}")))
    }
    async fn send_state(&self, room: &RoomId, kind: &str, key: &str, content: Value) -> Result<EventId> {
        let hex = self.hex(room)?;
        // My name, colour and tag in this chat (Matrix: my member event).
        // Join and leave lines come only from the change itself here, so
        // the look goes as my own state beside them.
        if kind == kinds::MEMBER {
            let me = self.user_id().ok_or_else(|| anyhow!("not logged in"))?;
            anyhow::ensure!(key == me.as_str(), "only my own member line");
            let mut look = serde_json::Map::new();
            for f in Self::LOOK_FIELDS {
                if let Some(x) = content.get(f).filter(|x| x.is_string() || x.is_object()) {
                    look.insert(f.into(), x.clone());
                }
            }
            // The plain name is not a look of its own (it is my profile).
            let profile = self.my_display_name().await.ok().flatten();
            if look.get("displayname").and_then(|x| x.as_str()) == profile.as_deref() {
                look.remove("displayname");
            }
            let b = serde_json::to_vec(&Value::Object(look))?;
            let name = Self::name(&me);
            let id = self.with(async |d| Ok(d.send_state(&hex, burumy_mls::room::LOOK, &name, &b).await?)).await?;
            return Ok(EventId::from_trusted(&format!("${id}")));
        }
        let (kind, b) = if kind == kinds::LEVELS {
            let l: Levels = serde_json::from_value(content)?;
            (kind, serde_json::to_vec(&Self::levels_in(&l))?)
        } else {
            (kind, serde_json::to_vec(&content)?)
        };
        let id = self
            .with(async |d| {
                let id = d.send_state(&hex, kind, key, &b).await?;
                // Join links and the public listing follow the room's state
                // (best effort: the state change itself went out).
                let _ = self.after_state(d, &hex, kind, key).await;
                self.chan_state_copy(d, &hex, kind, key, &b).await;
                Ok(id)
            })
            .await?;
        Ok(EventId::from_trusted(&format!("${id}")))
    }
    async fn redact(&self, room: &RoomId, id: &EventId, _reason: Option<&str>) -> Result<()> {
        if let Some(feed) = self.feed_of(room) {
            return self.chan_redact(&feed, id).await;
        }
        let hex = self.hex(room)?;
        let mid = id.as_str().trim_start_matches('$').to_string();
        self.with(async |d| Ok(d.redact(&hex, &mid).await.map(|_| ())?)).await
    }
    async fn mark_read(&self, room: &RoomId, id: &EventId, public: bool) -> Result<()> {
        let mid = id.as_str().trim_start_matches('$').to_string();
        if let Some(feed) = self.feed_of(room) {
            // Only my own phones learn how far I read a channel.
            return self.with(async |d| Ok(d.set_my_chat_data(&feed, "read", mid.as_bytes()).await?)).await;
        }
        let hex = self.hex(room)?;
        let _ = public;
        if public {
            self.with(async |d| Ok(d.mark_read(&hex, &mid).await?)).await
        } else {
            self.with(async |d| Ok(d.set_my_chat_data(&hex, "read", mid.as_bytes()).await?)).await
        }
    }
    async fn typing(&self, room: &RoomId, on: bool) -> Result<()> {
        if self.feed_of(room).is_some() {
            return Ok(());
        }
        let hex = self.hex(room)?;
        self.with(async |d| Ok(d.typing(&hex, on).await?)).await
    }

    // ----- 5. Changing a room -------------------------------------------------
    async fn create_room(&self, new: NewRoom) -> Result<RoomId> {
        let me = self.user_id().ok_or_else(|| anyhow!("not logged in"))?;
        let invite: Vec<String> = new.invite.iter().map(Self::name).collect();
        let hex = self
            .with(async |d| {
                // 실전 시험 2026-12-02: a typo'd ID used to leave an empty
                // chat (and a "contact") behind, with "try again later".
                // Check first, so nothing is made for someone who isn't there.
                for u in &invite {
                    if !d.user_exists(u).await? {
                        bail!("user not found: {u}");
                    }
                }
                let channel = new.create_content.as_ref().is_some_and(chan::is_channel_create);
                // A channel: admins' chat + feed (chan.rs); followers come
                // by link and are never in the chat.
                let hex = if channel { d.create_channel().await? } else { d.create_chat().await? };
                if let Some(c) = &new.create_content {
                    let b = serde_json::to_vec(c)?;
                    d.send_state(&hex, kinds::CREATE, "", &b).await?;
                    self.chan_state_copy(d, &hex, kinds::CREATE, "", &b).await;
                }
                if let Some(n) = &new.name {
                    let b = serde_json::to_vec(&json!({ "name": n }))?;
                    d.send_state(&hex, kinds::NAME, "", &b).await?;
                    self.chan_state_copy(d, &hex, kinds::NAME, "", &b).await;
                }
                let mut lv = d.levels(&hex)?;
                if let Some(o) = &new.levels_override {
                    let l: Levels = serde_json::from_value(o.clone())?;
                    lv = Self::levels_in(&l);
                    lv.users.insert(me.localpart().to_string(), 100);
                }
                if new.preset == Preset::TrustedPrivate {
                    for u in &invite {
                        lv.users.insert(u.clone(), 100);
                    }
                }
                if new.levels_override.is_some() || new.preset == Preset::TrustedPrivate {
                    d.send_state(&hex, kinds::LEVELS, "", &serde_json::to_vec(&lv)?).await?;
                }
                if new.direct {
                    let mut users = invite.clone();
                    users.push(me.localpart().to_string());
                    d.send_state(&hex, DIRECT, "", &serde_json::to_vec(&json!({ "users": users }))?).await?;
                }
                // A channel's first followers are asked, not put in.
                if channel {
                    let name = new.name.clone().unwrap_or_default();
                    for u in &invite {
                        let _ = d.invite_to_channel(&hex, u, &name).await;
                    }
                } else if !invite.is_empty() {
                    let refs: Vec<&str> = invite.iter().map(String::as_str).collect();
                    if let Err(e) = d.add(&hex, &refs).await {
                        // Don't keep a half-made chat with nobody in it.
                        let _ = d.leave(&hex).await;
                        return Err(e.into());
                    }
                }
                Ok(self.rid_of(d, &hex))
            })
            .await?;
        Ok(hex)
    }
    async fn create_dm(&self, with: &UserId) -> Result<RoomId> {
        self.create_room(NewRoom { invite: vec![with.clone()], direct: true, preset: Preset::TrustedPrivate, encrypted: true, ..Default::default() })
            .await
    }
    async fn join(&self, room: &RoomId) -> Result<()> {
        if self.room_info(room).is_some_and(|i| i.membership == Some(Membership::Invited)) {
            let hex = self.hex(room)?;
            if self.0.snap.read().unwrap().chan_invited.contains_key(&hex) {
                return self.with(async |d| Ok(d.answer_channel_invite(&hex, true)?)).await;
            }
            return self.with(async |d| Ok(d.accept_invite(&hex).await?)).await;
        }
        if self.has_room(room) {
            return Ok(());
        }
        bail!("on the MLS server you join when a member adds you")
    }
    async fn leave(&self, room: &RoomId, reason: Option<&str>) -> Result<()> {
        if let Ok(h) = self.hex(room)
            && self.0.snap.read().unwrap().chan_invited.contains_key(&h)
        {
            return self.with(async |d| Ok(d.answer_channel_invite(&h, false)?)).await;
        }
        if let Some(feed) = self.feed_of(room) {
            // Unfollow; an admin also leaves the admins' chat.
            let chat = self.chan_admin_chat(&feed);
            return self
                .with(async |d| {
                    if let Some(c) = &chat {
                        d.leave(c).await?;
                    }
                    Ok(d.unfollow(&feed)?)
                })
                .await;
        }
        let hex = self.hex(room)?;
        // The reason goes first as my own small state (best effort): MLS
        // join/leave lines come from the change itself and carry no words.
        if let Some(r) = reason {
            let me = self.0.snap.read().unwrap().user.clone().unwrap_or_default();
            let _ = self.send_state(room, burumy_mls::room::LEAVE_REASON, &me, json!({ "reason": r })).await;
        }
        self.with(async |d| Ok(d.leave(&hex).await?)).await
    }
    async fn forget(&self, _room: &RoomId) -> Result<()> {
        Ok(())
    }
    async fn invite(&self, room: &RoomId, user: &UserId) -> Result<()> {
        let hex = self.hex(room)?;
        let u = Self::name(user);
        // A channel: asked to follow (never put in the admins' chat).
        if self.feed_of(room).is_some() {
            let name = self.room_info(room).and_then(|i| i.name).unwrap_or_default();
            return self
                .with(async |d| {
                    if d.join_request(&hex, &u)?.is_some() {
                        return Ok(d.answer_join(&hex, &u, true).await?);
                    }
                    Ok(d.invite_to_channel(&hex, &u, &name).await?)
                })
                .await;
        }
        self.with(async |d| {
            // Someone who asked through a link: this is the admin's yes.
            if d.join_request(&hex, &u)?.is_some() {
                return Ok(d.answer_join(&hex, &u, true).await?);
            }
            Ok(d.add(&hex, &[&u]).await?)
        })
        .await
    }
    async fn kick(&self, room: &RoomId, user: &UserId, _reason: Option<&str>) -> Result<()> {
        let hex = self.hex(room)?;
        let u = Self::name(user);
        self.with(async |d| {
            if d.join_request(&hex, &u)?.is_some() {
                return Ok(d.answer_join(&hex, &u, false).await?);
            }
            Ok(d.remove(&hex, &u).await?)
        })
        .await
    }
    async fn ban(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()> {
        // Someone who already left can be banned too (as on Matrix).
        if self.member(room, user).await?.is_some() {
            self.kick(room, user, reason).await?;
        }
        let hex = self.hex(room)?;
        let u = Self::name(user);
        self.with(async |d| Ok(d.send_state(&hex, BANNED, &u, br#"{"banned":true}"#).await.map(|_| ())?)).await
    }
    async fn unban(&self, room: &RoomId, user: &UserId) -> Result<()> {
        let hex = self.hex(room)?;
        let u = Self::name(user);
        self.with(async |d| Ok(d.send_state(&hex, BANNED, &u, br#"{"banned":false}"#).await.map(|_| ())?)).await
    }
    async fn set_level(&self, room: &RoomId, user: &UserId, level: i64) -> Result<()> {
        let hex = self.hex(room)?;
        let u = Self::name(user);
        let channel = self.feed_of(room).is_some();
        self.with(async |d| {
            // A channel's new admin joins the admins' chat first.
            if channel && level >= 50 && !d.members(&hex)?.iter().any(|m| burumy_mls::user_of(m) == u) {
                d.add(&hex, &[&u]).await?;
            }
            let mut lv = d.levels(&hex)?;
            lv.users.insert(u, level);
            d.send_state(&hex, kinds::LEVELS, "", &serde_json::to_vec(&lv)?).await?;
            Ok(())
        })
        .await
    }
    async fn set_name(&self, room: &RoomId, name: &str) -> Result<()> {
        self.send_state(room, kinds::NAME, "", json!({ "name": name })).await.map(|_| ())
    }
    async fn set_topic(&self, room: &RoomId, topic: &str) -> Result<()> {
        self.send_state(room, kinds::TOPIC, "", json!({ "topic": topic })).await.map(|_| ())
    }
    async fn set_room_photo(&self, room: &RoomId, photo: Option<(&str, Vec<u8>)>) -> Result<()> {
        let content = match photo {
            Some((mime, data)) => json!({ "url": self.upload_plain(mime, data).await?, "info": { "mimetype": mime } }),
            None => json!({}),
        };
        self.send_state(room, kinds::AVATAR, "", content).await.map(|_| ())
    }
    async fn pin(&self, room: &RoomId, id: &EventId, on: bool) -> Result<()> {
        let mut pinned: Vec<String> = self
            .state(room, kinds::PINNED, "")
            .await?
            .and_then(|j| j["content"]["pinned"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect();
        pinned.retain(|p| p != id.as_str());
        if on {
            pinned.push(id.to_string());
        }
        self.send_state(room, kinds::PINNED, "", json!({ "pinned": pinned })).await.map(|_| ())
    }

    // ----- 7. My account and devices -----------------------------------------
    async fn devices(&self) -> Result<Vec<DeviceInfo>> {
        let ds = self.with(async |d| Ok(d.my_devices())).await?;
        let me = self.device_id();
        let mut out = vec![];
        for id in ds {
            let last_seen_ms = if me.as_ref().is_some_and(|m| m.as_str() == id) { crate::format::now_ms() } else { self.seen_of(&id).await };
            out.push(DeviceInfo { name: id.clone(), id, last_seen_ms, verified: true });
        }
        Ok(out)
    }
    async fn log_out_devices(&self, ids: &[DeviceId], _password: &str) -> Result<()> {
        for id in ids {
            self.with(async |d| Ok(d.remove_my_phone(id).await?)).await?;
        }
        Ok(())
    }
    async fn change_password(&self, old: &str, new: &str) -> Result<()> {
        if self.login_password_is(old).await == Some(false) {
            bail!("wrong password");
        }
        self.set_login_password(0, Some(new)).await
    }
    async fn delete_account(&self, password: &str) -> Result<()> {
        if self.login_password_is(password).await == Some(false) {
            bail!("wrong password");
        }
        self.with(async |d| Ok(d.delete_account().await?)).await?;
        // Nothing of the account is left to unpublish; forget this device.
        self.logout().await
    }
    async fn quiet_close(&self, fast: bool) -> Result<()> {
        let plan = if fast { burumy_mls::will::QuietPlan::FAST } else { burumy_mls::will::QuietPlan::REAL };
        self.with(async |d| Ok(d.quiet_close(plan).await?)).await?;
        // Forget this device's copy (its phone-book entry stays until the
        // server closes the account, so the ID is found as before).
        *self.0.dev.lock().await = None;
        *self.0.snap.write().unwrap() = Snap::default();
        self.keep_drop_all();
        #[cfg(target_arch = "wasm32")]
        {
            web_store::remove(&self.0.path.to_string_lossy()).await?;
            *self.0.saved.lock().unwrap() = 0;
        }
        #[cfg(not(target_arch = "wasm32"))]
        for ext in ["", "-wal", "-shm"] {
            let mut p = self.0.path.clone().into_os_string();
            p.push(ext);
            let _ = std::fs::remove_file(p);
        }
        Ok(())
    }
    async fn logout(&self) -> Result<()> {
        // This device leaves: out of the phone book (no new chat adds it)
        // and its saved database is forgotten, so a reload does not sign
        // it back in (실전 시험 2026-12-02: logged out, reload, still in).
        // Logging in again makes a new device (by password or QR).
        if let Some(d) = self.0.dev.lock().await.take() {
            let _ = d.unpublish_me().await;
        }
        *self.0.snap.write().unwrap() = Snap::default();
        self.keep_drop_all();
        #[cfg(target_arch = "wasm32")]
        {
            web_store::remove(&self.0.path.to_string_lossy()).await?;
            *self.0.saved.lock().unwrap() = 0;
        }
        #[cfg(not(target_arch = "wasm32"))]
        for ext in ["", "-wal", "-shm"] {
            let mut p = self.0.path.clone().into_os_string();
            p.push(ext);
            let _ = std::fs::remove_file(p);
        }
        Ok(())
    }
    async fn blocked(&self) -> Vec<String> {
        self.my_data(BLOCKED)
            .await
            .ok()
            .flatten()
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|u| u.as_str().map(str::to_string))
            .collect()
    }
    async fn set_id_hidden(&self, on: bool) -> Result<()> {
        self.with(async |d| Ok(d.set_id_hidden(on).await?)).await
    }
    async fn my_find_code(&self) -> String {
        self.with(async |d| Ok(d.my_find_code().unwrap_or_default())).await.unwrap_or_default()
    }
    async fn remember_find(&self, user: &UserId, code: &str) -> Result<()> {
        self.with(async |d| Ok(d.remember_find(user.localpart(), code)?)).await
    }
    async fn block(&self, user: &UserId, on: bool) -> Result<()> {
        let mut b = self.blocked().await;
        b.retain(|u| u != user.as_str());
        if on {
            b.push(user.to_string());
        }
        self.set_my_data(BLOCKED, json!(b)).await
    }
    async fn my_data(&self, kind: &str) -> Result<Option<Value>> {
        let v = self.with(async |d| Ok(d.my_data(kind))).await?;
        Ok(v.and_then(|b| serde_json::from_slice(&b).ok()))
    }
    async fn my_data_fresh(&self, kind: &str) -> Result<Option<Value>> {
        self.my_data(kind).await
    }
    fn my_data_private(&self) -> bool {
        true
    }
    async fn set_my_data(&self, kind: &str, content: Value) -> Result<()> {
        let b = serde_json::to_vec(&content)?;
        self.with(async |d| Ok(d.set_my_data(kind, &b).await?)).await
    }
    async fn set_push(&self, _gateway_url: &str, pushkey: &str, app_id: &str) -> Result<()> {
        // No key = take this account's phone address off our server (a
        // hidden account: 검수 2026-12-04, no record ties it to this phone).
        if pushkey.is_empty() {
            return self.with(async |d| Ok(d.set_wake(&[]).await?)).await;
        }
        // Opaque to our delivery server; it hands the bytes to the push
        // gateway it is configured with (BURUMY_PUSH_GATEWAY_ADDR).
        let wake = serde_json::to_vec(&json!({ "notification": { "devices": [{ "app_id": app_id, "pushkey": pushkey }] } }))?;
        // Build setting BURUMY_WAKE_PUB (hex, from `burumy-wake-opener
        // keygen`): the push token is then sealed to the wake opener and our
        // delivery server only stores ciphertext.
        let key: Vec<u8> = option_env!("BURUMY_WAKE_PUB").map(unhex).unwrap_or_default();
        self.with(async |d| {
            d.set_wake_key(&key).await?;
            Ok(d.set_wake(&wake).await?)
        })
        .await
    }
    async fn room_muted(&self, room: &RoomId) -> bool {
        let Ok(hex) = self.hex(room) else { return false };
        self.with(async |d| Ok(d.my_chat_data(&hex, "muted"))).await.ok().flatten().is_some_and(|b| b == b"true")
    }
    async fn set_room_muted(&self, room: &RoomId, on: bool) -> Result<()> {
        let hex = self.hex(room)?;
        let v: &[u8] = if on { b"true" } else { b"false" };
        self.with(async |d| Ok(d.set_my_chat_data(&hex, "muted", v).await?)).await
    }
    async fn report(&self, room: &RoomId, id: &EventId, text: &str) -> Result<()> {
        // Build setting BURUMY_REPORT_PUB (hex, from `burumy-reports keygen`).
        let key: Vec<u8> = option_env!("BURUMY_REPORT_PUB").map(unhex).unwrap_or_default();
        let hex = self.hex(room)?;
        let mid = id.as_str().trim_start_matches('$').to_string();
        self.with(async |d| Ok(d.report(&hex, &mid, text, &key).await?)).await
    }

    // ----- 8. Profile, people, public names -----------------------------------
    async fn my_display_name(&self) -> Result<Option<String>> {
        let me = self.user_id().ok_or_else(|| anyhow!("not logged in"))?;
        Ok(self.profile_json(me.localpart()).await?["name"].as_str().map(str::to_string))
    }
    async fn set_display_name(&self, name: Option<&str>) -> Result<()> {
        self.edit_profile(|p| match name {
            Some(n) => p["name"] = json!(n),
            None => {
                p.as_object_mut().map(|o| o.remove("name"));
            }
        })
        .await
    }
    async fn my_avatar(&self) -> Result<Option<Vec<u8>>> {
        let Some(me) = self.user_id() else { return Ok(None) };
        let Some(url) = self.avatar_url_of(&me).await? else { return Ok(None) };
        Ok(Some(self.download(&MediaRef::Plain(url), false).await?))
    }
    async fn set_my_avatar(&self, photo: Option<(&str, Vec<u8>)>) -> Result<()> {
        let url = match photo {
            Some((mime, data)) => Some(self.upload_plain(mime, data).await?),
            None => None,
        };
        self.edit_profile(|p| match url {
            Some(u) => p["avatar_url"] = json!(u),
            None => {
                p.as_object_mut().map(|o| o.remove("avatar_url"));
            }
        })
        .await
    }
    async fn avatar_url_of(&self, user: &UserId) -> Result<Option<String>> {
        Ok(self.profile_json(user.localpart()).await?["avatar_url"].as_str().map(str::to_string))
    }
    async fn profile_field_of(&self, user: &UserId, key: &str) -> Result<Option<Value>> {
        let v = self.profile_json(user.localpart()).await?["fields"][key].clone();
        Ok((!v.is_null()).then_some(v))
    }
    async fn set_profile_field(&self, key: &str, value: Option<Value>) -> Result<()> {
        self.edit_profile(|p| {
            if !p["fields"].is_object() {
                p["fields"] = json!({});
            }
            match value {
                Some(v) => p["fields"][key] = v,
                None => {
                    p["fields"].as_object_mut().map(|o| o.remove(key));
                }
            }
        })
        .await
    }
    async fn search_users(&self, term: &str, _limit: u32) -> Result<Vec<(UserId, Option<String>)>> {
        // No people directory on our server (by design): only an exact id
        // ("bob", "@bob" or "@bob:server") finds someone.
        let user = term.trim().trim_start_matches('@').split(':').next().unwrap_or_default().to_string();
        if user.is_empty() || user.contains(char::is_whitespace) {
            return Ok(vec![]);
        }
        if !self.with(async |d| Ok(d.user_exists(&user).await?)).await? {
            return Ok(vec![]);
        }
        let name = self.profile_json(&user).await.ok().and_then(|v| v["name"].as_str().map(str::to_string));
        Ok(vec![(self.uid(&user), name)])
    }
    async fn alias_available(&self, alias: &str) -> Result<bool> {
        let code = addr::alias_name(alias)?;
        Ok(!self.with(async |d| Ok(d.address_taken(&code).await?)).await?)
    }
    async fn resolve_alias(&self, alias: &str) -> Result<RoomId> {
        let code = addr::alias_name(alias)?;
        let chat = self.with(async |d| Ok(d.address_chat(&code).await?)).await?;
        Ok(self.rid(&chat))
    }
    async fn create_alias(&self, alias: &str, room: &RoomId) -> Result<()> {
        self.addr_create(alias, room).await
    }
    async fn remove_alias(&self, alias: &str) -> Result<()> {
        self.addr_remove(alias).await
    }
    async fn set_listed(&self, room: &RoomId, listed: bool) -> Result<()> {
        self.addr_set_listed(room, listed).await
    }
    async fn public_rooms(&self, term: &str, limit: u32) -> Result<Vec<PublicRoom>> {
        self.addr_search(term, limit).await
    }
    async fn join_alias(&self, alias: &str) -> Result<RoomId> {
        // A channel's address carries its follow link: follow at once
        // (nobody is added to anything, nobody learns who follows).
        let code = addr::alias_name(alias)?;
        let follow = self
            .with(async |d| {
                let Some((ch, link)) = d.address_follow(&code).await? else { return Ok(None) };
                d.follow(&link)?;
                Ok(Some(ch))
            })
            .await?;
        if let Some(ch) = follow {
            return Ok(self.rid(&ch));
        }
        // On MLS nobody joins a chat by themselves: an admin's phone lets
        // people in. "Forbidden" makes the engine ask (knock) instead.
        bail!("M_FORBIDDEN: ask to join (an admin's phone lets you in)")
    }
    async fn knock(&self, room_or_alias: &str, reason: Option<String>) -> Result<RoomId> {
        self.addr_knock(room_or_alias, reason).await
    }
    async fn speak_proof(&self, room: &RoomId, addr: &str) -> Result<Option<Value>> {
        let hex = self.hex(room)?;
        let (until, sig) = self.with(async |d| Ok(d.speak_proof(&hex, addr)?)).await?;
        Ok(Some(serde_json::json!({ "until": until, "sig": base64::engine::general_purpose::STANDARD.encode(sig) })))
    }
    async fn check_speak_proof(&self, room: &RoomId, addr: &str, user: &UserId, proof: &Value) -> Result<Option<bool>> {
        let hex = self.hex(room)?;
        let (Some(until), Some(sig)) = (proof["until"].as_u64(), proof["sig"].as_str().and_then(|s| base64::engine::general_purpose::STANDARD.decode(s).ok())) else { return Ok(Some(false)) };
        let who = user.localpart().to_string();
        Ok(Some(self.with(async |d| Ok(d.check_speak_proof(&hex, addr, &who, until, &sig).await?)).await?))
    }
    async fn join_questions(&self, alias: &str) -> Result<Option<Value>> {
        self.addr_questions(alias).await
    }
    async fn join_check(&self, alias: &str, answers: &[String]) -> Result<Option<Vec<Option<bool>>>> {
        Ok(Some(self.addr_check(alias, answers).await?))
    }

    // ----- 10. Files ----------------------------------------------------------
    async fn upload_encrypted(&self, data: Vec<u8>) -> Result<Value> {
        let r = self.with(async |d| Ok(d.upload(&data).await?)).await?;
        let id: String = r.id.iter().map(|b| format!("{b:02x}")).collect();
        // The message format's file shape wants `hashes`: the MLS file
        // ref carries its own check (sealed chunks), so it stays empty.
        Ok(json!({ "url": format!("mls://{}/{id}", self.0.host), "mls": serde_json::to_value(&r)?, "v": "mls0", "hashes": {} }))
    }
    async fn upload_plain(&self, _mime: &str, data: Vec<u8>) -> Result<String> {
        // Our server keeps no plain files: "public" = the link holds the key.
        let r = self.with(async |d| Ok(d.upload(&data).await?)).await?;
        media_link(&r)
    }
    async fn download(&self, file: &MediaRef, cache: bool) -> Result<Vec<u8>> {
        let r: MMedia = match file {
            MediaRef::Encrypted(v) => serde_json::from_value(v["mls"].clone()).map_err(|_| anyhow!("not an MLS file"))?,
            // A public listing's photo came inside the search answer.
            MediaRef::Plain(u) if u.starts_with("data:") => return addr::photo_from_link(u).ok_or_else(|| anyhow!("bad photo link")),
            MediaRef::Plain(u) => media_from_link(u).ok_or_else(|| anyhow!("not an MLS file link"))?,
        };
        self.keep_or_fetch(&r, cache).await
    }
    async fn forget_download(&self, file: &MediaRef) -> Result<()> {
        let r: Option<MMedia> = match file {
            MediaRef::Encrypted(v) => serde_json::from_value(v["mls"].clone()).ok(),
            MediaRef::Plain(u) => media_from_link(u),
        };
        if let Some(r) = r {
            self.keep_forget(&r);
        }
        Ok(())
    }
    async fn set_media_keep(&self, max_file: Option<u64>, keep_secs: Option<u64>) -> Result<()> {
        *self.0.keep.lock().unwrap() = keep::KeepRules { max_file, keep_secs };
        self.keep_clean();
        Ok(())
    }

    // ----- 11. This device only -------------------------------------------------
    async fn local_get(&self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        self.with(async |d| Ok(d.local_get(key)?)).await
    }
    async fn local_set(&self, key: &[u8], value: Vec<u8>) -> Result<()> {
        self.with(async |d| Ok(d.local_set(key, &value)?)).await
    }
    async fn local_remove(&self, key: &[u8]) -> Result<()> {
        self.with(async |d| Ok(d.local_remove(key)?)).await
    }
    async fn clear_local_room(&self, room: &RoomId) -> Result<()> {
        let hex = self.hex(room)?;
        // The chat's files kept on this phone go with it.
        let h = self.with(async |d| Ok(d.history(&hex, 0, u32::MAX)?)).await.unwrap_or_default();
        for r in Self::media_in(h.iter().map(|m| content_of(&m.body))) {
            self.keep_forget(&r);
        }
        self.with(async |d| Ok(d.clear_history(&hex)?)).await
    }
    async fn key_backup_id(&self) -> Option<String> {
        self.0.snap.read().unwrap().recovery.then(|| "mls".to_string())
    }
    async fn drop_room_backup(&self, _room: &RoomId, _backup_id: &str) -> Result<()> {
        // The MLS backup holds no per-chat message keys.
        Ok(())
    }

    // ----- 9. Keys, trust, recovery -----------------------------------------
    async fn my_keys(&self) -> (String, String) {
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        self.with(async |d| Ok((b64(&d.identity_key()), b64(&d.device_key())))).await.unwrap_or_default()
    }
    async fn this_device_verified(&self) -> bool {
        // Every device of mine holds my identity key (given over the QR link).
        self.is_logged_in()
    }
    async fn user_verified(&self, user: &UserId) -> Result<bool> {
        let u = Self::name(user);
        self.with(async |d| Ok(d.is_verified(&u)?)).await
    }
    async fn peer_devices(&self, user: &UserId) -> Result<Vec<PeerDeviceInfo>> {
        let u = Self::name(user);
        let (phones, verified) = self.with(async |d| Ok((d.phones_of(&u), d.is_verified(&u)?))).await?;
        let set: BTreeSet<String> = phones.into_iter().flat_map(|(_, p)| p).collect();
        Ok(set
            .into_iter()
            .map(|p| {
                let id = p.split_once('/').map(|(_, d)| d.to_string()).unwrap_or(p);
                PeerDeviceInfo { name: id.clone(), id, key: String::new(), verified }
            })
            .collect())
    }
    // The emoji check is a comparison of both identity keys (no live flow
    // needed): both phones show the same 7 emoji from the safety number.
    async fn request_check(&self, _user: &UserId) -> Result<String> {
        Ok("safety".into())
    }
    async fn accept_check(&self, _user: &UserId, _flow: &str) -> Result<()> {
        Ok(())
    }
    async fn start_emoji(&self, _user: &UserId, _flow: &str) -> Result<()> {
        Ok(())
    }
    async fn check_emoji(&self, user: &UserId, _flow: &str) -> Result<Option<Vec<String>>> {
        let u = Self::name(user);
        let (_, emoji) = self.with(async |d| Ok(d.safety_number(&u)?)).await?;
        Ok(Some(emoji.into_iter().map(str::to_string).collect()))
    }
    async fn confirm_check(&self, user: &UserId, _flow: &str) -> Result<bool> {
        let u = Self::name(user);
        self.with(async |d| Ok(d.mark_verified(&u)?)).await?;
        Ok(true)
    }
    async fn check_state(&self, user: &UserId, _flow: &str) -> Result<String> {
        Ok(if self.user_verified(user).await? { "done" } else { "emoji" }.into())
    }
    async fn cancel_check(&self, _user: &UserId, _flow: &str) -> Result<()> {
        Ok(())
    }
    async fn enable_recovery(&self) -> Result<String> {
        self.with(async |d| Ok(d.enable_recovery().await?)).await
    }
    async fn history_backup(&self) -> Result<Option<crate::HistoryBackup>> {
        self.with(async |d| {
            let h = d.history_backup();
            Ok(Some(crate::HistoryBackup { on: h.on, here: h.here, last_at: h.at, chats: h.chats as u32, pieces: h.pieces as u32 }))
        })
        .await
    }
    async fn set_history_backup(&self, on: bool) -> Result<()> {
        self.with(async |d| Ok(d.set_history_backup(on).await?)).await
    }
    async fn history_backup_now(&self) -> Result<usize> {
        self.with(async |d| Ok(d.history_backup_now().await?)).await
    }
    async fn recover(&self, key: &str) -> Result<()> {
        let mut g = self.0.dev.lock().await;
        if g.is_some() {
            bail!("this device is already signed in");
        }
        let db = Db::open(&self.0.path, &self.0.pass)?;
        let mut d = Device::recover(key, &random_name(), here::server_for(&self.0.server).await?, db).await?;
        tune(&mut d, &self.0.server);
        self.refresh(&d);
        *g = Some(d);
        Ok(())
    }
    fn has_recovery(&self) -> bool {
        self.0.snap.read().unwrap().recovery
    }
    async fn download_room_keys(&self, _room: &RoomId) -> Result<()> {
        // No old-message keys come back with an MLS recovery (by design).
        Ok(())
    }
    async fn send_to_devices(&self, user: &UserId, kind: &str, content: &Value) -> Result<(usize, usize)> {
        let u = Self::name(user);
        let b = serde_json::to_vec(content)?;
        self.with(async |d| {
            let mut done = BTreeSet::new();
            let mut failed = 0;
            for (chat, phones) in d.phones_of(&u) {
                for p in phones {
                    if done.contains(&p) {
                        continue;
                    }
                    match d.send_to_device(&chat, &p, kind, &b).await {
                        Ok(()) => {
                            done.insert(p);
                        }
                        Err(_) => failed += 1,
                    }
                }
            }
            Ok((done.len(), failed))
        })
        .await
    }
}
