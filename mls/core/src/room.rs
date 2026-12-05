// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Room layer on top of MLS (step 5): what the v2 app expects from a "room".
//!
//! - room state (name, photo, levels …): a message with a `state_key`; the
//!   newest per (kind, key) wins, ordered by (epoch, sender clock, id) so
//!   every phone ends with the same state whatever order things arrived in;
//! - levels ("m.room.power_levels"): who may do what. There is no server to
//!   enforce them (it can't read anything), so EVERY phone checks every
//!   message and drops what breaks the rules; for adds/removes (which MLS
//!   can't refuse without splitting the chat) phones show a warning instead;
//! - delete for everyone ("m.room.redaction" with {"redacts": id});
//! - read marks and typing (not kept in history);
//! - direct messages to one phone ("to-device"), sealed to that phone only;
//! - join/leave lines made by each phone from the MLS change itself (same id
//!   on every phone).
//!
//! Kinds and json shapes follow Matrix so the v2 transport can map 1:1.
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use super::*;

pub const LEVELS: &str = "m.room.power_levels";
pub const REDACTION: &str = "m.room.redaction";
pub const MEMBER: &str = "m.room.member";
/// Why I left (my own key only), e.g. "I only take invitations from my
/// contacts": the chat's admins can then send me the link instead.
pub const LEAVE_REASON: &str = "burumy.leave_reason";
/// My look in this chat only (name, name colour, tag), my own state: the
/// join/leave lines stay the change's own, so this rides beside them.
pub const LOOK: &str = "burumy.look";
pub const RECEIPT: &str = "m.receipt";
pub const TYPING: &str = "m.typing";
/// How many "deleted before it arrived" ids a chat remembers.
const REDACTED_MEMORY: usize = 1000;

fn fifty() -> i64 {
    50
}

/// Who may do what (Matrix power levels, same defaults). Users are our
/// user names (not "user/device": all my phones have my level).
/// People a change added or removed without the level for it (only a
/// changed app makes such a change; plain phones refuse to).
#[derive(Debug, Default)]
pub(crate) struct Broken {
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Levels {
    #[serde(default)]
    pub users: BTreeMap<String, i64>,
    #[serde(default)]
    pub users_default: i64,
    #[serde(default)]
    pub events: BTreeMap<String, i64>,
    #[serde(default)]
    pub events_default: i64,
    #[serde(default = "fifty")]
    pub state_default: i64,
    #[serde(default = "fifty")]
    pub redact: i64,
    #[serde(default = "fifty")]
    pub kick: i64,
    #[serde(default)]
    pub invite: i64,
}

impl Levels {
    /// Levels before anyone set them: the chat's maker 100, others 0.
    pub fn initial(creator: &str) -> Self {
        let mut users = BTreeMap::new();
        users.insert(creator.to_string(), 100);
        Levels {
            users,
            users_default: 0,
            events: BTreeMap::new(),
            events_default: 0,
            state_default: 50,
            redact: 50,
            kick: 50,
            invite: 0,
        }
    }
    pub fn user(&self, u: &str) -> i64 {
        self.users.get(u).copied().unwrap_or(self.users_default)
    }
    /// Level needed to send this kind (state or not).
    pub fn needed(&self, kind: &str, state: bool) -> i64 {
        self.events.get(kind).copied().unwrap_or(if state { self.state_default } else { self.events_default })
    }
    /// May `by` (level `mine`) replace `self` with `new`? (Matrix rules: you
    /// can't give or take more than you have, and can't touch people at or
    /// above you except yourself.)
    fn change_ok(&self, new: &Levels, by: &str, mine: i64) -> bool {
        let keys: BTreeSet<&String> = self.users.keys().chain(new.users.keys()).collect();
        for u in keys {
            let (old, nw) = (self.user(u), new.user(u));
            if old == nw {
                continue;
            }
            if nw > mine || (old >= mine && u != by) {
                return false;
            }
        }
        let pairs = [
            (self.users_default, new.users_default),
            (self.events_default, new.events_default),
            (self.state_default, new.state_default),
            (self.redact, new.redact),
            (self.kick, new.kick),
            (self.invite, new.invite),
        ];
        if pairs.iter().any(|(a, b)| a != b && (*a > mine || *b > mine)) {
            return false;
        }
        let kinds: BTreeSet<&String> = self.events.keys().chain(new.events.keys()).collect();
        for k in kinds {
            let (a, b) = (self.needed(k, false), new.needed(k, false));
            let (sa, sb) = (self.events.get(k), new.events.get(k));
            if sa != sb && (a > mine || b > mine) {
                return false;
            }
        }
        true
    }
}

/// Per chat, kept with the chat (encrypted on the phone).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RoomData {
    /// User who made the chat (leaf 0 of the first tree).
    pub(crate) creator: String,
    /// "kind\0key" -> latest state message.
    #[serde(default)]
    pub(crate) state: BTreeMap<String, StoredMsg>,
    /// user -> (last read message id, when).
    #[serde(default)]
    pub(crate) read: BTreeMap<String, (String, u64)>,
    /// Ids deleted before the message itself arrived.
    #[serde(default)]
    pub(crate) redacted: VecDeque<String>,
}

impl RoomData {
    pub fn levels(&self) -> Levels {
        self.state
            .get(&skey(LEVELS, ""))
            .filter(|m| !m.redacted)
            .and_then(|m| serde_json::from_slice(&m.body).ok())
            .unwrap_or_else(|| Levels::initial(&self.creator))
    }
    /// Newest wins: (epoch, sender clock, id).
    fn apply_state(&mut self, m: &StoredMsg) {
        let Some(k) = &m.state_key else { return };
        let key = skey(&m.kind, k);
        let newer = match self.state.get(&key) {
            None => true,
            Some(o) => (m.epoch, m.ts, &m.id) > (o.epoch, o.ts, &o.id),
        };
        if newer {
            self.state.insert(key, m.clone());
        }
    }
}

fn skey(kind: &str, key: &str) -> String {
    format!("{kind}\0{key}")
}

/// Users (not phones) in an MLS group.
pub(crate) fn users_in(g: &MlsGroup) -> BTreeSet<String> {
    g.members().map(|m| user_of(&identity::ident_of(m.credential.serialized_content())).to_string()).collect()
}

/// Users who asked to leave in this change (their own "remove me").
pub(crate) fn leavers(g: &MlsGroup, sc: &StagedCommit) -> BTreeSet<String> {
    sc.remove_proposals()
        .filter_map(|q| match q.sender() {
            Sender::Member(l) if *l == q.remove_proposal().removed() => g.member(*l).map(|c| user_of(&identity::ident_of(c.serialized_content())).to_string()),
            _ => None,
        })
        .collect()
}

#[derive(Deserialize)]
struct Redacts {
    redacts: String,
}
#[derive(Serialize, Deserialize)]
struct Receipt {
    id: String,
}
#[derive(Serialize, Deserialize)]
struct Typing {
    on: bool,
}

/// A stored message in Matrix's event shape (for the v2 transport).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoomEvent {
    pub event_id: String,
    /// "user/device" of the sending phone.
    pub sender: String,
    /// Sender's clock, milliseconds (a hint, not proof).
    pub origin_server_ts: u64,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state_key: Option<String>,
    /// The body if it is json; otherwise {"b64": "..."}. Empty when deleted.
    pub content: serde_json::Value,
    pub redacted: bool,
}

impl StoredMsg {
    pub fn to_event(&self) -> RoomEvent {
        use base64::Engine as _;
        let content = if self.redacted {
            serde_json::json!({})
        } else {
            serde_json::from_slice(&self.body).unwrap_or_else(|_| {
                serde_json::json!({ "b64": base64::engine::general_purpose::STANDARD.encode(&self.body) })
            })
        };
        RoomEvent {
            event_id: format!("${}", self.id),
            sender: self.from.clone(),
            origin_server_ts: self.ts * 1000,
            kind: self.kind.clone(),
            state_key: self.state_key.clone(),
            content,
            redacted: self.redacted,
        }
    }
}

/// Why a message was dropped.
type Refused = &'static str;

fn direct_text(gh: &[u8], to: &str, id: &str, kind: &str, body: &[u8]) -> Vec<u8> {
    let mut v = b"burumy direct v0".to_vec();
    for p in [gh, to.as_bytes(), id.as_bytes(), kind.as_bytes(), body] {
        v.extend_from_slice(&(p.len() as u32).to_be_bytes());
        v.extend_from_slice(p);
    }
    v
}

impl<D: DsApi> Device<D> {
    /// Check a message against the chat's rules and keep it. Ok(false) = it
    /// was already here.
    fn accept(&mut self, gh: &[u8], m: &mut StoredMsg) -> std::result::Result<bool, Refused> {
        let c = self.chats.get(gh).ok_or("no chat")?;
        let levels = c.room.levels();
        let who = user_of(&m.from).to_string();
        let mine = levels.user(&who);
        if m.kind == MEMBER {
            return Err("join/leave lines come only from the change itself");
        }
        // Everyone may share their own profile key and why they leave
        // (their own state only).
        let own_kind = m.kind == crate::profile::PROFILE_KEY || m.kind == LEAVE_REASON || m.kind == LOOK || m.kind == crate::will::WILL;
        let own_profile_key = own_kind && m.state_key.as_deref() == Some(who.as_str());
        if own_kind && !own_profile_key {
            return Err("someone else's own state");
        }
        if !own_profile_key && mine < levels.needed(&m.kind, m.state_key.is_some()) {
            return Err("level too low for this kind");
        }
        if m.kind == LEVELS {
            if m.state_key.as_deref() != Some("") {
                return Err("levels need an empty key");
            }
            let new: Levels = serde_json::from_slice(&m.body).map_err(|_| "bad levels")?;
            if !levels.change_ok(&new, &who, mine) {
                return Err("level change not allowed");
            }
        }
        let mut target = None;
        if m.kind == REDACTION {
            let r: Redacts = serde_json::from_slice(&m.body).map_err(|_| "bad redaction")?;
            if let Some((_, raw)) = self.db.get_msg(gh, &r.redacts).map_err(|_| "store")? {
                let t: StoredMsg = serde_json::from_slice(&raw).map_err(|_| "store")?;
                if user_of(&t.from) != who && mine < levels.redact {
                    return Err("may only delete own messages");
                }
                target = Some(t);
            } else if mine < levels.redact {
                // Not here yet: remember it only from someone allowed to
                // delete anything (we can't check the author yet).
                return Err("deleted message not found");
            }
            let c = self.chats.get_mut(gh).ok_or("no chat")?;
            if target.is_none() {
                c.room.redacted.push_back(r.redacts.clone());
                if c.room.redacted.len() > REDACTED_MEMORY {
                    c.room.redacted.pop_front();
                }
            }
        }
        let c = self.chats.get_mut(gh).ok_or("no chat")?;
        if c.room.redacted.contains(&m.id) {
            m.body.clear();
            m.redacted = true;
        }
        let raw = serde_json::to_vec(&*m).map_err(|_| "store")?;
        let Some(n) = self.db.add_msg(gh, &m.id, &raw).map_err(|_| "store")? else { return Ok(false) };
        m.n = n;
        if let Some(mut t) = target
            && !t.redacted {
                t.body.clear();
                t.redacted = true;
                let raw = serde_json::to_vec(&t).map_err(|_| "store")?;
                self.db.put_msg(gh, &t.id, &raw).map_err(|_| "store")?;
                if let Some(k) = &t.state_key {
                    let key = skey(&t.kind, k);
                    if c.room.state.get(&key).is_some_and(|s| s.id == t.id) {
                        c.room.state.insert(key, t.clone());
                    }
                }
            }
        c.room.apply_state(m);
        Ok(true)
    }

    /// Someone's message arrived (already proven to be from `m.from`).
    pub(crate) fn receive_event(&mut self, gh: &[u8], mut m: StoredMsg, ev: &mut Vec<Event>) {
        let chat = hex(gh);
        match self.accept(gh, &mut m) {
            Err(why) => ev.push(Event::RuleBroken { chat, by: m.from.clone(), what: why.to_string() }),
            Ok(false) => {}
            Ok(true) => {
                let _ = self.save();
                if m.kind == REDACTION
                    && let Ok(r) = serde_json::from_slice::<Redacts>(&m.body) {
                        ev.push(Event::Redacted { chat: chat.clone(), id: r.redacts, by: m.from.clone() });
                    }
                ev.push(Event::Message {
                    chat,
                    id: m.id,
                    from: m.from,
                    ts: m.ts,
                    kind: m.kind,
                    body: m.body,
                    state_key: m.state_key,
                });
            }
        }
    }

    /// Typing / read marks.
    pub(crate) fn receive_ephemeral(&mut self, gh: &[u8], from: &str, kind: &str, body: &[u8], ev: &mut Vec<Event>) {
        let chat = hex(gh);
        let Some(c) = self.chats.get_mut(gh) else { return };
        match kind {
            TYPING => {
                if let Ok(t) = serde_json::from_slice::<Typing>(body) {
                    ev.push(Event::Typing { chat, from: from.to_string(), on: t.on });
                }
            }
            RECEIPT => {
                if let Ok(r) = serde_json::from_slice::<Receipt>(body) {
                    let user = user_of(from).to_string();
                    c.room.read.insert(user.clone(), (r.id.clone(), now()));
                    let _ = self.save();
                    ev.push(Event::ReadMark { chat, user, id: r.id });
                }
            }
            _ => {}
        }
    }

    /// Join/leave lines for one change, made the same on every phone.
    /// Returns who came in / went out against the room's rules.
    /// `left_by_choice`: users who asked to leave (no warning for those).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn membership_events(
        &mut self,
        gh: &[u8],
        before: &BTreeSet<String>,
        after: &BTreeSet<String>,
        left_by_choice: &BTreeSet<String>,
        committer: &str,
        epoch: u64,
        ev: &mut Vec<Event>,
    ) -> Broken {
        let chat = hex(gh);
        let mut broken = Broken::default();
        let Some(c) = self.chats.get(gh) else { return broken };
        let levels = c.room.levels();
        let by = user_of(committer).to_string();
        let mine = levels.user(&by);
        let mut lines = vec![];
        for u in after.difference(before) {
            if mine < levels.invite {
                ev.push(Event::RuleBroken { chat: chat.clone(), by: committer.to_string(), what: format!("added {u} without the level to invite") });
                broken.added.push(u.clone());
            }
            lines.push((u.clone(), "join"));
        }
        for u in before.difference(after) {
            if *u != by && !left_by_choice.contains(u) && mine < levels.kick {
                ev.push(Event::RuleBroken { chat: chat.clone(), by: committer.to_string(), what: format!("removed {u} without the level to remove") });
                broken.removed.push(u.clone());
            }
            lines.push((u.clone(), "leave"));
        }
        for (u, what) in lines {
            let mut seed = b"burumy member v0".to_vec();
            seed.extend_from_slice(gh);
            seed.extend_from_slice(&epoch.to_be_bytes());
            seed.extend_from_slice(u.as_bytes());
            seed.extend_from_slice(what.as_bytes());
            let Ok(h) = self.sha(&seed) else { continue };
            // Leaving by choice (own "remove me", or a will): by themselves.
            let who = if what == "leave" && left_by_choice.contains(&u) { u.as_str() } else { by.as_str() };
            let body = serde_json::to_vec(&serde_json::json!({ "membership": what, "by": who })).unwrap_or_default();
            let m = StoredMsg {
                n: 0,
                id: hex(&h[..16]),
                from: committer.to_string(),
                ts: now(),
                kind: MEMBER.to_string(),
                body,
                state_key: Some(u.clone()),
                epoch,
                redacted: false,
            };
            let Ok(raw) = serde_json::to_vec(&m) else { continue };
            if let Ok(Some(_)) = self.db.add_msg(gh, &m.id, &raw) {
                if let Some(c) = self.chats.get_mut(gh) {
                    c.room.apply_state(&m);
                }
                ev.push(Event::Message { chat: chat.clone(), id: m.id, from: m.from, ts: m.ts, kind: m.kind, body: m.body, state_key: m.state_key });
            }
        }
        let _ = self.save();
        broken
    }

    /// Old messages from my other phone: rebuild room state from them too.
    pub(crate) fn state_from_history(&mut self, gh: &[u8], list: &[StoredMsg]) {
        if let Some(c) = self.chats.get_mut(gh) {
            for m in list {
                c.room.apply_state(m);
            }
        }
    }

    /// Check, keep and send one message (state if `state_key` is Some).
    pub(crate) async fn send_event(&mut self, gh: &[u8], kind: &str, state_key: Option<&str>, body: &[u8]) -> Result<String> {
        let id = hex(&self.provider.rand().random_vec(16).map_err(mls)?);
        let c = self.chats.get(gh).ok_or(Error::NoChat)?;
        let epoch = c.mls.epoch().as_u64();
        // A state change I make after seeing the current one must win over
        // it on every phone, even within the same second: go past its clock.
        let mut ts = if state_key.is_none() { now().saturating_sub(crate::clock_back()) } else { now() };
        if let Some(old) = state_key.and_then(|k| c.room.state.get(&skey(kind, k)))
            && old.epoch == epoch {
                ts = ts.max(old.ts + 1);
            }
        let mut m = StoredMsg {
            n: 0,
            id: id.clone(),
            from: self.identity(),
            ts,
            kind: kind.to_string(),
            body: body.to_vec(),
            state_key: state_key.map(str::to_string),
            epoch,
            redacted: false,
        };
        self.accept(gh, &mut m).map_err(Error::Other)?;
        self.save()?;
        let app = AppMsg::Data { id: id.clone(), ts, kind: kind.to_string(), body: body.to_vec(), state_key: m.state_key.clone() };
        self.send_app(gh, &app).await?;
        Ok(id)
    }

    async fn send_ephemeral(&mut self, id: &str, kind: &str, body: Vec<u8>) -> Result<()> {
        let (gh, _) = self.chat(id)?;
        self.commit(&gh, Op::CommitPending, vec![]).await?;
        self.send_app(&gh, &AppMsg::Ephemeral { kind: kind.to_string(), body }).await
    }

    // ---- public room API ----

    /// Set room state (name, photo, topic, levels …): newest wins.
    pub async fn send_state(&mut self, id: &str, kind: &str, key: &str, body: &[u8]) -> Result<String> {
        let (gh, _) = self.chat(id)?;
        self.commit(&gh, Op::CommitPending, vec![]).await?;
        self.send_event(&gh, kind, Some(key), body).await
    }

    /// Current state for (kind, key).
    pub fn state(&self, id: &str, kind: &str, key: &str) -> Result<Option<StoredMsg>> {
        Ok(self.chat(id)?.1.room.state.get(&skey(kind, key)).cloned())
    }

    /// All current room state.
    pub fn state_all(&self, id: &str) -> Result<Vec<StoredMsg>> {
        Ok(self.chat(id)?.1.room.state.values().cloned().collect())
    }

    pub fn levels(&self, id: &str) -> Result<Levels> {
        Ok(self.chat(id)?.1.room.levels())
    }

    pub fn creator(&self, id: &str) -> Result<String> {
        Ok(self.chat(id)?.1.room.creator.clone())
    }

    /// Delete a message for everyone (mine, or anyone's with the level).
    pub async fn redact(&mut self, id: &str, msg_id: &str) -> Result<String> {
        let body = serde_json::to_vec(&serde_json::json!({ "redacts": msg_id })).map_err(mls)?;
        self.send(id, REDACTION, &body).await
    }

    /// "I read up to this message" (sent to the chat, not kept in history).
    pub async fn mark_read(&mut self, id: &str, msg_id: &str) -> Result<()> {
        let (gh, _) = self.chat(id)?;
        let me = self.user.clone();
        // Silent ping guard (500명 검수 CW6): a read mark goes only for a
        // message the screen shows (not a reaction / edit / delete of a
        // message that may not even exist), and only when it moved. Else
        // each invisible poke while my chat is open would send a mark back.
        let Some(msg_id) = self.shown_at_or_before(id, msg_id)? else { return Ok(()) };
        let msg_id = msg_id.as_str();
        if self.chats.get(&gh).and_then(|c| c.room.read.get(&me)).is_some_and(|(m, _)| m == msg_id) {
            return Ok(());
        }
        if let Some(c) = self.chats.get_mut(&gh) {
            c.room.read.insert(me, (msg_id.to_string(), now()));
        }
        self.save()?;
        let body = serde_json::to_vec(&Receipt { id: msg_id.to_string() }).map_err(mls)?;
        self.send_ephemeral(id, RECEIPT, body).await
    }

    /// The newest message at or before `msg_id` that shows as a bubble.
    fn shown_at_or_before(&self, id: &str, msg_id: &str) -> Result<Option<String>> {
        let Some(m) = self.message(id, msg_id)? else { return Ok(None) };
        let shown = |m: &StoredMsg| {
            if m.state_key.is_some() || m.redacted || m.kind == "m.reaction" || m.kind == REDACTION || m.kind == MEMBER {
                return false;
            }
            let rel = serde_json::from_slice::<serde_json::Value>(&m.body)
                .ok()
                .and_then(|v| v.get("m.relates_to").and_then(|r| r.get("rel_type")).and_then(|t| t.as_str()).map(String::from));
            !matches!(rel.as_deref(), Some("m.replace") | Some("m.annotation"))
        };
        if shown(&m) {
            return Ok(Some(m.id));
        }
        Ok(self.history(id, m.n, 200)?.into_iter().rev().find(|x| shown(x)).map(|x| x.id))
    }

    /// user -> (last read message id, when I learned it).
    pub fn read_marks(&self, id: &str) -> Result<BTreeMap<String, (String, u64)>> {
        Ok(self.chat(id)?.1.room.read.clone())
    }

    pub async fn typing(&mut self, id: &str, on: bool) -> Result<()> {
        let body = serde_json::to_vec(&Typing { on }).map_err(mls)?;
        self.send_ephemeral(id, TYPING, body).await
    }

    /// Send something to ONE phone in this chat ("user/device"), sealed to
    /// it only and signed with my chat key (e.g. call keys, key requests).
    pub async fn send_to_device(&mut self, id: &str, to: &str, kind: &str, body: &[u8]) -> Result<()> {
        let (gh, c) = self.chat(id)?;
        let q = c.roster.get(to).cloned().ok_or(Error::Other("no such phone in this chat"))?;
        let mid = hex(&self.provider.rand().random_vec(16).map_err(mls)?);
        let sig = self.signer.sign(&direct_text(&gh, to, &mid, kind, body)).map_err(mls)?;
        let s = Sealed::Direct { gh, from: self.identity(), id: mid, kind: kind.to_string(), body: body.to_vec(), sig };
        self.queue(&q, &s, None)?;
        self.save()?;
        self.flush().await;
        Ok(())
    }

    /// A to-device message arrived: check it's signed by that phone's key in
    /// this chat.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn receive_direct(&mut self, gh: &[u8], from: String, id: String, kind: String, body: Vec<u8>, sig: Vec<u8>, ev: &mut Vec<Event>) {
        let Some(c) = self.chats.get(gh) else { return };
        let Some(m) = c.mls.members().find(|m| identity::ident_of(m.credential.serialized_content()) == from) else { return };
        let me = self.identity();
        let ok = self
            .provider
            .crypto()
            .verify_signature(SignatureScheme::ED25519, &direct_text(gh, &me, &id, &kind, &body), &m.signature_key, &sig)
            .is_ok();
        if ok && kind == crate::joins::ADMKEY {
            // Kept inside (never shown to the app).
            self.take_admin_key(gh, &from, &body);
            return;
        }
        if ok {
            ev.push(Event::ToDevice { chat: hex(gh), from, kind, body });
        }
    }
}

/// For tests only: a phone that skips its own rule checks, to prove the
/// OTHER phones still refuse what it sends.
#[cfg(feature = "test-hooks")]
impl<D: DsApi> Device<D> {
    #[doc(hidden)]
    pub async fn send_unchecked(&mut self, id: &str, kind: &str, state_key: Option<&str>, body: &[u8]) -> Result<String> {
        let (gh, _) = self.chat(id)?;
        let mid = hex(&self.provider.rand().random_vec(16).map_err(mls)?);
        let app = AppMsg::Data { id: mid.clone(), ts: now(), kind: kind.to_string(), body: body.to_vec(), state_key: state_key.map(str::to_string) };
        self.send_app(&gh, &app).await?;
        Ok(mid)
    }
    /// Audit (v3 검수): a message with a made-up send time.
    #[doc(hidden)]
    pub async fn send_at_for_test(&mut self, id: &str, kind: &str, body: &[u8], ts: u64) -> Result<String> {
        let (gh, _) = self.chat(id)?;
        let mid = hex(&self.provider.rand().random_vec(16).map_err(mls)?);
        let app = AppMsg::Data { id: mid.clone(), ts, kind: kind.to_string(), body: body.to_vec(), state_key: None };
        self.send_app(&gh, &app).await?;
        Ok(mid)
    }
    #[doc(hidden)]
    pub async fn remove_unchecked(&mut self, id: &str, user: &str) -> Result<()> {
        let (gh, c) = self.chat(id)?;
        let leaves: Vec<LeafNodeIndex> =
            c.mls.members().filter(|m| user_of(&identity::ident_of(m.credential.serialized_content())) == user).map(|m| m.index).collect();
        self.commit(&gh, Op::Remove(leaves), vec![]).await?;
        Ok(())
    }
    /// Audit (v3 검수): a member sends a bare MLS proposal to remove someone
    /// else (no commit), as a modified app could.
    #[doc(hidden)]
    pub async fn propose_remove_for_test(&mut self, id: &str, user: &str) -> Result<()> {
        let (gh, _) = self.chat(id)?;
        let me = self.identity();
        let c = self.chats.get_mut(&gh).ok_or(Error::NoChat)?;
        let leaf = c
            .mls
            .members()
            .find(|m| user_of(&identity::ident_of(m.credential.serialized_content())) == user)
            .map(|m| m.index)
            .ok_or(Error::Other("no such member"))?;
        let (msg, _) = c.mls.propose_remove_member(&self.provider, &self.signer, leaf).map_err(mls)?;
        let targets: Vec<QueueRef> = c.roster.iter().filter(|(i, _)| **i != me).map(|(_, q)| q.clone()).collect();
        let bytes = msg.to_bytes().map_err(mls)?;
        // My own copy of the proposal stays pending; drop it so I can go on.
        c.mls.clear_pending_proposals(self.provider.storage()).map_err(mls)?;
        self.queue_spread(&targets, &Sealed::Mls { gh: gh.clone(), msg: bytes }, None)?;
        self.save()?;
        self.flush().await;
        Ok(())
    }
    /// Audit (v3 검수): add a phone from a raw join card (skipping the
    /// phone-book check), as a modified app could.
    #[doc(hidden)]
    pub async fn add_card_unchecked(&mut self, id: &str, ident: &str, card: &[u8], intro: QueueRef) -> Result<()> {
        use openmls::prelude::tls_codec::Deserialize as _;
        let (gh, _) = self.chat(id)?;
        let kp = KeyPackageIn::tls_deserialize_exact(card)
            .map_err(mls)?
            .validate(self.provider.crypto(), ProtocolVersion::Mls10)
            .map_err(mls)?;
        self.commit(&gh, Op::Add(vec![kp]), vec![(ident.to_string(), intro)]).await
    }
}
