// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! The engine's one door to the network: [`Transport`].
//!
//! Everything Burumy does (chats, polls, streaks, cards, calls, links …) is
//! written against this trait. Only `transport/matrix/` may talk to Matrix;
//! a later `transport/mls/` (our own server + MLS, RFC 9420) implements the
//! same trait and the app above does not change. See docs/TRANSPORT.md.
//!
//! Rules for this file (so an MLS engine can implement it):
//! 1. No Matrix type appears here. Ids are our own string newtypes.
//! 2. App data (the ~70 Burumy kinds: messages, polls, cards …) is carried as
//!    `{kind, content}` JSON. The transport never reads `content`; it only
//!    encrypts, delivers and stores it.
//! 3. Each device is its own member/identity ([`DeviceId`]); messages are
//!    encrypted to devices.
//! 4. New things arrive through [`Transport::next_batch`] as events, and
//!    membership changes are ordinary events of kind [`kinds::MEMBER`].
//! 5. The server is not assumed to know who is in a room: member lists come
//!    from [`Transport::members`], which a transport may answer from its own
//!    local (encrypted) group state.
//!
//! Draft 1 (2026-11-28). Methods are grouped the same way as the doc.
#![allow(async_fn_in_trait)]

use std::{collections::BTreeMap, fmt, path::Path};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;

// ---------------------------------------------------------------------------
// Ids. Burumy keeps the user-visible forms it has today ("@name:server",
// "!room:server", "$event"), whatever the transport underneath. A transport
// may use any other id inside and map at its edge.
// ---------------------------------------------------------------------------

macro_rules! id_type {
    ($name:ident, $owned:ident, $first:expr, $what:expr) => {
        #[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);
        /// Same type; kept so older code that said "Owned…" still reads well.
        pub type $owned = $name;

        impl $name {
            /// Checks the shape with the same rules as always (the id
            /// rules of the message format, see crate::format).
            pub fn parse(s: impl AsRef<str>) -> Result<Self> {
                let s = s.as_ref();
                crate::format::check_id($first, s)
                    .map_err(|e| anyhow::anyhow!("bad {}: {e}", $what))?;
                Ok(Self(s.to_owned()))
            }
            pub fn as_str(&self) -> &str {
                &self.0
            }
            /// "@name:server" → "server" (empty when there is none).
            pub fn server_name(&self) -> &str {
                self.0.split_once(':').map(|(_, s)| s).unwrap_or("")
            }
            /// For ids that came from the transport itself (already checked).
            pub(crate) fn from_trusted(s: &str) -> Self {
                Self(s.to_owned())
            }
            /// Shared with no extra cost: an id is a plain string.
            pub fn to_owned(&self) -> Self {
                self.clone()
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Debug::fmt(&self.0, f)
            }
        }
        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }
        impl std::ops::Deref for $name {
            type Target = str;
            fn deref(&self) -> &str {
                &self.0
            }
        }
        impl TryFrom<&str> for $name {
            type Error = anyhow::Error;
            fn try_from(s: &str) -> Result<Self> {
                Self::parse(s)
            }
        }
        impl TryFrom<String> for $name {
            type Error = anyhow::Error;
            fn try_from(s: String) -> Result<Self> {
                Self::parse(&s)
            }
        }
    };
}

id_type!(RoomId, OwnedRoomId, '!', "room id");
id_type!(UserId, OwnedUserId, '@', "user id");
id_type!(EventId, OwnedEventId, '$', "event id");

impl UserId {
    /// "@name:server" → "name".
    pub fn localpart(&self) -> &str {
        let s = &self.0[1..];
        s.split_once(':').map(|(n, _)| n).unwrap_or(s)
    }
}

/// One device of one account. Every device is its own member in a chat and
/// gets its own copy of each key (Matrix: Olm/Megolm; MLS: one leaf).
pub type DeviceId = String;

// ---------------------------------------------------------------------------
// Names of the kinds the transport itself understands. All other kinds are
// app data and pass through untouched.
// ---------------------------------------------------------------------------
pub mod kinds {
    /// Text, photos, files … (`content.msgtype`, `content.body`, relations
    /// in `content["m.relates_to"]`). App data: the transport only carries it.
    pub const MESSAGE: &str = "m.room.message";
    /// Reaction (`m.relates_to.rel_type = "m.annotation"`). App data.
    pub const REACTION: &str = "m.reaction";
    /// Membership change. State, key = the member's user id.
    /// `{ "membership": "join"|"invite"|"leave"|"ban"|"knock",
    ///    "displayname"?, "avatar_url"?, "reason"? }`
    pub const MEMBER: &str = "m.room.member";
    /// Room name `{name}`, about `{topic}`, photo `{url}` (state, key "").
    pub const NAME: &str = "m.room.name";
    pub const TOPIC: &str = "m.room.topic";
    pub const AVATAR: &str = "m.room.avatar";
    /// First event of a room: `{ "type"?: room kind, creator … }`.
    pub const CREATE: &str = "m.room.create";
    /// Who may do what: see [`super::Levels`].
    pub const LEVELS: &str = "m.room.power_levels";
    /// Who may join: `{ "join_rule": "invite"|"public"|"knock" }`.
    pub const JOIN_RULE: &str = "m.room.join_rules";
    /// Pinned messages `{ "pinned": [event ids] }`.
    pub const PINNED: &str = "m.room.pinned_events";
    /// A deleted message (transport-level delete: content removed for all).
    pub const REDACTION: &str = "m.room.redaction";
    /// A message this device could not open (yet).
    pub const LOCKED: &str = "m.room.encrypted";
}

/// One thing that happened in a chat, already decrypted when possible.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    pub id: EventId,
    pub room: RoomId,
    pub sender: UserId,
    /// Sending device, when the transport knows it (encrypted events).
    pub sender_device: Option<DeviceId>,
    /// Server (or sender, for MLS) time in ms since 1970.
    pub ts: u64,
    pub kind: String,
    /// Some(..) for room state (latest value per (kind, key) wins).
    pub state_key: Option<String>,
    pub content: Value,
    /// Travelled end-to-end encrypted (opened or not).
    pub encrypted: bool,
    /// Could not be opened yet (key not here): `kind` is then
    /// [`kinds::LOCKED`] and the app shows a lock.
    pub locked: bool,
    /// Deleted for everyone ([`Transport::redact`]); content is empty.
    pub redacted: bool,
    /// The whole event as JSON in the shape the engine has always parsed
    /// (`{event_id, sender, origin_server_ts, type, content, unsigned …}`).
    /// Lets old parsing code move over unchanged; an MLS transport builds
    /// the same shape from the fields above.
    pub json: Value,
    /// The same JSON as text (cheap to share), for the typed readers in
    /// [`crate::format`].
    pub raw: std::sync::Arc<str>,
}

impl Event {
    /// Builds the event from its whole JSON (`{event_id, sender,
    /// origin_server_ts, type, state_key?, content, unsigned}`).
    pub fn from_json(
        room: &str,
        json: Value,
        encrypted: bool,
        locked: bool,
        sender_device: Option<DeviceId>,
    ) -> Self {
        let s = |k: &str| json[k].as_str().unwrap_or_default().to_owned();
        Event {
            id: EventId(s("event_id")),
            room: RoomId(room.to_owned()),
            sender: UserId(s("sender")),
            sender_device,
            ts: json["origin_server_ts"].as_u64().unwrap_or(0),
            kind: s("type"),
            state_key: json["state_key"].as_str().map(str::to_owned),
            content: json["content"].clone(),
            encrypted,
            locked,
            redacted: json["unsigned"]["redacted_because"].is_object(),
            raw: json.to_string().into(),
            json,
        }
    }

    /// Same as [`Event::from_json`] when the JSON text is already at hand.
    pub fn from_raw(
        room: &str,
        raw: &str,
        encrypted: bool,
        locked: bool,
        sender_device: Option<DeviceId>,
    ) -> Self {
        let json: Value = serde_json::from_str(raw).unwrap_or(Value::Null);
        let mut e = Self::from_json(room, json, encrypted, locked, sender_device);
        e.raw = raw.into();
        e
    }

    /// Read as a typed message-format event (text, photo, edit …).
    pub fn typed(&self) -> Result<crate::format::AnySyncTimelineEvent> {
        crate::format::Raw::<crate::format::AnySyncTimelineEvent>::from_json_string(self.raw.to_string())
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .deserialize()
            .map_err(|e| anyhow::anyhow!("{e}"))
    }

    /// The whole JSON (a copy), in the shape old parsing code expects.
    pub fn parsed(&self) -> Result<Value> {
        Ok(self.json.clone())
    }

    /// The whole JSON, but only when it can be trusted as Burumy data:
    /// it came end-to-end encrypted, or it is room structure (state, a
    /// delete) that is never encrypted.
    pub fn trusted_json(&self) -> Option<&Value> {
        if self.encrypted {
            return Some(&self.json);
        }
        (self.state_key.is_some() || self.kind == kinds::REDACTION).then_some(&self.json)
    }
}

/// A private message to specific devices (not stored in any chat):
/// poll votes to the maker, key requests, erase requests, signals.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeviceMessage {
    pub sender: UserId,
    pub sender_device: Option<DeviceId>,
    pub kind: String,
    pub content: Value,
    /// Only encrypted ones are acted on.
    pub encrypted: bool,
    /// `{sender, type, content}` as the engine has always read it.
    pub json: Value,
}

/// Where a room stands for me.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Membership {
    Joined,
    Invited,
    Knocked,
    Left,
    Banned,
}

impl Membership {
    pub const ALL: [Membership; 5] = [
        Membership::Joined,
        Membership::Invited,
        Membership::Knocked,
        Membership::Left,
        Membership::Banned,
    ];
}

/// Everything new since the last [`Transport::next_batch`].
#[derive(Clone, Debug, Default)]
pub struct Batch {
    /// New timeline + state events per joined room, oldest first.
    pub rooms: BTreeMap<RoomId, Vec<Event>>,
    /// Rooms I was invited to in this batch (with the invite's own events).
    pub invited: BTreeMap<RoomId, Vec<Event>>,
    /// Rooms I left or was removed from.
    pub left: Vec<RoomId>,
    pub to_device: Vec<DeviceMessage>,
    /// Who is typing now, per room (replaces the previous list).
    pub typing: BTreeMap<RoomId, Vec<UserId>>,
    /// New phones of mine that came in with my ID and a password: (phone,
    /// 0 normal / 1 hide / 2 delete password).
    pub phones_joined: Vec<(String, u8)>,
    /// (A PC) my phone said "lock now".
    pub lock_now: bool,
    /// My phone took this device out: sign out and wipe.
    pub unlinked: bool,
}

/// What a room is like, as this device knows it right now (local, fast).
#[derive(Clone, Debug, Default)]
pub struct RoomInfo {
    /// The room's own name (None when it has none).
    pub name: Option<String>,
    pub topic: Option<String>,
    /// Room photo address (public, not encrypted), if any.
    pub avatar_url: Option<String>,
    /// The people a 1:1 chat is with (empty for groups).
    pub direct_targets: Vec<UserId>,
    /// Room owners (who made it).
    pub creators: Vec<UserId>,
    pub joined_count: u64,
    pub invited_count: u64,
    pub membership: Option<Membership>,
    /// "invite", "public", "knock", "restricted" … (None: not known yet).
    pub join_rule: Option<String>,
    /// New messages I have not read (counted on this device).
    pub unread: u64,
    /// Pinned messages, newest pin last.
    pub pinned: Vec<EventId>,
}

/// One person in a room.
#[derive(Clone, Debug)]
pub struct MemberInfo {
    pub user: UserId,
    /// The name they set (in this room, else in their profile).
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub membership: Membership,
    /// Their level in the room ([`i64::MAX`] = room owner above all levels).
    pub level: i64,
    /// When their membership last changed (ms; 0 = not known).
    pub since: u64,
    /// The reason that came with it (a knock's answers, a leave marker).
    pub reason: Option<String>,
}

impl MemberInfo {
    pub fn user_id(&self) -> &UserId {
        &self.user
    }
    pub fn display_name(&self) -> Option<&str> {
        self.display_name.as_deref()
    }
    pub fn membership(&self) -> Membership {
        self.membership
    }
}

/// Who may do what in a room (numbers: 0 member, 50 moderator, 100 owner).
/// Same meaning as today's power levels; an MLS server keeps it in the
/// group's own (signed) state and checks it on every commit.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Levels {
    /// Room owners (Matrix room v12 creators): above every level.
    #[serde(skip)]
    pub owners: Vec<String>,
    #[serde(default)]
    pub users: BTreeMap<String, i64>,
    #[serde(default)]
    pub users_default: i64,
    /// Per kind (app kinds too: who may post a poll, a card …).
    #[serde(default)]
    pub events: BTreeMap<String, i64>,
    #[serde(default)]
    pub events_default: i64,
    #[serde(default = "fifty")]
    pub state_default: i64,
    #[serde(default = "fifty")]
    pub invite: i64,
    #[serde(default = "fifty")]
    pub kick: i64,
    #[serde(default = "fifty")]
    pub ban: i64,
    #[serde(default = "fifty")]
    pub redact: i64,
    /// Fields we don't model yet, kept as they were.
    #[serde(flatten)]
    pub other: BTreeMap<String, Value>,
}
fn fifty() -> i64 {
    50
}

/// One of my logged-in devices.
#[derive(Clone, Debug)]
pub struct DeviceInfo {
    pub id: DeviceId,
    pub name: String,
    /// Last time the server saw it (ms), 0 if unknown.
    pub last_seen_ms: u64,
    /// Checked with an emoji check or the recovery key.
    pub verified: bool,
}

/// One of someone's devices with its key fingerprint (advanced view).
#[derive(Clone, Debug)]
pub struct PeerDeviceInfo {
    pub id: DeviceId,
    pub name: String,
    /// Identity key fingerprint, base64.
    pub key: String,
    pub verified: bool,
}

/// A file on the server. `Encrypted` holds the file's key (its JSON:
/// `{url, key, iv, hashes, v}`); only people who got that JSON inside an
/// encrypted message can open the file.
#[derive(Clone, Debug, PartialEq)]
pub enum MediaRef {
    Encrypted(Value),
    /// A public file address (profile / room photos).
    Plain(String),
}

impl MediaRef {
    /// From a message's `{"file": {...}}` or `{"url": "..."}` JSON.
    pub fn from_source_json(v: &Value) -> Option<Self> {
        if v["file"].is_object() {
            return Some(MediaRef::Encrypted(v["file"].clone()));
        }
        v["url"].as_str().map(|u| MediaRef::Plain(u.to_owned()))
    }
}

/// A public group or channel in the server's list.
#[derive(Clone, Debug, Default)]
pub struct PublicRoom {
    pub id: Option<RoomId>,
    pub name: Option<String>,
    pub topic: Option<String>,
    /// Its main public address ("#name:server").
    pub alias: Option<String>,
    pub avatar_url: Option<String>,
    pub members: u64,
    /// The room kind mark from its creation ("…channel").
    pub room_type: Option<String>,
    /// "public", "knock", …
    pub join_rule: String,
}

/// One channel post's counts (MLS feeds, read on this phone).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FeedStat {
    /// (emoji, count, my reaction's id), most first.
    pub reactions: Vec<(String, u32, Option<String>)>,
    pub views: u64,
    pub comments: u64,
}

/// A comment under a channel post. The writer signs it and followers
/// check the signature; the server only holds a sealed blob.
#[derive(Clone, Debug, PartialEq)]
pub struct FeedComment {
    /// Its number under the post (for deleting).
    pub n: u64,
    pub sender: String,
    /// Written at (ms).
    pub ts: u64,
    pub text: String,
    pub mine: bool,
    /// I may delete it (mine, or I run the channel).
    pub can_delete: bool,
    /// "known" (same key as before), "new" (first time seen), "changed"
    /// (their key changed: warn) or "unchecked" (key not found).
    pub key: String,
}

/// A post a public channel put on its web page (공개 글 검색).
#[derive(Clone, Debug, PartialEq)]
pub struct PublicPostHit {
    pub address: String,
    pub name: String,
    pub text: String,
    /// ms.
    pub ts: u64,
    pub members: u64,
    pub channel: bool,
}

/// How to make a new room (everything the engine sets at birth).
#[derive(Clone, Debug, Default)]
pub struct NewRoom {
    pub name: Option<String>,
    pub invite: Vec<UserId>,
    /// A 1:1 chat (the invite says so).
    pub direct: bool,
    /// Who may do what at first.
    pub preset: Preset,
    /// End-to-end encryption on from the first event.
    pub encrypted: bool,
    /// Extra fields of the creation event (our room kind marks: channel,
    /// community).
    pub create_content: Option<Value>,
    /// Starting levels that differ from the usual ones (Levels JSON).
    pub levels_override: Option<Value>,
}

/// Starting rights of a new room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preset {
    /// Server default (invite only; I am the owner).
    #[default]
    Default,
    /// Invite only.
    Private,
    /// Invite only, and the people I invite get my level (1:1 chats).
    TrustedPrivate,
}

impl Levels {
    /// A person's level (room owners count as 100).
    pub fn for_user(&self, user: &str) -> i64 {
        if self.owners.iter().any(|o| o == user) {
            return 100;
        }
        self.users.get(user).copied().unwrap_or(self.users_default)
    }
    /// A room owner (above every level).
    pub fn is_owner(&self, user: &str) -> bool {
        self.owners.iter().any(|o| o == user)
    }
    /// The level needed to post one kind of message (not state).
    pub fn for_message(&self, kind: &str) -> i64 {
        self.events.get(kind).copied().unwrap_or(self.events_default)
    }
    /// The level needed to set one kind of room state.
    pub fn for_state(&self, kind: &str) -> i64 {
        self.events.get(kind).copied().unwrap_or(self.state_default)
    }
    pub fn can_send_message(&self, user: &str, kind: &str) -> bool {
        self.for_user(user) >= self.for_message(kind)
    }
    pub fn can_send_state(&self, user: &str, kind: &str) -> bool {
        self.for_user(user) >= self.for_state(kind)
    }
}

/// The network + crypto layer under the Burumy engine.
///
/// Reads answer from this device's encrypted store unless the doc line
/// says "asks the server". Errors are plain text ([`anyhow::Error`]).
pub trait Transport: Clone + Sized + 'static {
    // ----- 1. Opening, account, login ------------------------------------
    /// Opens (or creates) the encrypted local store for one device.
    async fn open(server: &str, data_dir: &Path, store_passphrase: &str) -> Result<Self>;
    /// ID sign-up (no phone/e-mail); `token` = invite code if the server wants one.
    async fn register(&self, username: &str, password: &str, token: Option<&str>) -> Result<()>;
    async fn login(&self, username: &str, password: &str, device_name: &str) -> Result<()>;
    /// QR로 PC 연결: one-time token my phone vouched for.
    async fn login_token(&self, token: &str, device_name: &str) -> Result<()>;
    /// May this ID be taken at sign-up (asks the server; no account
    /// needed)? "" = free, else "reserved_owner" / "reserved_sale" /
    /// "reserved" / "lookalike" / "mark". Servers without the check say "".
    async fn name_check(&self, _id: &str) -> Result<String> {
        Ok(String::new())
    }
    /// QR로 PC 연결 where no server ever holds my keys (MLS). New device,
    /// step 1: a link request to show as a QR (a new one each call).
    async fn link_request(&self) -> Result<String> {
        anyhow::bail!("QR link: not on this server")
    }
    /// New device, step 2 (ask every few seconds): true once my phone
    /// answered the QR and this device is signed in.
    async fn link_finish(&self) -> Result<bool> {
        Ok(false)
    }
    /// My phone, after scanning that QR and my yes: send my identity key to
    /// the new device, sealed to it. `device_name` = the name it will use.
    async fn link_send(&self, qr: &str, device_name: &str) -> Result<()> {
        let _ = (qr, device_name);
        anyhow::bail!("QR link: not on this server")
    }
    /// The same, but the new device never gets the chats in `skip`.
    async fn link_send_skipping(&self, qr: &str, device_name: &str, skip: &[RoomId]) -> Result<()> {
        let _ = skip;
        self.link_send(qr, device_name).await
    }
    /// After the first batch of a new login: this device's keys are made
    /// and published. A brand-new account also makes its identity (signing)
    /// keys; a new device of an old account never replaces them.
    async fn prepare_keys(&self, password: &str) -> Result<()>;
    /// The login to keep in the keychain; [`Transport::restore`] takes it back.
    fn session_json(&self) -> Result<String>;
    async fn restore(&self, session_json: &str) -> Result<()>;
    fn is_logged_in(&self) -> bool;
    fn user_id(&self) -> Option<UserId>;
    fn device_id(&self) -> Option<DeviceId>;
    /// A short-lived proof of who I am for our own small services (call
    /// pass, trust list, links …). They check it with the home server.
    async fn identity_token(&self) -> Result<String>;
    /// Is my account paused, why, until when, my appeal; with `appeal`,
    /// send one (new engine only; None elsewhere).
    async fn standing(&self, _appeal: Option<String>) -> Result<Option<AccountStanding>> {
        Ok(None)
    }
    /// The operator's notice every app shows (maintenance etc.).
    async fn notice(&self) -> Result<Option<ServiceNotice>> {
        Ok(None)
    }
    /// An anonymous call ticket for the call-pass service
    /// ("ct1.<ticket>.<output>"): proves "a Burumy user", not who. None on
    /// engines without tickets (the old one uses `identity_token`).
    async fn call_ticket(&self) -> Result<Option<String>> {
        Ok(None)
    }

    // ----- 2. Live updates -------------------------------------------------
    /// Waits up to `timeout_ms` for anything new and returns it.
    async fn next_batch(&self, timeout_ms: u64) -> Result<Batch>;

    // ----- 3. Rooms (local reads) ------------------------------------------
    /// Rooms I am in / invited to / knocked on / left.
    fn rooms(&self, membership: Membership) -> Vec<RoomId>;
    /// Is this room known on this device at all?
    fn has_room(&self, room: &RoomId) -> bool;
    fn room_info(&self, room: &RoomId) -> Option<RoomInfo>;
    /// The name to show: the room's own name, else made from its members.
    async fn room_display_name(&self, room: &RoomId) -> Option<String>;
    /// Who invited me (only while invited).
    async fn inviter(&self, room: &RoomId) -> Option<UserId>;
    /// Is this a 1:1 chat (marked so by me or by the inviter)?
    async fn is_direct(&self, room: &RoomId) -> Result<bool>;
    /// Is end-to-end encryption on (asks the server if not known yet)?
    async fn is_encrypted(&self, room: &RoomId) -> Result<bool>;
    /// People with one of these memberships, from local state (no server
    /// listing needed).
    async fn members(&self, room: &RoomId, which: &[Membership]) -> Result<Vec<MemberInfo>>;
    /// One person, from local state.
    async fn member(&self, room: &RoomId, user: &UserId) -> Result<Option<MemberInfo>>;
    async fn levels(&self, room: &RoomId) -> Result<Levels>;
    /// Local state value, as the whole event JSON
    /// (`{type, state_key, sender, content, …}`).
    async fn state(&self, room: &RoomId, kind: &str, key: &str) -> Result<Option<Value>>;
    /// All local state values of one kind (whole event JSON each).
    async fn state_all(&self, room: &RoomId, kind: &str) -> Result<Vec<Value>>;
    /// Asks the server for the freshest state content (local may be a sync
    /// behind). None when the server has none.
    async fn state_fresh(&self, room: &RoomId, kind: &str, key: &str) -> Result<Option<Value>>;
    /// Asks the server for every state value of one kind (whole event
    /// JSON each).
    async fn state_all_fresh(&self, room: &RoomId, kind: &str) -> Result<Vec<Value>>;
    /// Events kept on this device for a room, oldest first.
    async fn cached_events(&self, room: &RoomId) -> Result<Vec<Event>>;
    /// One event by id. Asks the server (and opens it).
    async fn event(&self, room: &RoomId, id: &EventId) -> Result<Event>;
    /// Asks the server for the newest `limit` events, newest first.
    async fn latest_from_server(&self, room: &RoomId, limit: u32) -> Result<Vec<Event>>;
    /// Asks the server for up to `limit` older events into the local copy.
    /// Returns true when the start of the chat was reached.
    async fn load_older(&self, room: &RoomId, limit: u16) -> Result<bool>;
    /// The latest "read up to here" mark of one person: (event id, ms).
    async fn read_mark(&self, room: &RoomId, user: &UserId) -> Result<Option<(EventId, u64)>>;
    /// Servers that count unread messages (Matrix) answer None and the
    /// room's `unread` is used. A server that can't (MLS: it never sees
    /// messages) answers this phone's own "read up to here": the newer of
    /// my shown and my private read mark as (event id, ms), `Some(None)`
    /// when I read nothing yet; the engine counts from the messages it holds.
    async fn my_read_upto(&self, _room: &RoomId) -> Option<Option<(EventId, u64)>> {
        None
    }
    /// Our server's helper accounts (channel web page reader, 가입 심사
    /// 도우미) can be room members: true on Matrix. False on MLS, where
    /// nobody without the keys can be in a chat: the admin's phone hands the
    /// web page to the server itself and runs the join helper's rules.
    fn helper_accounts(&self) -> bool {
        true
    }
    /// A join link's public questions (no right answers), read before
    /// asking to join, when the transport keeps them itself (MLS: in the
    /// address card). None = ask the join helper service (Matrix).
    async fn join_questions(&self, _alias: &str) -> Result<Option<Value>> {
        Ok(None)
    }
    /// "Sent as my channel" (310): a proof, made by this phone, that I
    /// speak for `room` at public address `addr` (MLS). None = the server
    /// answers instead (Matrix rule 11).
    async fn speak_proof(&self, _room: &RoomId, _addr: &str) -> Result<Option<Value>> {
        Ok(None)
    }
    /// Checks someone's [speak_proof]. None = ask the server instead.
    async fn check_speak_proof(&self, _room: &RoomId, _addr: &str, _user: &UserId, _proof: &Value) -> Result<Option<bool>> {
        Ok(None)
    }
    /// Channel posts' counts read on this phone (MLS feeds: reactions are
    /// sealed per person, no reaction events), by event id. Showing them
    /// counts my view (once per person). None = not a feed: the
    /// timeline's reaction events count.
    async fn feed_stats(&self, _room: &RoomId, _ids: &[String]) -> Option<BTreeMap<String, FeedStat>> {
        None
    }
    /// Comments under a channel post, oldest first (MLS feeds).
    async fn feed_comments(&self, _room: &RoomId, _post: &str) -> Result<Vec<FeedComment>> {
        anyhow::bail!("comments: not on this server")
    }
    /// Writes a comment under a channel post; returns its number.
    async fn feed_comment(&self, _room: &RoomId, _post: &str, _text: &str) -> Result<u64> {
        anyhow::bail!("comments: not on this server")
    }
    /// Deletes a comment: my own, or anyone's in a channel I run.
    async fn feed_uncomment(&self, _room: &RoomId, _post: &str, _n: u64) -> Result<()> {
        anyhow::bail!("comments: not on this server")
    }
    /// 공개 글 검색 on our own server (posts public channels put on their
    /// web page). None = ask the link service instead (Matrix).
    async fn public_posts(&self, _term: &str) -> Result<Option<Vec<PublicPostHit>>> {
        Ok(None)
    }
    /// Right / wrong per quiz answer for [join_questions] (None per written
    /// question). None = ask the join helper service (Matrix).
    async fn join_check(&self, _alias: &str, _answers: &[String]) -> Result<Option<Vec<Option<bool>>>> {
        Ok(None)
    }

    // ----- 4. Sending into a room -------------------------------------------
    /// Sends app data into a room (end-to-end encrypted when the room is).
    async fn send(&self, room: &RoomId, kind: &str, content: Value) -> Result<EventId>;
    /// Sets room state (latest per (kind, key) wins).
    async fn send_state(&self, room: &RoomId, kind: &str, key: &str, content: Value) -> Result<EventId>;
    /// Deletes a message for everyone.
    async fn redact(&self, room: &RoomId, id: &EventId, reason: Option<&str>) -> Result<()>;
    /// "Read up to here": `public` false = only my own devices learn it.
    async fn mark_read(&self, room: &RoomId, id: &EventId, public: bool) -> Result<()>;
    async fn typing(&self, room: &RoomId, on: bool) -> Result<()>;

    // ----- 5. Changing a room -------------------------------------------------
    async fn create_room(&self, new: NewRoom) -> Result<RoomId>;
    /// New end-to-end encrypted 1:1 chat with one person, marked as 1:1
    /// for my other devices too.
    async fn create_dm(&self, with: &UserId) -> Result<RoomId>;
    async fn join(&self, room: &RoomId) -> Result<()>;
    /// `reason` travels with the leave (e.g. our "invites blocked" marker).
    async fn leave(&self, room: &RoomId, reason: Option<&str>) -> Result<()>;
    /// Drops a room I left from this device.
    async fn forget(&self, room: &RoomId) -> Result<()>;
    async fn invite(&self, room: &RoomId, user: &UserId) -> Result<()>;
    async fn kick(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()>;
    async fn ban(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()>;
    async fn unban(&self, room: &RoomId, user: &UserId) -> Result<()>;
    /// Sets one person's level (0 member, 50 admin, 100 owner, -1 muted).
    async fn set_level(&self, room: &RoomId, user: &UserId, level: i64) -> Result<()>;
    async fn set_name(&self, room: &RoomId, name: &str) -> Result<()>;
    async fn set_topic(&self, room: &RoomId, topic: &str) -> Result<()>;
    /// Room photo (public): uploads it; None removes it.
    async fn set_room_photo(&self, room: &RoomId, photo: Option<(&str, Vec<u8>)>) -> Result<()>;
    /// Pins / unpins a message for everyone.
    async fn pin(&self, room: &RoomId, id: &EventId, on: bool) -> Result<()>;

    // ----- 6. Private messages to devices ----------------------------------
    // (send_to_devices below)

    // ----- 7. My account and devices -----------------------------------------
    async fn devices(&self) -> Result<Vec<DeviceInfo>>;
    /// Logs other devices of mine out (needs my password again).
    async fn log_out_devices(&self, ids: &[DeviceId], password: &str) -> Result<()>;
    async fn change_password(&self, old: &str, new: &str) -> Result<()>;
    /// Ends this device's login.
    async fn logout(&self) -> Result<()>;
    /// Deletes my whole account (12-03, new engine only): I leave every
    /// chat and the server forgets my ID, phones and profile. `password` =
    /// my log-in password when one is set.
    async fn delete_account(&self, _password: &str) -> Result<()> {
        anyhow::bail!("deleting the account is not available here")
    }
    /// Quiet close (account password, Eric 12-04, new engine only): a
    /// will in every chat, my other devices out, the server told when the
    /// account ends; then this device forgets the account. `fast` = test
    /// builds' switch (days become seconds).
    async fn quiet_close(&self, _fast: bool) -> Result<()> {
        anyhow::bail!("quiet close is not available here")
    }

    /// People I blocked (their messages and invitations do not reach me).
    async fn blocked(&self) -> Vec<String>;
    async fn block(&self, user: &UserId, on: bool) -> Result<()>;
    /// My settings that live in my account (all my devices and our server
    /// read them), from this device's copy.
    async fn my_data(&self, kind: &str) -> Result<Option<Value>>;
    /// The same, asking the server (the local copy may be a sync behind).
    async fn my_data_fresh(&self, kind: &str) -> Result<Option<Value>>;
    async fn set_my_data(&self, kind: &str, content: Value) -> Result<()>;
    /// "아이디로 못 찾게" where our own server keeps the phone book (MLS);
    /// on Matrix the privacy setting in my account does it.
    async fn set_id_hidden(&self, _on: bool) -> Result<()> {
        Ok(())
    }
    /// My find code for my QR code / invite link ("" = none needed).
    async fn my_find_code(&self) -> String {
        String::new()
    }
    /// A find code that came with someone's QR code or invite link.
    async fn remember_find(&self, _user: &UserId, _code: &str) -> Result<()> {
        Ok(())
    }
    /// My-data is end-to-end between my own devices (no server reads it).
    fn my_data_private(&self) -> bool {
        false
    }
    /// Chats kept off my PCs ("PC에서 숨기기"; MLS only).
    async fn pc_hidden(&self) -> Result<Vec<RoomId>> {
        Ok(vec![])
    }
    async fn set_pc_hidden(&self, room: &RoomId, on: bool) -> Result<()> {
        let _ = (room, on);
        anyhow::bail!("not on this server")
    }
    /// "PC 지금 잠그기" from a phone.
    async fn lock_my_pcs(&self) -> Result<()> {
        anyhow::bail!("not on this server")
    }
    /// My PCs (device ids).
    async fn my_pcs(&self) -> Result<Vec<String>> {
        Ok(vec![])
    }
    /// Phone notifications through our push gateway; the server sends only
    /// the message id, never text or names.
    async fn set_push(&self, gateway_url: &str, pushkey: &str, app_id: &str) -> Result<()>;
    /// A chat's notifications are off.
    async fn room_muted(&self, room: &RoomId) -> bool;
    async fn set_room_muted(&self, room: &RoomId, on: bool) -> Result<()>;
    /// Tells our server's operators about a message (with the words the
    /// person chose to report).
    async fn report(&self, room: &RoomId, id: &EventId, text: &str) -> Result<()>;

    // ----- 8. Profile, people, public names -----------------------------------
    async fn my_display_name(&self) -> Result<Option<String>>;
    async fn set_display_name(&self, name: Option<&str>) -> Result<()>;
    /// My photo (public, on the server).
    async fn my_avatar(&self) -> Result<Option<Vec<u8>>>;
    /// Uploads my photo; None takes it off.
    async fn set_my_avatar(&self, photo: Option<(&str, Vec<u8>)>) -> Result<()>;
    /// Someone's public photo address.
    async fn avatar_url_of(&self, user: &UserId) -> Result<Option<String>>;
    /// Extra public profile fields (about me, birthday when public).
    async fn profile_field_of(&self, user: &UserId, key: &str) -> Result<Option<Value>>;
    /// Sets (Some) or removes (None) one of my public profile fields.
    async fn set_profile_field(&self, key: &str, value: Option<Value>) -> Result<()>;
    /// People search on the server: (user, shown name).
    async fn search_users(&self, term: &str, limit: u32) -> Result<Vec<(UserId, Option<String>)>>;
    /// "#name:server" free?
    async fn alias_available(&self, alias: &str) -> Result<bool>;
    async fn resolve_alias(&self, alias: &str) -> Result<RoomId>;
    async fn create_alias(&self, alias: &str, room: &RoomId) -> Result<()>;
    async fn remove_alias(&self, alias: &str) -> Result<()>;
    /// Shown in (or taken out of) the server's public list.
    async fn set_listed(&self, room: &RoomId, listed: bool) -> Result<()>;
    async fn public_rooms(&self, term: &str, limit: u32) -> Result<Vec<PublicRoom>>;
    /// Joins by public address. The error text says why when refused.
    async fn join_alias(&self, alias: &str) -> Result<RoomId>;
    /// Asks to come in (room id or address); `reason` = join answers.
    async fn knock(&self, room_or_alias: &str, reason: Option<String>) -> Result<RoomId>;

    // ----- 10. Files ----------------------------------------------------------
    /// Encrypts on this device and uploads. Returns the file's key JSON.
    async fn upload_encrypted(&self, data: Vec<u8>) -> Result<Value>;
    /// Uploads a file WITHOUT encryption (public pages: a channel's web
    /// post photo). Returns its public address.
    async fn upload_plain(&self, mime: &str, data: Vec<u8>) -> Result<String>;
    /// Downloads (and decrypts). `cache`: keep a copy in the local store.
    async fn download(&self, file: &MediaRef, cache: bool) -> Result<Vec<u8>>;
    /// Drops the kept copy of a file.
    async fn forget_download(&self, file: &MediaRef) -> Result<()>;
    /// Kept copies: biggest single file and how long an unopened copy stays.
    async fn set_media_keep(&self, max_file: Option<u64>, keep_secs: Option<u64>) -> Result<()>;

    // ----- 11. This device only -------------------------------------------------
    /// Inside the encrypted local store; never leaves the phone.
    async fn local_get(&self, key: &[u8]) -> Result<Option<Vec<u8>>>;
    async fn local_set(&self, key: &[u8], value: Vec<u8>) -> Result<()>;
    async fn local_remove(&self, key: &[u8]) -> Result<()>;
    /// Wipes this device's copy of one chat's messages.
    async fn clear_local_room(&self, room: &RoomId) -> Result<()>;
    /// The id of the server-side key backup in use (None: no backup).
    async fn key_backup_id(&self) -> Option<String>;
    /// Removes one chat's keys from that backup.
    async fn drop_room_backup(&self, room: &RoomId, backup_id: &str) -> Result<()>;

    // ----- 9. Keys, trust, recovery -----------------------------------------
    /// (my identity key, this device's key), base64, to compare by hand.
    async fn my_keys(&self) -> (String, String);
    /// This device is checked (emoji check or 대화 복구 키).
    async fn this_device_verified(&self) -> bool;
    async fn user_verified(&self, user: &UserId) -> Result<bool>;
    async fn peer_devices(&self, user: &UserId) -> Result<Vec<PeerDeviceInfo>>;
    /// Starts an emoji check with another person. Returns its id (flow).
    async fn request_check(&self, user: &UserId) -> Result<String>;
    async fn accept_check(&self, user: &UserId, flow: &str) -> Result<()>;
    async fn start_emoji(&self, user: &UserId, flow: &str) -> Result<()>;
    /// The 7 emoji ("🐶 Dog" …) once both sides are ready.
    async fn check_emoji(&self, user: &UserId, flow: &str) -> Result<Option<Vec<String>>>;
    /// I say they match. True when the check is done on both sides.
    async fn confirm_check(&self, user: &UserId, flow: &str) -> Result<bool>;
    /// "incoming", "waiting", "starting", "emoji", "confirmed", "done",
    /// "cancelled" or "gone".
    async fn check_state(&self, user: &UserId, flow: &str) -> Result<String>;
    async fn cancel_check(&self, user: &UserId, flow: &str) -> Result<()>;
    /// Turns the 대화 복구 키 on; returns the key to show once.
    async fn enable_recovery(&self) -> Result<String>;
    async fn recover(&self, key: &str) -> Result<()>;
    fn has_recovery(&self) -> bool;
    /// 대화 백업 (우리 서버, 암호화; new engine). None: not on this server.
    async fn history_backup(&self) -> Result<Option<crate::HistoryBackup>> {
        Ok(None)
    }
    async fn set_history_backup(&self, _on: bool) -> Result<()> {
        anyhow::bail!("history backup is not on this server")
    }
    async fn history_backup_now(&self) -> Result<usize> {
        anyhow::bail!("history backup is not on this server")
    }
    /// Log-in by password (new engine): keep a sealed copy for this kind
    /// of password (0 normal, 1 hide, 2 delete) on the server, or remove
    /// it (None). Servers that log in by password themselves: nothing to do.
    async fn set_login_password(&self, _kind: u8, _password: Option<&str>) -> Result<()> {
        Ok(())
    }
    /// Chats a phone logged in with that kind of password must not get.
    async fn set_login_skip(&self, _kind: u8, _skip: &[RoomId]) -> Result<()> {
        Ok(())
    }
    /// Is this my log-in password? (None: this server can't tell here.)
    async fn login_password_is(&self, _password: &str) -> Option<bool> {
        None
    }
    /// Opens a room's old messages from the backup (after recovery).
    async fn download_room_keys(&self, room: &RoomId) -> Result<()>;
    /// Encrypted to every device of one person. Returns (devices, failed);
    /// (0, 0) when the person has no devices.
    async fn send_to_devices(&self, user: &UserId, kind: &str, content: &Value) -> Result<(usize, usize)>;
}

/// The transport this build uses. One per build, chosen at compile time
/// (no runtime cost, no second code path in the app).
#[cfg(not(feature = "mls-active"))]
pub type Active = matrix::MatrixTransport;
/// Hidden switch for trying the app on our own server + MLS.
#[cfg(feature = "mls-active")]
pub type Active = mls::MlsTransport;

pub mod matrix;
#[cfg(feature = "mls")]
pub mod mls;
pub mod room;
pub use room::Room;

/// My account's standing (operator pause and appeal).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AccountStanding {
    pub paused: bool,
    /// 0 = for good (when paused).
    pub until: u64,
    pub why: String,
    /// "" none · "open" · "rejected" · "accepted" · "shortened".
    pub appeal: String,
    pub answer: String,
    /// When a new appeal may be sent (0 = now).
    pub appeal_after: u64,
}

/// The operator's notice for every app (empty text = none).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ServiceNotice {
    pub text: String,
    /// "info" or "maint".
    pub kind: String,
    pub until: u64,
}
