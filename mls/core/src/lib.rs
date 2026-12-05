// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Burumy MLS engine, app side (milestone 1 skeleton).
//!
//! One phone (device) is one MLS member. A chat (1:1 or group) is one MLS
//! group; a 1:1 is just a group with my phones and the other person's phones.
//! The crypto is OpenMLS (RFC 9420) on libcrux; nothing here invents crypto,
//! it only decides what goes where. See docs/DESIGN.md.
//!
//! What the server sees, per step:
//! - send: a mailbox number + a stamp + a sealed envelope (no sender, no
//!   chat id: the chat handle is inside the seal);
//! - change (add/remove): the chat's random handle and epoch number, nothing
//!   about who was added or removed;
//! - add someone: that the person's phones were looked up in the phone book
//!   and that a sealed envelope went to their first-contact mailbox.
use std::collections::{BTreeMap, HashMap};

use burumy_mls_proto::*;
use burumy_mls_proto::cert_payload;
use openmls::prelude::*;
use openmls::prelude::tls_codec::{Deserialize as _, Serialize as _};
use openmls_basic_credential::SignatureKeyPair;
use openmls_traits::{
    OpenMlsProvider,
    crypto::OpenMlsCrypto,
    random::OpenMlsRand,
    signatures::Signer,
    types::{HashType, HpkeAeadType, HpkeCiphertext, HpkeConfig, HpkeKdfType, HpkeKemType, SignatureScheme},
};
use serde::{Deserialize, Serialize};

mod ds;
pub mod room;
pub mod media;
mod push;
mod myphones;
pub mod login;
mod profile;
mod find;
pub mod channel;
mod call;
pub mod invites;
pub mod histbackup;
pub mod privacy;
pub mod pcguard;
mod local;
pub mod report;
pub mod joins;
pub mod will;
pub use media::{MediaRef, MediaUpload};
pub use room::{RoomEvent, Levels};
pub mod identity;
pub mod store;
pub use store::{Db, StoreError};
use store::{BurumyProvider, MlsStore, NS_APP, NS_MLS};
pub use ds::{DsApi, DsErr};
#[cfg(feature = "http")]
pub use ds::HttpDs;

/// The one MLS suite we use: X-Wing (ML-KEM-768 + X25519, post-quantum
/// hybrid) for keys, ChaCha20-Poly1305, SHA-256, Ed25519 signatures.
/// Signatures are not post-quantum yet (no standard PQ MLS signature suite
/// with a mature implementation); recorded attacks can't read old chats,
/// which is the "harvest now, decrypt later" risk that matters most.
pub const SUITE: Ciphersuite = Ciphersuite::MLS_256_XWING_CHACHA20POLY1305_SHA256_Ed25519;
/// Seal for envelopes going into mailboxes (same X-Wing KEM).
const SEAL: HpkeConfig = HpkeConfig(HpkeKemType::XWingKemDraft6, HpkeKdfType::HkdfSha256, HpkeAeadType::ChaCha20Poly1305);
const SEAL_INFO: &[u8] = b"burumy envelope v0";
/// Label for the change-counter ("turn") key, exported from the chat's secrets.
const TURN_LABEL: &str = "burumy ds turn v0";
/// Envelopes are padded to a multiple of this, so sizes say less.
const PAD: usize = 256;
/// Cards put in the phone book at a time.
const KEY_PACKAGES: usize = 20;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("server: {0}")]
    Ds(#[from] DsErr),
    #[error("mls: {0}")]
    Mls(String),
    #[error("no such chat")]
    NoChat,
    /// Their identity key changed: check the safety number, then `accept_new_key`.
    #[error("identity key of {0} changed")]
    IdentityChanged(String),
    #[error("store: {0}")]
    Store(#[from] StoreError),
    #[error("{0}")]
    Other(&'static str),
    /// Log-in by password: wrong; tries left before the server locks it.
    #[error("wrong password ({0} tries left)")]
    WrongPassword(u32),
}
pub type Result<T> = std::result::Result<T, Error>;
/// No answer, or a server-side hiccup: worth trying again later.
fn is_transient(e: &DsErr) -> bool {
    e.code == 0 || e.code == 429 || e.code >= 500
}
fn mls<E: std::fmt::Debug>(e: E) -> Error {
    Error::Mls(format!("{e:?}"))
}

/// A chat, as the app sees it: the hex of its random handle.
pub type ChatId = String;

/// What `sync` found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// I was added to a chat.
    Joined { chat: ChatId },
    /// An admin asked me to follow their channel (see `channel_invites`).
    ChannelInvited { channel: String },
    /// A message. `from` is "user/device", proven by the sender's MLS
    /// signature. `id` is the same on every phone (made by the sender);
    /// `ts` is the sender's clock (seconds), so only a hint.
    /// `state_key` Some = room state (see room.rs).
    Message { chat: ChatId, id: String, from: String, ts: u64, kind: String, body: Vec<u8>, state_key: Option<String> },
    /// A message was deleted for everyone (its body is gone from history).
    Redacted { chat: ChatId, id: String, by: String },
    /// Someone is typing (or stopped).
    Typing { chat: ChatId, from: String, on: bool },
    /// `user` read up to message `id`.
    ReadMark { chat: ChatId, user: String, id: String },
    /// Something sent to this phone only.
    ToDevice { chat: ChatId, from: String, kind: String, body: Vec<u8> },
    /// A phone broke the chat's rules (levels). Its message was dropped, or
    /// (for adds/removes, which can't be undone) this is a warning.
    RuleBroken { chat: ChatId, by: String, what: String },
    /// A new post in a channel I follow (`channel` = its id).
    ChannelPost { channel: String, seq: u64, id: String, from: String, ts: u64, kind: String, body: Vec<u8> },
    /// My data (`my_data` / `my_chat_data` key) changed on another phone of mine.
    MyDataChanged { key: String },
    /// Someone was added or removed.
    MembersChanged { chat: ChatId },
    /// I was removed from a chat.
    Removed { chat: ChatId },
    /// (A PC) my phone said "lock now": show the lock screen.
    LockNow,
    /// (Any device) my phone took this device out: sign out and wipe.
    Unlinked,
    /// A person's identity key is not the one I saw before (new phone setup,
    /// or someone pretending). Compare the safety number before trusting.
    IdentityChanged { user: String },
    /// A phone in this chat has no valid certificate from its person's key.
    /// Shown as a red warning; messages from it are not shown.
    IdentityProblem { chat: ChatId, member: String },
    /// Old messages arrived from my other phone (new phone setup).
    HistoryArrived { chat: ChatId, count: usize },
    /// I refused to join a chat (a phone in it failed the identity check, or
    /// a person I had verified changed key).
    JoinRefused { reason: String },
    /// A new phone of mine came in with my ID and password (login.rs).
    /// `kind` 0 normal, 1 hide password, 2 delete password: the app warns
    /// me, and for 2 erases what the delete password erases.
    PhoneJoined { device: String, kind: u8 },
    /// Someone typed my account password at a log-in screen (Eric 12-04
    /// "틀린 척하고 조용히 닫기"): this phone should quietly close the
    /// account now (`quiet_close`) and forget it.
    CloseOrdered,
}

/// What a new phone needs from my existing phone to become "me" (step 4
/// carries it over a QR code + encrypted channel). Secret: never log it.
pub struct LinkSecret {
    pub user: String,
    uik_private: Vec<u8>,
    uik_public: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
struct Pin {
    #[serde(with = "b64")]
    uik: Vec<u8>,
    verified: bool,
}
enum PinState {
    New,
    Same,
    Changed { verified: bool },
}

/// Undo a change a changed app made against the room's rules: the one who
/// made it goes out, those it put out come back, those it let in go out.
#[derive(Clone, Serialize, Deserialize)]
struct Heal {
    #[serde(with = "b64")]
    gh: Vec<u8>,
    breaker: String,
    back: Vec<String>,
    out: Vec<String>,
}

/// A big welcome letter still to fetch from the file store.
#[derive(Clone, Serialize, Deserialize)]
struct WaitingWelcome {
    #[serde(with = "b64")]
    gh: Vec<u8>,
    at: media::MediaRef,
    tries: u32,
    /// The chat's letters that came before the welcome could be fetched.
    #[serde(default)]
    held: Vec<Vec<u8>>,
}

/// Inside the seal (only the receiving phone can open it).
#[derive(Serialize, Deserialize)]
enum Sealed {
    Welcome {
        #[serde(with = "b64")]
        gh: Vec<u8>,
        #[serde(with = "b64")]
        welcome: Vec<u8>,
        roster: Vec<(String, QueueRef)>,
        /// The adder's copy of room state (name, levels …). The joiner has
        /// to trust it (see DESIGN.md "known limits").
        #[serde(default)]
        room: Option<room::RoomData>,
    },
    Mls {
        #[serde(with = "b64")]
        gh: Vec<u8>,
        #[serde(with = "b64")]
        msg: Vec<u8>,
    },
    /// A welcome too big for one envelope (big groups: the tree and the
    /// address list grow with every phone). The full `Welcome` sits,
    /// encrypted, in the file store; only this small pointer is sealed.
    WelcomeAt {
        #[serde(with = "b64")]
        gh: Vec<u8>,
        at: media::MediaRef,
    },
    /// A chat change too big for one envelope (adding many people to a
    /// big group): the MLS message itself sits, encrypted, in the file
    /// store. Same trust as `Mls`: the MLS layer checks it.
    MlsAt {
        #[serde(with = "b64")]
        gh: Vec<u8>,
        at: media::MediaRef,
    },
    /// From my existing phone to my new phone (after the QR scan): my
    /// identity key, and where to say "done".
    Link {
        user: String,
        device: String,
        #[serde(with = "b64")]
        uik_sk: Vec<u8>,
        #[serde(with = "b64")]
        uik_pub: Vec<u8>,
        reply: QueueRef,
    },
    /// New phone -> existing phone: "I'm set up, add me to our chats".
    /// Signed with the identity key (only my phones have it).
    LinkDone {
        device: String,
        #[serde(with = "b64")]
        sig: Vec<u8>,
    },
    /// New phone (logged in by password) -> my existing phones: "add me".
    /// Signed with the identity key; `kind` says which password opened it.
    PhoneJoin {
        device: String,
        kind: u8,
        ts: u64,
        #[serde(with = "b64")]
        sig: Vec<u8>,
    },
    /// "I lost all my phones; please put my new phone in this chat instead
    /// of these old ones." Signed with my identity key.
    Rejoin {
        #[serde(with = "b64")]
        gh: Vec<u8>,
        user: String,
        device: String,
        drop: Vec<String>,
        #[serde(with = "b64")]
        sig: Vec<u8>,
        /// Lets friends put the new phone in without using an invite.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ask: Option<Ask>,
    },
    /// To one phone only (to-device), signed with the sender's chat key.
    Direct {
        #[serde(with = "b64")]
        gh: Vec<u8>,
        from: String,
        id: String,
        kind: String,
        #[serde(with = "b64")]
        body: Vec<u8>,
        #[serde(with = "b64")]
        sig: Vec<u8>,
    },
    /// Private channel: "let me follow" (to the channel's request box),
    /// signed with my identity key; keys go to `inbox`.
    ChannelJoin {
        user: String,
        #[serde(with = "b64")]
        secret: Vec<u8>,
        inbox: QueueRef,
        ts: u64,
        #[serde(with = "b64")]
        sig: Vec<u8>,
    },
    /// "Follow my channel" from one of its admins (to each phone's intro
    /// box), signed with the admin's identity key.
    ChannelInvite {
        from: String,
        to: String,
        link: String,
        name: String,
        ts: u64,
        #[serde(with = "b64")]
        sig: Vec<u8>,
    },
    /// Private channel: all its keys so far (newest last), signed with the
    /// channel's write key (to a follower's inbox).
    ChannelKeys {
        #[serde(with = "b64")]
        feed: Vec<u8>,
        #[serde(with = "b64s")]
        keys: Vec<Vec<u8>>,
        #[serde(with = "b64")]
        sig: Vec<u8>,
    },
    /// "Let me in" through a group's address or invite code (to its join
    /// box), signed with my identity key (joins.rs).
    GroupJoin {
        user: String,
        code: String,
        answers: Vec<String>,
        ts: u64,
        #[serde(with = "b64")]
        sig: Vec<u8>,
        /// Asking to follow a channel: where its keys go once let in.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        inbox: Option<QueueRef>,
        /// So letting me in uses none of the admin's invites.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ask: Option<Ask>,
    },
    /// Existing phone -> new phone: old messages of one chat, signed with
    /// the identity key.
    History {
        #[serde(with = "b64")]
        gh: Vec<u8>,
        #[serde(with = "b64")]
        msgs: Vec<u8>,
        #[serde(with = "b64")]
        sig: Vec<u8>,
    },
}

fn link_done_text(user: &str, device: &str) -> Vec<u8> {
    let mut v = b"burumy link done v0".to_vec();
    v.extend_from_slice(format!("{user}/{device}").as_bytes());
    v
}
fn rejoin_text(gh: &[u8], user: &str, device: &str, drop: &[String]) -> Vec<u8> {
    let mut v = b"burumy rejoin v0".to_vec();
    v.extend_from_slice(gh);
    for s in std::iter::once(&format!("{user}/{device}")).chain(drop.iter()) {
        v.extend_from_slice(&(s.len() as u32).to_be_bytes());
        v.extend_from_slice(s.as_bytes());
    }
    v
}

/// What the recovery backup holds (sealed with a key from the recovery code).
#[derive(Serialize, Deserialize, PartialEq)]
struct Backup {
    user: String,
    #[serde(with = "b64")]
    uik_sk: Vec<u8>,
    #[serde(with = "b64")]
    uik_pub: Vec<u8>,
    chats: Vec<(String, Vec<(String, QueueRef)>)>,
    /// History backup key (histbackup.rs; empty = off).
    #[serde(default, with = "b64")]
    hist: Vec<u8>,
}

fn history_text(gh: &[u8], msgs: &[u8]) -> Vec<u8> {
    let mut v = b"burumy history v0".to_vec();
    v.extend_from_slice(gh);
    v.extend_from_slice(&(msgs.len() as u64).to_be_bytes());
    v.extend_from_slice(msgs);
    v
}
/// Old messages sent to a new phone, per chat (newest ones).
const HISTORY_FOR_NEW_PHONE: u32 = 500;
/// History envelope size limit (under the server's MAX_BLOB after sealing).
const HISTORY_CHUNK: usize = 120 * 1024;
/// A welcome bigger than this goes through the file store (the sealed
/// envelope must stay under the server's MAX_BLOB, ~4/3 for base64).
const WELCOME_INLINE: usize = 150 * 1024;
/// Biggest welcome we fetch (300 phones is ~1.5 MB).
const WELCOME_MAX: u64 = 16 * 1024 * 1024;
/// How many fetch tries for a big welcome before giving up.
const WELCOME_TRIES: u32 = 20;
/// New phones per roster note.
const ROSTER_PART: usize = 40;
/// New phones per change (each card is ~3 KB inside the change itself).
const ADDS_PER_CHANGE: usize = 40;

/// A new phone waiting to be linked: show `qr` and scan it with your
/// existing phone (Settings > Devices > Link).
pub struct LinkRequest {
    provider: BurumyProvider,
    mailbox: Mailbox,
    pub qr: String,
}

/// What a new device says it is (in its link QR).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    Phone,
    /// A PC or a browser: chats kept off my PCs stay off it.
    Pc,
}

impl LinkKind {
    fn letter(self) -> char {
        match self {
            LinkKind::Phone => 'p',
            LinkKind::Pc => 'c',
        }
    }
}

/// A link QR is good for this long after the new device made it (the new
/// device makes a fresh one every 2 minutes).
pub const LINK_QR_SECS: u64 = 180;
/// Clocks of two phones may differ a little.
const LINK_QR_SKEW: u64 = 120;
/// How many answered link QRs a phone remembers.
const LINKS_USED_KEEP: usize = 64;

/// A scanned link QR, read before anything is sent (the app shows the
/// kind and asks first).
pub struct LinkQr {
    pub kind: LinkKind,
    /// When the new device made it (its clock).
    pub made: u64,
    card: MediaRef,
}

impl LinkQr {
    /// Reads `burumy-link:v2:...`; refuses other texts and QRs made more
    /// than `LINK_QR_SECS` ago (an old photo or screenshot of one).
    pub fn read(qr: &str, now: u64) -> std::result::Result<LinkQr, &'static str> {
        let bad = "not a link QR";
        let v2 = qr.trim().strip_prefix("burumy-link:v2:").ok_or(bad)?;
        let mut it = v2.split('.');
        let (Some(b), Some(size), Some(kind), Some(made), None) = (it.next(), it.next(), it.next(), it.next(), it.next()) else {
            return Err(bad);
        };
        let b = base64::Engine::decode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, b).map_err(|_| bad)?;
        let size: u64 = size.parse().map_err(|_| bad)?;
        if b.len() != 96 || size > MEDIA_CHUNK as u64 {
            return Err(bad);
        }
        let kind = match kind {
            "p" => LinkKind::Phone,
            "c" => LinkKind::Pc,
            _ => return Err(bad),
        };
        let made: u64 = made.parse().map_err(|_| bad)?;
        if made > now + LINK_QR_SKEW || now > made + LINK_QR_SECS + LINK_QR_SKEW {
            return Err("link QR expired");
        }
        let card = MediaRef { id: b[..32].to_vec(), key: b[32..64].to_vec(), sha256: b[64..].to_vec(), size };
        Ok(LinkQr { kind, made, card })
    }
}

/// Inside an MLS application message (only chat members can read it).
#[derive(Serialize, Deserialize)]
enum AppMsg {
    /// "Write to me here from now on": my private mailbox.
    Hello { queue: QueueRef },
    /// First-contact mailboxes of phones just added (until their Hello).
    Roster { entries: Vec<(String, QueueRef)> },
    /// App data: the transport carries `kind` + `body` as they are.
    Data {
        id: String,
        ts: u64,
        kind: String,
        #[serde(with = "b64")]
        body: Vec<u8>,
        /// Some = room state (name, photo, levels …): latest per (kind, key) wins.
        #[serde(default)]
        state_key: Option<String>,
    },
    /// Not kept anywhere: typing, read marks.
    Ephemeral {
        kind: String,
        #[serde(with = "b64")]
        body: Vec<u8>,
    },
}

/// A message kept in the phone's history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredMsg {
    /// Local order number in this chat.
    #[serde(skip)]
    pub n: i64,
    pub id: String,
    pub from: String,
    pub ts: u64,
    pub kind: String,
    #[serde(with = "b64")]
    pub body: Vec<u8>,
    /// Room state key (None = normal message).
    #[serde(default)]
    pub state_key: Option<String>,
    /// Chat epoch it was sent in (orders state changes the same on every phone).
    #[serde(default)]
    pub epoch: u64,
    /// Deleted for everyone: body is empty.
    #[serde(default)]
    pub redacted: bool,
}

/// One of my mailboxes, with its secrets.
struct Mailbox {
    r: QueueRef,
    auth: SignatureKeyPair,
    hpke_sk: Vec<u8>,
    after: u64,
}

struct Chat {
    mls: MlsGroup,
    /// "user/device" -> where to write to that phone.
    roster: BTreeMap<String, QueueRef>,
    /// Messages from a later epoch than ours, waiting for the change first.
    later: Vec<Vec<u8>>,
    /// Room state, read marks, creator (room.rs).
    room: room::RoomData,
}

/// One phone.
pub struct Device<D: DsApi> {
    pub user: String,
    pub device: String,
    ds: D,
    provider: BurumyProvider,
    db: Db,
    signer: SignatureKeyPair,
    /// My identity key (the same on all my phones): Ed25519 (secret, public).
    uik: (Vec<u8>, Vec<u8>),
    cred: CredentialWithKey,
    intro: Mailbox,
    private: Mailbox,
    chats: HashMap<Vec<u8>, Chat>,
    /// New phone names I sent a link to and wait for.
    pending_links: Vec<String>,
    /// Phones of mine that said "done" and still need adding to chats.
    links_todo: Vec<String>,
    /// Chats a new phone of mine must not get: (phone, chat ids). Set when
    /// it was linked while chats were hidden or erased on this phone.
    link_skip: Vec<(String, Vec<ChatId>)>,
    /// Link QRs (their card ids) this phone already answered: each QR
    /// lets one device in, once.
    links_used: Vec<Vec<u8>>,
    /// Big welcome letters (left in the file store) still to fetch:
    /// (chat, where, tries). Kept across a broken connection.
    welcome_waiting: Vec<WaitingWelcome>,
    /// Rule-breaking changes this phone undoes (it is the room's first
    /// admin present).
    heal_todo: Vec<Heal>,
    /// (A PC) the newest "lock now" already followed (ms).
    pc_lock_seen: u64,
    /// Big chat changes still to fetch from the file store.
    mls_waiting: Vec<WaitingWelcome>,
    /// Events found while doing something else (e.g. during a change retry).
    held: Vec<Event>,
    /// Chats where I should commit waiting proposals (someone left).
    commits_todo: Vec<Vec<u8>>,
    /// (chat, user, new device, old devices to drop) from Rejoin requests.
    rejoin_todo: Vec<(Vec<u8>, String, Vec<String>)>,
    /// Recovery code secret (if turned on) and what was last backed up.
    recovery: Option<Vec<u8>>,
    backed_up: Vec<u8>,
    /// When the backup was last put up (refreshed every BACKUP_REFRESH_SECS
    /// so the server doesn't delete it while I still use the app).
    backed_up_at: u64,
    /// Call-ticket key I pinned and my unused tickets (call.rs).
    call_pin: Vec<u8>,
    call_stock: Vec<(Vec<u8>, Vec<u8>)>,
    /// Channel day-pass key I pinned and my passes (call.rs).
    pass_pin: Vec<u8>,
    passes: Vec<ChanPass>,
    /// Invite-pass key I pinned and my unspent invite passes (invites.rs).
    inv_pin: Vec<u8>,
    inv_passes: Vec<ChanPass>,
    /// Our-server history backup (histbackup.rs).
    hist: histbackup::HistState,
    /// Password log-in copies to keep on the server (login.rs) and what
    /// was last put up.
    login_keys: Vec<login::LoginKey>,
    login_put: Vec<u8>,
    /// Channels I follow.
    subs: Vec<channel::Sub>,
    /// Earlier private mailboxes still read until the time given (rotation).
    old_private: Vec<(Mailbox, u64)>,
    /// Chats still to be told my new mailbox (rotation in progress).
    rotate_todo: Vec<ChatId>,
    /// When my mailbox changes by itself next (0 = not planned yet).
    next_rotate: u64,
    /// Auto change every this many days (0 = off; engine sets it per run).
    rotate_days: u64,
    /// One-time cards used up by joining chats since the last batch went
    /// in the phone book (a new batch goes in at half, see publish_cards).
    cards_used: u32,
    /// Wake-up bytes for my mailboxes (set again on new ones).
    wake: Vec<u8>,
    /// Push gateway's public key: wake bytes are sealed to it per mailbox,
    /// so the delivery server only stores ciphertext.
    wake_key: Vec<u8>,
    /// Chats I asked to join (chat id, when), until I'm in or it's stale.
    asked: Vec<(String, u64)>,
    /// Chats someone else put me in, waiting for my yes (chat id, who, when).
    /// Until then my phone says nothing in them (no Hello).
    invites: Vec<(String, String, u64)>,
    /// Chats I expect to be put back in (after recovery): no question.
    expect: Vec<(String, u64)>,
    /// A chat change waiting for (or holding) the server's turn. Written
    /// before asking, so a phone that dies mid-change can finish it.
    inflight: Option<Inflight>,
    /// Envelopes not yet handed to the server, oldest first.
    outbox: Vec<Outgoing>,
    /// Time blur window for this run (not saved): SPREAD_MS, 0 = off.
    spread_ms: u64,
    /// When the server got the envelope being read now (0 = unknown).
    arrived: u64,
    /// Take the sender's clock as is (only the in-page test world, whose
    /// friends send last week's messages on purpose).
    trust_sender_clock: bool,
}

/// A message's own time may be this far from when the server got it
/// (seconds); further off, the server's time counts (a changed app can't
/// date a message a month back, or slip past the edit window).
pub const CLOCK_SLACK: u64 = 600;

/// Time blur is on by default; the server tests (feature test-hooks) turn
/// it off unless a test asks for it, so they needn't wait.
const DEFAULT_SPREAD_MS: u64 = if cfg!(feature = "test-hooks") { 0 } else { SPREAD_MS };

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn unhex(s: &str) -> Option<Vec<u8>> {
    (0..s.len()).step_by(2).map(|i| s.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect()
}
/// Test page only (`test-clock`): seconds my next messages say they were
/// sent before now. Always 0 in app builds.
#[cfg(feature = "test-clock")]
static CLOCK_BACK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
#[cfg(feature = "test-clock")]
pub fn set_clock_back(secs: u64) {
    CLOCK_BACK.store(secs, std::sync::atomic::Ordering::SeqCst);
}
pub(crate) fn clock_back() -> u64 {
    #[cfg(feature = "test-clock")]
    return CLOCK_BACK.load(std::sync::atomic::Ordering::SeqCst);
    #[cfg(not(feature = "test-clock"))]
    0
}

fn now() -> u64 {
    web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn now_ms() -> u64 {
    web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Time blur (step 11): one message to many phones goes out spread over
/// this long, in random order, so the server can't tell "these mailboxes
/// got a letter at the same moment = one chat". One phone gets it at once.
pub const SPREAD_MS: u64 = 2000;

/// A chat letter can wait for at most this many changes it hasn't seen yet.
const MAX_EPOCHS_AHEAD: u64 = 64;
/// At most this many letters wait per chat (oldest dropped first).
const MAX_WAITING_LETTERS: usize = 1000;

/// Where a "user/device" id splits.
pub fn user_of(identity: &str) -> &str {
    identity.split('/').next().unwrap_or(identity)
}

/// 20 random bytes as 32 letters/digits in 8 groups (Crockford base32).
fn recovery_code(rk: &[u8]) -> String {
    const A: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let mut bits = 0u32;
    let mut n = 0;
    let mut out = String::new();
    for b in rk {
        bits = (bits << 8) | *b as u32;
        n += 8;
        while n >= 5 {
            n -= 5;
            out.push(A[((bits >> n) & 31) as usize] as char);
        }
    }
    out.as_bytes().chunks(4).map(|c| std::str::from_utf8(c).unwrap_or_default()).collect::<Vec<_>>().join("-")
}
fn parse_recovery_code(code: &str) -> Option<Vec<u8>> {
    const A: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let mut bits = 0u32;
    let mut n = 0;
    let mut out = vec![];
    for ch in code.chars().filter(|c| !c.is_whitespace() && *c != '-') {
        let ch = match ch.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        };
        let v = A.iter().position(|a| *a as char == ch)? as u32;
        bits = (bits << 5) | v;
        n += 5;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    (out.len() == 20).then_some(out)
}

fn open_with(p: &BurumyProvider, mb: &Mailbox, blob: &[u8]) -> Option<Sealed> {
    open_raw(p, &mb.hpke_sk, &mb.r.qid, blob)
}
fn open_raw(p: &BurumyProvider, hpke_sk: &[u8], qid: &[u8], blob: &[u8]) -> Option<Sealed> {
    let ct = HpkeCiphertext::tls_deserialize_exact(blob).ok()?;
    let p = p.crypto().hpke_open(SEAL, &ct, hpke_sk, SEAL_INFO, qid).ok()?;
    let n = u32::from_be_bytes(p.get(..4)?.try_into().ok()?) as usize;
    serde_json::from_slice(p.get(4..4 + n)?).ok()
}

fn group_cfg() -> MlsGroupCreateConfig {
    MlsGroupCreateConfig::builder()
        .ciphersuite(SUITE)
        // Changes (add / remove / key update) are encrypted too, so the
        // server never sees who joined or left.
        .wire_format_policy(PURE_CIPHERTEXT_WIRE_FORMAT_POLICY)
        .use_ratchet_tree_extension(true)
        .padding_size(PAD)
        .sender_ratchet_configuration(SenderRatchetConfiguration::new(20, 1000))
        .max_past_epochs(3)
        .build()
}
fn join_cfg() -> MlsGroupJoinConfig {
    MlsGroupJoinConfig::builder()
        .wire_format_policy(PURE_CIPHERTEXT_WIRE_FORMAT_POLICY)
        .use_ratchet_tree_extension(true)
        .padding_size(PAD)
        .sender_ratchet_configuration(SenderRatchetConfiguration::new(20, 1000))
        .max_past_epochs(3)
        .build()
}

/// What is saved about the phone besides the MLS library's own rows.
#[derive(Serialize, Deserialize)]
struct SavedMailbox {
    r: QueueRef,
    #[serde(with = "b64")]
    auth_pub: Vec<u8>,
    #[serde(with = "b64")]
    hpke_sk: Vec<u8>,
    after: u64,
}
#[derive(Serialize, Deserialize)]
struct SavedChat {
    #[serde(with = "b64")]
    gh: Vec<u8>,
    #[serde(with = "b64")]
    gid: Vec<u8>,
    roster: Vec<(String, QueueRef)>,
    #[serde(with = "b64s")]
    later: Vec<Vec<u8>>,
    #[serde(default)]
    room: room::RoomData,
}
#[derive(Serialize, Deserialize)]
struct Saved {
    user: String,
    device: String,
    #[serde(with = "b64")]
    sign_pub: Vec<u8>,
    #[serde(with = "b64")]
    uik_sk: Vec<u8>,
    #[serde(with = "b64")]
    uik_pub: Vec<u8>,
    intro: SavedMailbox,
    private: SavedMailbox,
    chats: Vec<SavedChat>,
    #[serde(default)]
    pending_links: Vec<String>,
    #[serde(default)]
    links_todo: Vec<String>,
    #[serde(default)]
    link_skip: Vec<(String, Vec<String>)>,
    #[serde(default, with = "b64s")]
    links_used: Vec<Vec<u8>>,
    #[serde(default)]
    welcome_waiting: Vec<WaitingWelcome>,
    #[serde(default)]
    heal_todo: Vec<Heal>,
    #[serde(default)]
    pc_lock_seen: u64,
    #[serde(default)]
    mls_waiting: Vec<WaitingWelcome>,
    #[serde(default)]
    commits_todo: Vec<Vec<u8>>,
    #[serde(default)]
    rejoin_todo: Vec<(Vec<u8>, String, Vec<String>)>,
    #[serde(default)]
    recovery: Option<Vec<u8>>,
    #[serde(default)]
    backed_up: Vec<u8>,
    #[serde(default)]
    backed_up_at: u64,
    #[serde(default)]
    call_pin: Vec<u8>,
    #[serde(default)]
    call_stock: Vec<(Vec<u8>, Vec<u8>)>,
    #[serde(default)]
    pass_pin: Vec<u8>,
    #[serde(default)]
    passes: Vec<ChanPass>,
    #[serde(default)]
    inv_pin: Vec<u8>,
    #[serde(default)]
    inv_passes: Vec<ChanPass>,
    #[serde(default)]
    hist: histbackup::HistState,
    #[serde(default)]
    login_keys: Vec<login::LoginKey>,
    #[serde(default)]
    login_put: Vec<u8>,
    #[serde(default)]
    subs: Vec<channel::Sub>,
    #[serde(default)]
    old_private: Vec<(SavedMailbox, u64)>,
    #[serde(default)]
    rotate_todo: Vec<ChatId>,
    #[serde(default)]
    next_rotate: u64,
    #[serde(default)]
    cards_used: u32,
    #[serde(with = "b64", default)]
    wake: Vec<u8>,
    #[serde(with = "b64", default)]
    wake_key: Vec<u8>,
    #[serde(default)]
    asked: Vec<(String, u64)>,
    #[serde(default)]
    invites: Vec<(String, String, u64)>,
    #[serde(default)]
    expect: Vec<(String, u64)>,
    #[serde(default)]
    inflight: Option<Inflight>,
    #[serde(default)]
    outbox: Vec<Outgoing>,
}

/// A chat change I made: everything needed to finish it after a restart.
#[derive(Clone, Serialize, Deserialize)]
struct Inflight {
    #[serde(with = "b64")]
    gh: Vec<u8>,
    epoch: u64,
    #[serde(with = "b64")]
    key: Vec<u8>,
    #[serde(with = "b64")]
    next_hash: Vec<u8>,
    /// The commit, as sent to everyone.
    #[serde(with = "b64")]
    msg: Vec<u8>,
    /// The Welcome for added phones (empty when nobody is added).
    #[serde(with = "b64", default)]
    welcome: Vec<u8>,
    /// Added phones and their intro mailboxes.
    #[serde(default)]
    intros: Vec<(String, QueueRef)>,
}

/// One sealed-to-be envelope waiting in the outbox.
#[derive(Clone, Serialize, Deserialize)]
struct Outgoing {
    q: QueueRef,
    /// The `Sealed` as JSON (sealed fresh when sent).
    #[serde(with = "b64")]
    plain: Vec<u8>,
    /// (chat, message id) when this carries a chat message.
    #[serde(default)]
    tag: Option<(String, String)>,
    /// Not before this time (ms; 0 = now). See SPREAD_MS.
    #[serde(default)]
    at_ms: u64,
}
const SAVED_KEY: &[u8] = b"device";

fn new_provider(rows: Vec<(Vec<u8>, Vec<u8>)>) -> Result<BurumyProvider> {
    Ok(BurumyProvider {
        crypto: store::safe_crypto::SafeCrypto::new().map_err(mls)?,
        storage: MlsStore { values: std::sync::RwLock::new(store::tracked::Tracked::from_rows(rows)) },
    })
}

enum Op {
    Add(Vec<KeyPackage>),
    Remove(Vec<LeafNodeIndex>),
    /// Every phone of this user (looked up again on each try, so a change
    /// that won the turn first can't make it hit someone else's place).
    RemoveUser(Vec<String>),
    /// Fresh keys for me (forward secrecy / healing after a phone leak).
    Update,
    /// Carry out proposals that are waiting (someone asked to leave).
    CommitPending,
}

impl<D: DsApi> Device<D> {
    /// A new phone: makes its keys and two mailboxes, puts its cards in the
    /// phone book.
    pub async fn create(user: &str, device: &str, ds: D, db: Db) -> Result<Self> {
        let uik = store::safe_crypto::SafeCrypto::new().map_err(mls)?.signature_key_gen(SignatureScheme::ED25519).map_err(mls)?;
        let mut d = Self::create_with(user, device, uik, ds, db).await?;
        d.make_my_chat().await?;
        Ok(d)
    }

    /// Another phone of mine, using the secret from my existing phone.
    pub async fn create_linked(link: &LinkSecret, device: &str, ds: D, db: Db) -> Result<Self> {
        let uik = (link.uik_private.clone(), link.uik_public.clone());
        Self::create_with(&link.user, device, uik, ds, db).await
    }

    /// The secret a new phone of mine needs (see `create_linked`).
    pub fn link_secret(&self) -> LinkSecret {
        LinkSecret { user: self.user.clone(), uik_private: self.uik.0.clone(), uik_public: self.uik.1.clone() }
    }

    fn make_cred(user: &str, device: &str, uik: &(Vec<u8>, Vec<u8>), signer: &SignatureKeyPair) -> Result<CredentialWithKey> {
        let ident = format!("{user}/{device}");
        let c = store::safe_crypto::SafeCrypto::new().map_err(mls)?;
        let sig = c.sign(SignatureScheme::ED25519, &cert_payload(&ident, &signer.to_public_vec()), &uik.0).map_err(mls)?;
        Ok(CredentialWithKey {
            credential: BasicCredential::new(identity::encode(&ident, &uik.1, &sig)).into(),
            signature_key: signer.to_public_vec().into(),
        })
    }

    async fn create_with(user: &str, device: &str, uik: (Vec<u8>, Vec<u8>), ds: D, db: Db) -> Result<Self> {
        if user.is_empty() || device.is_empty() || user.contains('/') || device.contains('/') {
            return Err(Error::Other("ids must be non-empty and have no '/'"));
        }
        if db.get(NS_APP, SAVED_KEY)?.is_some() {
            return Err(Error::Other("this database already has a phone; use open"));
        }
        let provider = new_provider(vec![])?;
        if user.contains('\0') || device.contains('\0') {
            return Err(Error::Other("ids must not contain NUL"));
        }
        let signer = SignatureKeyPair::new(SUITE.signature_algorithm()).map_err(mls)?;
        signer.store(provider.storage()).map_err(mls)?;
        let cred = Self::make_cred(user, device, &uik, &signer)?;
        let intro = Self::new_mailbox(&ds, &provider).await?;
        let private = Self::new_mailbox(&ds, &provider).await?;
        let mut me =
            Self {
                user: user.into(),
                device: device.into(),
                ds,
                provider,
                db,
                signer,
                uik,
                cred,
                intro,
                private,
                chats: HashMap::new(),
                pending_links: vec![],
                links_todo: vec![],
                link_skip: vec![],
                links_used: vec![],
                welcome_waiting: vec![],
                heal_todo: vec![],
                pc_lock_seen: now_ms(),
                mls_waiting: vec![],
                held: vec![],
                commits_todo: vec![],
                rejoin_todo: vec![],
                recovery: None,
                backed_up: vec![],
                backed_up_at: 0,
                call_pin: vec![],
                call_stock: vec![],
                pass_pin: vec![],
                passes: vec![],
                inv_pin: vec![],
                inv_passes: vec![],
                hist: Default::default(),
                login_keys: vec![],
                login_put: vec![],
                subs: vec![],
                old_private: vec![],
                rotate_todo: vec![],
                next_rotate: 0,
                rotate_days: 0,
                cards_used: 0,
                wake: vec![],
                wake_key: vec![],
                asked: vec![],
                invites: vec![],
                expect: vec![],
                inflight: None,
                outbox: vec![],
                spread_ms: DEFAULT_SPREAD_MS,
            arrived: 0,
            trust_sender_clock: false,
            };
        let my = me.uik.1.clone();
        me.set_pin(&me.user.clone(), &my, true)?;
        me.save()?;
        me.publish_cards().await?;
        Ok(me)
    }

    /// The phone saved in this database (after an app restart), if any.
    pub fn open(ds: D, db: Db) -> Result<Option<Self>> {
        let Some(raw) = db.get(NS_APP, SAVED_KEY)? else { return Ok(None) };
        let sv: Saved = serde_json::from_slice(&raw).map_err(mls)?;
        let provider = new_provider(db.load_mls()?)?;
        let signer = SignatureKeyPair::read(provider.storage(), &sv.sign_pub, SUITE.signature_algorithm())
            .ok_or(Error::Other("signing key missing"))?;
        let uik = (sv.uik_sk.clone(), sv.uik_pub.clone());
        let cred = Self::make_cred(&sv.user, &sv.device, &uik, &signer)?;
        let mb = |m: SavedMailbox| -> Result<Mailbox> {
            let auth = SignatureKeyPair::read(provider.storage(), &m.auth_pub, SignatureScheme::ED25519)
                .ok_or(Error::Other("mailbox key missing"))?;
            Ok(Mailbox { r: m.r, auth, hpke_sk: m.hpke_sk, after: m.after })
        };
        let intro = mb(sv.intro)?;
        let private = mb(sv.private)?;
        let old_private = sv.old_private.into_iter().map(|(m, t)| Ok((mb(m)?, t))).collect::<Result<Vec<_>>>()?;
        let mut chats = HashMap::new();
        for c in sv.chats {
            let g = MlsGroup::load(provider.storage(), &GroupId::from_slice(&c.gid))
                .map_err(mls)?
                .ok_or(Error::Other("chat state missing"))?;
            chats.insert(c.gh, Chat { mls: g, roster: c.roster.into_iter().collect(), later: c.later, room: c.room });
        }
        Ok(Some(Self {
            user: sv.user,
            device: sv.device,
            ds,
            provider,
            db,
            signer,
            uik,
            cred,
            intro,
            private,
            chats,
            pending_links: sv.pending_links,
            links_todo: sv.links_todo,
            link_skip: sv.link_skip,
            links_used: sv.links_used,
            welcome_waiting: sv.welcome_waiting,
            heal_todo: sv.heal_todo,
            pc_lock_seen: sv.pc_lock_seen,
            mls_waiting: sv.mls_waiting,
            held: vec![],
            commits_todo: sv.commits_todo,
            rejoin_todo: sv.rejoin_todo,
            recovery: sv.recovery,
            backed_up: sv.backed_up,
            backed_up_at: sv.backed_up_at,
            call_pin: sv.call_pin,
            call_stock: sv.call_stock,
            pass_pin: sv.pass_pin,
            passes: sv.passes,
            inv_pin: sv.inv_pin,
            inv_passes: sv.inv_passes,
            hist: sv.hist,
            login_keys: sv.login_keys,
            login_put: sv.login_put,
            subs: sv.subs,
            old_private,
            rotate_todo: sv.rotate_todo,
            next_rotate: sv.next_rotate,
            rotate_days: 0,
            cards_used: sv.cards_used,
            wake: sv.wake,
            wake_key: sv.wake_key,
            asked: sv.asked,
            invites: sv.invites,
            expect: sv.expect,
            inflight: sv.inflight,
            outbox: sv.outbox,
            spread_ms: DEFAULT_SPREAD_MS,
            arrived: 0,
            trust_sender_clock: false,
        }))
    }

    /// Write what changed to the phone's database. Called before anything
    /// goes to the network, so a crash never re-uses a message key.
    fn save(&mut self) -> Result<()> {
        let sm = |m: &Mailbox| SavedMailbox { r: m.r.clone(), auth_pub: m.auth.to_public_vec(), hpke_sk: m.hpke_sk.clone(), after: m.after };
        let sv = Saved {
            user: self.user.clone(),
            device: self.device.clone(),
            sign_pub: self.signer.to_public_vec(),
            uik_sk: self.uik.0.clone(),
            uik_pub: self.uik.1.clone(),
            intro: sm(&self.intro),
            private: sm(&self.private),
            chats: self
                .chats
                .iter()
                .map(|(gh, c)| SavedChat {
                    gh: gh.clone(),
                    gid: c.mls.group_id().as_slice().to_vec(),
                    roster: c.roster.iter().map(|(a, b)| (a.clone(), b.clone())).collect(),
                    later: c.later.clone(),
                    room: c.room.clone(),
                })
                .collect(),
            pending_links: self.pending_links.clone(),
            links_todo: self.links_todo.clone(),
            link_skip: self.link_skip.clone(),
            links_used: self.links_used.clone(),
            welcome_waiting: self.welcome_waiting.clone(),
            heal_todo: self.heal_todo.clone(),
            pc_lock_seen: self.pc_lock_seen,
            mls_waiting: self.mls_waiting.clone(),
            commits_todo: self.commits_todo.clone(),
            rejoin_todo: self.rejoin_todo.clone(),
            recovery: self.recovery.clone(),
            backed_up: self.backed_up.clone(),
            backed_up_at: self.backed_up_at,
            call_pin: self.call_pin.clone(),
            call_stock: self.call_stock.clone(),
            pass_pin: self.pass_pin.clone(),
            passes: self.passes.clone(),
            inv_pin: self.inv_pin.clone(),
            inv_passes: self.inv_passes.clone(),
            hist: self.hist.clone(),
            login_keys: self.login_keys.clone(),
            login_put: self.login_put.clone(),
            subs: self.subs.clone(),
            old_private: self.old_private.iter().map(|(m, t)| (sm(m), *t)).collect(),
            rotate_todo: self.rotate_todo.clone(),
            next_rotate: self.next_rotate,
            cards_used: self.cards_used,
            wake: self.wake.clone(),
            wake_key: self.wake_key.clone(),
            asked: self.asked.clone(),
            invites: self.invites.clone(),
            expect: self.expect.clone(),
            inflight: self.inflight.clone(),
            outbox: self.outbox.clone(),
        };
        let changes = self.provider.storage.values.write().unwrap().take_changes();
        let mut rows: Vec<store::Write<'_>> =
            changes.iter().map(|(k, v)| (NS_MLS, k.clone(), v.clone())).collect();
        rows.push((NS_APP, SAVED_KEY.to_vec(), Some(serde_json::to_vec(&sv).map_err(mls)?)));
        if let Err(e) = self.db.apply(&rows) {
            self.provider.storage.values.write().unwrap().restore_changes(changes.into_iter().map(|(k, _)| k));
            return Err(e.into());
        }
        Ok(())
    }

    fn pin_key(user: &str) -> Vec<u8> {
        format!("pin:{user}").into_bytes()
    }
    fn get_pin(&self, user: &str) -> Result<Option<Pin>> {
        Ok(match self.db.get(NS_APP, &Self::pin_key(user))? {
            Some(raw) => Some(serde_json::from_slice(&raw).map_err(mls)?),
            None => None,
        })
    }
    fn pin_state(&self, user: &str, uik: &[u8]) -> Result<PinState> {
        Ok(match self.get_pin(user)? {
            None => PinState::New,
            Some(p) if p.uik == uik => PinState::Same,
            Some(p) => PinState::Changed { verified: p.verified },
        })
    }
    /// Does the phone book have this identity key for `user`? None = can't
    /// tell now (network); then nothing is pinned and the next sight asks
    /// again.
    async fn book_agrees(&self, user: &str, uik: &[u8]) -> Option<bool> {
        match self.ds.uik_get(UikGet { user: user.to_string(), find: None }).await {
            Ok(k) => Some(k.uik == uik),
            Err(e) if e.code == 404 => Some(false),
            Err(_) => None,
        }
    }
    fn set_pin(&self, user: &str, uik: &[u8], verified: bool) -> Result<()> {
        let raw = serde_json::to_vec(&Pin { uik: uik.to_vec(), verified }).map_err(mls)?;
        self.db.apply(&[(NS_APP, Self::pin_key(user), Some(raw))])?;
        Ok(())
    }

    /// My identity key (public half), for showing as a QR code.
    pub fn identity_key(&self) -> Vec<u8> {
        self.uik.1.clone()
    }

    /// Safety number + 7 emoji with `user` (from the key I have pinned for
    /// them). Both people see the same; compare in person or on a call.
    pub fn safety_number(&self, user: &str) -> Result<(String, Vec<&'static str>)> {
        let p = self.get_pin(user)?.ok_or(Error::Other("never seen this person"))?;
        Ok(identity::safety(self.provider.crypto(), &self.uik.1, &p.uik))
    }

    /// After comparing the safety number: mark them as checked. A checked
    /// person whose key later changes can't be added or joined with silently.
    pub fn mark_verified(&self, user: &str) -> Result<()> {
        let p = self.get_pin(user)?.ok_or(Error::Other("never seen this person"))?;
        self.set_pin(user, &p.uik, true)
    }
    pub fn is_verified(&self, user: &str) -> Result<bool> {
        Ok(self.get_pin(user)?.map(|p| p.verified).unwrap_or(false))
    }
    /// The person really did set up again: forget the old key (not checked
    /// any more), so they can be added. `uik` is the new key they showed.
    pub fn accept_new_key(&self, user: &str, uik: &[u8]) -> Result<()> {
        self.set_pin(user, uik, false)
    }

    /// This chat's saved messages, oldest first: the newest `limit` before
    /// local number `before` (0 = from the newest).
    pub fn history(&self, id: &str, before: i64, limit: u32) -> Result<Vec<StoredMsg>> {
        let (gh, _) = self.chat(id)?;
        let mut out = vec![];
        for (n, raw) in self.db.msgs(&gh, before, limit)? {
            let mut m: StoredMsg = serde_json::from_slice(&raw).map_err(mls)?;
            m.n = n;
            out.push(m);
        }
        Ok(out)
    }

    /// New phone, step 1: make a one-time mailbox and a QR text for it.
    pub async fn link_request(ds: &D) -> Result<LinkRequest> {
        Self::link_request_as(ds, LinkKind::Phone).await
    }

    /// New device, step 1, saying what it is (a phone, or a PC/browser).
    pub async fn link_request_as(ds: &D, kind: LinkKind) -> Result<LinkRequest> {
        let provider = new_provider(vec![])?;
        let mailbox = Self::new_mailbox(ds, &provider).await?;
        // The QR holds only where the card is, its key and its hash (short,
        // scans well); the card holds the new device's mailbox address.
        // What kind of device it is and when the QR was made ride in the
        // QR itself (the server never sees them).
        let card = media::upload_small(&provider, ds, &serde_json::to_vec(&mailbox.r).map_err(mls)?).await?;
        let mut b = card.id.clone();
        b.extend_from_slice(&card.key);
        b.extend_from_slice(&card.sha256);
        let qr = format!(
            "burumy-link:v2:{}.{}.{}.{}",
            base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, b),
            card.size,
            kind.letter(),
            now()
        );
        Ok(LinkRequest { provider, mailbox, qr })
    }

    /// Existing phone, step 2: after scanning the new phone's QR (and the
    /// user saying yes), send it my identity key. `new_device` is the name
    /// the new phone will use.
    pub async fn send_link(&mut self, qr: &str, new_device: &str) -> Result<()> {
        self.send_link_skipping(qr, new_device, vec![]).await
    }

    /// Like `send_link`, but the new phone is never added to `skip` (chats
    /// hidden or erased on this phone right now).
    pub async fn send_link_skipping(&mut self, qr: &str, new_device: &str, skip: Vec<ChatId>) -> Result<()> {
        let info = LinkQr::read(qr, now()).map_err(Error::Other)?;
        if self.links_used.contains(&info.card.id) {
            return Err(Error::Other("link QR already used"));
        }
        if new_device.is_empty() || new_device.contains('/') || new_device == self.device || self.my_devices().iter().any(|d| d == new_device) {
            return Err(Error::Other("bad device name"));
        }
        // A PC must carry a PC name: chats kept off my PCs, PC lock and
        // unlink all go by it (pcguard.rs).
        if info.kind == LinkKind::Pc && !pcguard::is_pc(new_device) {
            return Err(Error::Other("bad device name"));
        }
        let mut skip = skip;
        for c in self.skip_for_new_device(new_device) {
            if !skip.contains(&c) {
                skip.push(c);
            }
        }
        // The hash in the QR: the server can't swap the address.
        let q: QueueRef = serde_json::from_slice(&self.download(&info.card).await?).map_err(|_| Error::Other("not a link QR"))?;
        if !self.pending_links.iter().any(|d| d == new_device) {
            self.pending_links.push(new_device.to_string());
        }
        self.link_skip.retain(|(d, _)| d != new_device);
        if !skip.is_empty() {
            self.link_skip.push((new_device.to_string(), skip));
        }
        self.links_used.push(info.card.id.clone());
        if self.links_used.len() > LINKS_USED_KEEP {
            self.links_used.remove(0);
        }
        self.save()?;
        let s = Sealed::Link {
            user: self.user.clone(),
            device: new_device.to_string(),
            uik_sk: self.uik.0.clone(),
            uik_pub: self.uik.1.clone(),
            reply: self.private.r.clone(),
        };
        self.post(&q, &s).await
    }

    /// New phone, step 3: wait for the link, then become one of my phones.
    /// Returns None while the existing phone hasn't sent it yet.
    pub async fn finish_link(req: &mut LinkRequest, ds: D, db: Db) -> Result<std::result::Result<Self, D>> {
        let mb = &req.mailbox;
        let ts = now();
        let sig = mb.auth.sign(&fetch_sig_text(&mb.r.qid, mb.after, ts)).map_err(mls)?;
        let got = ds.fetch(Fetch { qid: mb.r.qid.clone(), after: mb.after, ts, sig }).await?;
        for it in got.items {
            let Some(Sealed::Link { user, device, uik_sk, uik_pub, reply }) = open_with(&req.provider, mb, &it.blob) else {
                continue;
            };
            let link = LinkSecret { user, uik_private: uik_sk, uik_public: uik_pub };
            let me = Self::create_linked(&link, &device, ds, db).await?;
            let sig = me
                .provider
                .crypto()
                .sign(SignatureScheme::ED25519, &link_done_text(&me.user, &me.device), &me.uik.0)
                .map_err(mls)?;
            me.post(&reply, &Sealed::LinkDone { device: me.device.clone(), sig }).await?;
            return Ok(Ok(me));
        }
        Ok(Err(ds))
    }

    /// Add my phone `device` to every chat I'm in and send it the history.
    async fn add_my_phone(&mut self, device: &str) -> Result<()> {
        let me = self.user.clone();
        let ident = format!("{me}/{device}");
        let skip: Vec<ChatId> = self.link_skip.iter().filter(|(d, _)| d == device).flat_map(|(_, v)| v.clone()).collect();
        for id in self.all_chats() {
            if skip.contains(&id) {
                continue;
            }
            let (gh, _) = self.chat(&id)?;
            if self.members(&id)?.contains(&ident) {
                continue;
            }
            self.add(&id, &[&me]).await?;
            let Some(q) = self.chats.get(&gh).and_then(|c| c.roster.get(&ident)).cloned() else { continue };
            let all: Vec<StoredMsg> = self.history(&id, 0, HISTORY_FOR_NEW_PHONE)?;
            let mut chunk: Vec<StoredMsg> = vec![];
            let mut size = 0;
            for m in all {
                let n = m.body.len() * 4 / 3 + 200;
                if size + n > HISTORY_CHUNK && !chunk.is_empty() {
                    self.send_history(&q, &gh, &chunk).await?;
                    chunk.clear();
                    size = 0;
                }
                size += n;
                chunk.push(m);
            }
            if !chunk.is_empty() {
                self.send_history(&q, &gh, &chunk).await?;
            }
        }
        Ok(())
    }

    async fn send_history(&self, q: &QueueRef, gh: &[u8], msgs: &[StoredMsg]) -> Result<()> {
        let raw = serde_json::to_vec(msgs).map_err(mls)?;
        let sig = self.provider.crypto().sign(SignatureScheme::ED25519, &history_text(gh, &raw), &self.uik.0).map_err(mls)?;
        self.post(q, &Sealed::History { gh: gh.to_vec(), msgs: raw, sig }).await
    }

    /// Log-out: this phone leaves the phone book (no new chat adds it).
    pub async fn unpublish_me(&self) -> Result<()> {
        let ts = now();
        let text = unpublish_sig_text(&self.user, &self.device, ts);
        let sig = self.provider.crypto().sign(SignatureScheme::ED25519, &text, &self.uik.0).map_err(mls)?;
        self.ds.unpublish(Unpublish { user: self.user.clone(), device: self.device.clone(), ts, sig }).await?;
        Ok(())
    }

    /// A phone of mine is lost: take it out of every chat and the phone book.
    /// (Its copy of my identity key stays valid: rotating it is a later step.)
    pub async fn remove_my_phone(&mut self, device: &str) -> Result<()> {
        if device == self.device {
            return Err(Error::Other("can't remove this phone from itself"));
        }
        let ident = format!("{}/{device}", self.user);
        for id in self.all_chats() {
            let (gh, c) = self.chat(&id)?;
            let leaves: Vec<LeafNodeIndex> = c
                .mls
                .members()
                .filter(|m| identity::ident_of(m.credential.serialized_content()) == ident)
                .map(|m| m.index)
                .collect();
            if !leaves.is_empty() {
                self.commit(&gh, Op::Remove(leaves), vec![]).await?;
            }
        }
        let ts = now();
        let text = unpublish_sig_text(&self.user, device, ts);
        let sig = self.provider.crypto().sign(SignatureScheme::ED25519, &text, &self.uik.0).map_err(mls)?;
        self.ds.unpublish(Unpublish { user: self.user.clone(), device: device.into(), ts, sig }).await?;
        Ok(())
    }

    pub fn identity(&self) -> String {
        format!("{}/{}", self.user, self.device)
    }

    async fn new_mailbox(ds: &D, p: &BurumyProvider) -> Result<Mailbox> {
        let token = p.rand().random_vec(32).map_err(mls)?;
        let auth = SignatureKeyPair::new(SignatureScheme::ED25519).map_err(mls)?;
        auth.store(p.storage()).map_err(mls)?;
        let ikm = p.rand().random_vec(32).map_err(mls)?;
        let kp = p.crypto().derive_hpke_keypair(SEAL, &ikm).map_err(mls)?;
        let token_hash = p.crypto().hash(HashType::Sha2_256, &token).map_err(mls)?;
        let ok = ds.create_queue(CreateQueue { auth_pub: auth.to_public_vec(), token_hash }).await?;
        Ok(Mailbox {
            r: QueueRef { qid: ok.qid, token, hpke_pub: kp.public },
            auth,
            hpke_sk: kp.private.as_ref().to_vec(),
            after: 0,
        })
    }

    /// Put fresh one-time cards in the phone book. The newest of each batch
    /// is a last-resort card (RFC 9420 §16.8): the server hands it out again
    /// when the others are gone (or the lookup limit is reached), and it
    /// keeps working, so nobody can be locked out of being added.
    pub async fn publish_cards(&mut self) -> Result<()> {
        let mut kps = vec![];
        for i in 0..KEY_PACKAGES {
            // Leaves must list the last-resort mark among what they support.
            let caps = Capabilities::builder().extensions(vec![ExtensionType::LastResort]).build();
            let mut b = KeyPackage::builder().leaf_node_capabilities(caps);
            if i == KEY_PACKAGES - 1 {
                b = b.mark_as_last_resort();
            }
            let b = b
                .build(SUITE, &self.provider, &self.signer, self.cred.clone())
                .map_err(mls)?;
            kps.push(b.key_package().tls_serialize_detached().map_err(mls)?);
        }
        let mut p = Publish {
            user: self.user.clone(),
            device: self.device.clone(),
            sign_pub: self.signer.to_public_vec(),
            uik_pub: self.uik.1.clone(),
            cert_sig: self
                .provider
                .crypto()
                .sign(SignatureScheme::ED25519, &cert_payload(&self.identity(), &self.signer.to_public_vec()), &self.uik.0)
                .map_err(mls)?,
            intro: self.intro.r.clone(),
            key_packages: kps,
            ts: now(),
            sig: vec![],
        };
        p.sig = self.signer.sign(&publish_sig_text(&p)).map_err(mls)?;
        self.save()?;
        self.ds.publish(p).await?;
        self.cards_used = 0;
        self.save()?;
        Ok(())
    }

    /// For tests only: a chat letter arriving as if from the chat (what an
    /// ex-member could send). Returns how many letters now wait.
    #[cfg(feature = "test-hooks")]
    #[doc(hidden)]
    pub async fn receive_mls_for_test(&mut self, id: &str, msg: Vec<u8>) -> Result<usize> {
        let (gh, _) = self.chat(id)?;
        let mut ev = vec![];
        self.handle(Sealed::Mls { gh: gh.clone(), msg }, &mut ev).await;
        Ok(self.chats.get(&gh).map_or(0, |c| c.later.len()))
    }

    /// For tests only: the chat's change number.
    #[cfg(feature = "test-hooks")]
    #[doc(hidden)]
    pub fn epoch_for_test(&self, id: &str) -> Result<u64> {
        let (gh, _) = self.chat(id)?;
        Ok(self.chats.get(&gh).ok_or(Error::NoChat)?.mls.epoch().as_u64())
    }

    /// For tests only: a cheat phone whose cards carry an encryption key of
    /// the wrong size (properly signed, so only a size check catches it).
    #[cfg(feature = "test-hooks")]
    #[doc(hidden)]
    pub async fn publish_bad_cards(&mut self, key_len: usize) -> Result<()> {
        let b = KeyPackage::builder().build(SUITE, &self.provider, &self.signer, self.cred.clone()).map_err(mls)?;
        let raw = b.key_package().tls_serialize_detached().map_err(mls)?;
        // version(2) ciphersuite(2) init_key<V> … signature<V> (Ed25519:
        // 0x40 0x40 + 64 bytes at the end).
        let n = raw[4..6].to_vec();
        assert_eq!(n[0] & 0xc0, 0x40, "two-byte length");
        let old_len = (((n[0] & 0x3f) as usize) << 8) | n[1] as usize;
        let rest = &raw[6 + old_len..raw.len() - 66];
        let mut tbs = raw[..4].to_vec();
        assert!(key_len < 64);
        tbs.push(key_len as u8);
        tbs.extend(std::iter::repeat_n(7u8, key_len));
        tbs.extend_from_slice(rest);
        // SignWithLabel("KeyPackageTBS"): SignContent{label<V>, content<V>}.
        let label = b"MLS 1.0 KeyPackageTBS";
        let mut sc = vec![label.len() as u8];
        sc.extend_from_slice(label);
        let l = tbs.len();
        assert!(l < 16384);
        sc.extend_from_slice(&[0x40 | (l >> 8) as u8, l as u8]);
        sc.extend_from_slice(&tbs);
        let sig = self.signer.sign(&sc).map_err(mls)?;
        let mut kp = tbs;
        kp.extend_from_slice(&[0x40, 0x40]);
        kp.extend_from_slice(&sig);
        let mut p = Publish {
            user: self.user.clone(),
            device: self.device.clone(),
            sign_pub: self.signer.to_public_vec(),
            uik_pub: self.uik.1.clone(),
            cert_sig: self
                .provider
                .crypto()
                .sign(SignatureScheme::ED25519, &cert_payload(&self.identity(), &self.signer.to_public_vec()), &self.uik.0)
                .map_err(mls)?,
            intro: self.intro.r.clone(),
            key_packages: vec![kp],
            ts: now(),
            sig: vec![],
        };
        p.sig = self.signer.sign(&publish_sig_text(&p)).map_err(mls)?;
        self.ds.publish(p).await?;
        Ok(())
    }

    fn chat(&self, id: &str) -> Result<(Vec<u8>, &Chat)> {
        let gh = unhex(id).ok_or(Error::NoChat)?;
        let c = self.chats.get(&gh).ok_or(Error::NoChat)?;
        Ok((gh, c))
    }


    /// "user/device" of every phone in a chat (from the MLS tree, which only
    /// members have).
    pub fn members(&self, id: &str) -> Result<Vec<String>> {
        let (_, c) = self.chat(id)?;
        let mut v: Vec<String> = c
            .mls
            .members()
            .map(|m| identity::ident_of(m.credential.serialized_content()))
            .collect();
        v.sort();
        Ok(v)
    }

    /// The MLS epoch (how many changes the chat has had).
    pub fn epoch(&self, id: &str) -> Result<u64> {
        Ok(self.chat(id)?.1.mls.epoch().as_u64())
    }

    /// Code that both sides can compare to be sure they are in the same chat
    /// state (same people, same keys).
    pub fn chat_code(&self, id: &str) -> Result<Vec<u8>> {
        Ok(self.chat(id)?.1.mls.epoch_authenticator().as_slice().to_vec())
    }

    fn turn_key(&self, gh: &[u8], g: &MlsGroup) -> Result<Vec<u8>> {
        g.export_secret(self.provider.crypto(), TURN_LABEL, gh, 32).map_err(mls)
    }
    fn sha(&self, b: &[u8]) -> Result<Vec<u8>> {
        self.provider.crypto().hash(HashType::Sha2_256, b).map_err(mls)
    }

    /// A new chat with only my phone in it. Add people with `add`.
    pub async fn create_chat(&mut self) -> Result<ChatId> {
        let gh = self.provider.rand().random_vec(32).map_err(mls)?;
        // MLS group id is random too and never the same as the handle.
        let gid = self.provider.rand().random_vec(32).map_err(mls)?;
        let g = MlsGroup::new_with_group_id(&self.provider, &self.signer, &group_cfg(), GroupId::from_slice(&gid), self.cred.clone())
            .map_err(mls)?;
        let key_hash = self.sha(&self.turn_key(&gh, &g)?)?;
        let mut roster = BTreeMap::new();
        roster.insert(self.identity(), self.private.r.clone());
        let room = room::RoomData { creator: self.user.clone(), ..Default::default() };
        self.chats.insert(gh.clone(), Chat { mls: g, roster, later: vec![], room });
        self.save()?;
        if let Err(e) = self.ds.seq_init(SeqInit { gh: gh.clone(), key_hash }).await {
            if let Some(mut c) = self.chats.remove(&gh) {
                let _ = c.mls.delete(self.provider.storage());
            }
            self.save()?;
            return Err(e.into());
        }
        Ok(hex(&gh))
    }

    /// Add every phone of these people (and my own other phones, if `users`
    /// has my id).
    pub async fn add(&mut self, id: &str, users: &[&str]) -> Result<()> {
        let (gh, c) = self.chat(id)?;
        let present: Vec<String> = c.roster.keys().cloned().collect();
        let in_room = room::users_in(&c.mls);
        let levels = c.room.levels();
        if users.iter().any(|u| !in_room.contains(*u)) && levels.user(&self.user) < levels.invite {
            return Err(Error::Other("level too low to add people"));
        }
        let mut kps = vec![];
        let mut intros = vec![];
        for u in users {
            let ok = self.claim_to_add(u).await?;
            for d in ok.devices {
                let ident = format!("{u}/{}", d.device);
                if present.contains(&ident) {
                    continue;
                }
                let kp = KeyPackageIn::tls_deserialize_exact(&d.key_package)
                    .map_err(mls)?
                    .validate(self.provider.crypto(), ProtocolVersion::Mls10)
                    .map_err(mls)?;
                // v0 identity check: the card must be signed for the id the
                // phone book gave it under. (Milestone 2: the id's own key
                // vouches for each phone; docs/DESIGN.md §6.)
                let checked = identity::check(
                    self.provider.crypto(),
                    kp.leaf_node().credential().serialized_content(),
                    kp.leaf_node().signature_key().as_slice(),
                );
                let Some((cid, cuik)) = checked else {
                    return Err(Error::Other("card has no valid certificate from the person's key"));
                };
                if cid != ident || kp.ciphersuite() != SUITE {
                    return Err(Error::Other("card does not match the phone book entry"));
                }
                match self.pin_state(u, &cuik)? {
                    PinState::New => self.set_pin(u, &cuik, false)?,
                    PinState::Same => {}
                    PinState::Changed { .. } => return Err(Error::IdentityChanged(u.to_string())),
                }
                kps.push(kp);
                // A phone I already share a chat with gets the invitation
                // in its private mailbox (which wakes it); only strangers'
                // go to the first-contact mailbox, which carries no push
                // token (Eric 12-03: no record joins ID and phone account).
                let known = self.chats.values().find_map(|c| c.roster.get(&ident).cloned());
                intros.push((ident, known.unwrap_or(d.intro)));
            }
        }
        if kps.is_empty() {
            return Ok(());
        }
        // Welcomes and the roster note go out with the change (see
        // finish_commit). Many at once: in parts, so each change stays
        // under the server's envelope limit.
        let mut kps = kps;
        let mut intros = intros;
        while kps.len() > ADDS_PER_CHANGE {
            let rest_k = kps.split_off(ADDS_PER_CHANGE);
            let rest_i = intros.split_off(ADDS_PER_CHANGE);
            self.commit(&gh, Op::Add(kps), intros).await?;
            kps = rest_k;
            intros = rest_i;
        }
        self.commit(&gh, Op::Add(kps), intros).await
    }

    /// Remove every phone of `user` from the chat.
    pub async fn remove(&mut self, id: &str, user: &str) -> Result<()> {
        let (gh, c) = self.chat(id)?;
        let levels = c.room.levels();
        if user != self.user && levels.user(&self.user) < levels.kick {
            return Err(Error::Other("level too low to remove people"));
        }
        let leaves: Vec<LeafNodeIndex> = c
            .mls
            .members()
            .filter(|m| user_of(&identity::ident_of(m.credential.serialized_content())) == user)
            .map(|m| m.index)
            .collect();
        if leaves.is_empty() {
            return Ok(());
        }
        self.commit(&gh, Op::Remove(leaves), vec![]).await?;
        Ok(())
    }

    /// New keys for my phone in this chat (heals after a key leak).
    pub async fn update_keys(&mut self, id: &str) -> Result<()> {
        let (gh, _) = self.chat(id)?;
        self.commit(&gh, Op::Update, vec![]).await?;
        Ok(())
    }

    /// Make a change, get the server's turn for it, then tell everyone.
    /// If someone else's change won the turn, take theirs first and retry.
    ///
    /// Crash-safe: the change is written down (`inflight`) before the server
    /// is asked. If the phone dies or the network drops before the answer,
    /// the next `sync` asks again with the same request; the server answers
    /// "yes" again if this change already won, so it is finished exactly once.
    async fn commit(&mut self, gh: &[u8], op: Op, intros: Vec<(String, QueueRef)>) -> Result<()> {
        self.resume_inflight().await?;
        for _attempt in 0..5 {
            let c = self.chats.get_mut(gh).ok_or(Error::NoChat)?;
            let (msg, welcome) = match &op {
                Op::Add(kps) => {
                    let (m, w, _) = c.mls.add_members(&self.provider, &self.signer, kps).map_err(mls)?;
                    (m, Some(w))
                }
                Op::Remove(l) => {
                    let (m, _, _) = c.mls.remove_members(&self.provider, &self.signer, l).map_err(mls)?;
                    (m, None)
                }
                Op::RemoveUser(u) => {
                    let l: Vec<LeafNodeIndex> = c
                        .mls
                        .members()
                        .filter(|m| u.iter().any(|x| x == user_of(&identity::ident_of(m.credential.serialized_content()))))
                        .map(|m| m.index)
                        .collect();
                    if l.is_empty() {
                        return Ok(());
                    }
                    let (m, _, _) = c.mls.remove_members(&self.provider, &self.signer, &l).map_err(mls)?;
                    (m, None)
                }
                Op::CommitPending => {
                    if c.mls.pending_proposals().next().is_none() {
                        return Ok(());
                    }
                    let (m, _, _) = c.mls.commit_to_pending_proposals(&self.provider, &self.signer).map_err(mls)?;
                    (m, None)
                }
                Op::Update => {
                    let b = c
                        .mls
                        .self_update(&self.provider, &self.signer, LeafNodeParameters::default())
                        .map_err(mls)?;
                    (b.into_commit(), None)
                }
            };
            let c = &self.chats[gh];
            let staged = c.mls.pending_commit().ok_or(Error::Other("no pending commit"))?;
            let next = staged.export_secret(self.provider.crypto(), TURN_LABEL, gh, 32).map_err(mls)?;
            let inf = Inflight {
                gh: gh.to_vec(),
                epoch: c.mls.epoch().as_u64(),
                key: self.turn_key(gh, &c.mls)?,
                next_hash: self.sha(&next)?,
                msg: msg.to_bytes().map_err(mls)?,
                welcome: match welcome {
                    Some(w) => w.to_bytes().map_err(mls)?,
                    None => vec![],
                },
                intros: intros.clone(),
            };
            // The pending commit and this note are saved together.
            self.inflight = Some(inf.clone());
            self.save()?;
            if self.try_turn(&inf).await? {
                return self.finish_commit(inf).await;
            }
            // Someone else's change won: take theirs, then try again.
            let mut ev = self.sync_once().await?;
            self.held.append(&mut ev);
            if !self.chats.contains_key(gh) {
                return Err(Error::NoChat);
            }
        }
        Err(Error::Other("could not get a turn after 5 tries"))
    }

    /// Ask the server for the turn. true = mine (now or already earlier),
    /// false = someone else won (the change is dropped). A network problem
    /// keeps the change waiting; a refusal drops it.
    async fn try_turn(&mut self, inf: &Inflight) -> Result<bool> {
        let r = SeqCommit { gh: inf.gh.clone(), epoch: inf.epoch, key: inf.key.clone(), next_hash: inf.next_hash.clone() };
        match self.ds.seq_commit(r).await {
            Ok(_) => Ok(true),
            Err(DsErr { code: 409, .. }) => {
                self.abandon_inflight()?;
                Ok(false)
            }
            Err(e) if is_transient(&e) => Err(e.into()),
            Err(e) => {
                self.abandon_inflight()?;
                Err(e.into())
            }
        }
    }

    fn abandon_inflight(&mut self) -> Result<()> {
        if let Some(inf) = self.inflight.take()
            && let Some(c) = self.chats.get_mut(&inf.gh)
        {
            c.mls.clear_pending_commit(self.provider.storage()).map_err(mls)?;
        }
        self.save()
    }

    /// The turn is mine: apply the change here and put the envelopes for
    /// everyone in the outbox, all in one save; then send them.
    async fn finish_commit(&mut self, inf: Inflight) -> Result<()> {
        let gh = inf.gh.as_slice();
        let me = self.identity();
        // The welcome for new phones, made (and, when big, uploaded) before
        // anything changes here: a broken upload leaves the change waiting
        // and the next sync finishes it (the server says "yours" again).
        let welcome = match self.chats.get(gh) {
            Some(c) if !inf.intros.is_empty() => {
                let mut roster = c.roster.clone();
                for (i, q) in &inf.intros {
                    roster.insert(i.clone(), q.clone());
                }
                let mut rd = c.room.clone();
                rd.read.clear();
                let full = Sealed::Welcome {
                    gh: gh.to_vec(),
                    welcome: inf.welcome.clone(),
                    roster: roster.into_iter().collect(),
                    room: Some(rd),
                };
                let plain = serde_json::to_vec(&full).map_err(mls)?;
                if plain.len() <= WELCOME_INLINE {
                    Some(full)
                } else {
                    let at = self.upload(&plain).await?;
                    Some(Sealed::WelcomeAt { gh: gh.to_vec(), at })
                }
            }
            _ => None,
        };
        // The change for everyone: big ones (many new people in a big
        // group) through the file store too.
        let change = if inf.msg.len() * 4 / 3 + 256 <= WELCOME_INLINE {
            Sealed::Mls { gh: gh.to_vec(), msg: inf.msg.clone() }
        } else {
            Sealed::MlsAt { gh: gh.to_vec(), at: self.upload(&inf.msg).await? }
        };
        let Some(c) = self.chats.get_mut(gh) else {
            self.inflight = None;
            return self.save();
        };
        // Everyone currently in the roster gets the change (the removed ones
        // too, so they know).
        let targets: Vec<QueueRef> = c.roster.iter().filter(|(i, _)| **i != me).map(|(_, q)| q.clone()).collect();
        let before = room::users_in(&c.mls);
        let left = c.mls.pending_commit().map(|sc| room::leavers(&c.mls, sc)).unwrap_or_default();
        c.mls.merge_pending_commit(&self.provider).map_err(mls)?;
        let after = room::users_in(&c.mls);
        let epoch = c.mls.epoch().as_u64();
        let mut ev = vec![];
        self.membership_events(gh, &before, &after, &left, &me, epoch, &mut ev);
        self.held.append(&mut ev);
        self.prune_roster(gh);
        self.queue_spread(&targets, &change, None)?;
        if let Some(s) = welcome {
            let c = self.chats.get_mut(gh).ok_or(Error::NoChat)?;
            for (i, q) in &inf.intros {
                c.roster.insert(i.clone(), q.clone());
            }
            for (_, q) in &inf.intros {
                self.queue(q, &s, None)?;
            }
            // Others learn where the new phones are until their own Hello
            // (in parts, so one note stays far under the envelope limit).
            for part in inf.intros.chunks(ROSTER_PART) {
                self.queue_app(gh, &AppMsg::Roster { entries: part.to_vec() })?;
            }
        }
        self.inflight = None;
        self.save()?;
        self.flush().await;
        Ok(())
    }

    /// Finish (or drop) a change left over from before a crash or a lost
    /// connection. Also clears a stray pending commit nobody asked the
    /// server about.
    async fn resume_inflight(&mut self) -> Result<()> {
        let keep = self.inflight.as_ref().map(|i| i.gh.clone());
        let mut stray = false;
        for (gh, c) in self.chats.iter_mut() {
            if Some(gh) != keep.as_ref() && c.mls.pending_commit().is_some() {
                c.mls.clear_pending_commit(self.provider.storage()).map_err(mls)?;
                stray = true;
            }
        }
        if stray {
            self.save()?;
        }
        let Some(inf) = self.inflight.clone() else { return Ok(()) };
        let live = self.chats.get(&inf.gh).is_some_and(|c| c.mls.pending_commit().is_some());
        if !live {
            self.inflight = None;
            return self.save();
        }
        if self.try_turn(&inf).await? {
            self.finish_commit(inf).await?;
        }
        Ok(())
    }

    /// Drop roster entries for phones no longer in the MLS tree.
    fn prune_roster(&mut self, gh: &[u8]) {
        if let Some(c) = self.chats.get_mut(gh) {
            let live: Vec<String> =
                c.mls.members().map(|m| identity::ident_of(m.credential.serialized_content())).collect();
            c.roster.retain(|i, _| live.contains(i));
        }
    }

    /// Send app data to everyone in the chat. Returns the message id (the
    /// same on every phone).
    pub async fn send(&mut self, id: &str, kind: &str, body: &[u8]) -> Result<String> {
        let (gh, _) = self.chat(id)?;
        // MLS can't send while proposals wait: carry them out first.
        self.commit(&gh, Op::CommitPending, vec![]).await?;
        self.send_event(&gh, kind, None, body).await
    }

    /// Encrypt app data for the chat and put one envelope per phone in the
    /// outbox, then send. Offline, it waits in the outbox (see `unsent`)
    /// and goes out on a later `sync`.
    async fn send_app(&mut self, gh: &[u8], m: &AppMsg) -> Result<()> {
        self.queue_app(gh, m)?;
        self.save()?;
        self.flush().await;
        Ok(())
    }

    /// The outbox half of `send_app` (no save, no send).
    fn queue_app(&mut self, gh: &[u8], m: &AppMsg) -> Result<()> {
        let plain = serde_json::to_vec(m).map_err(mls)?;
        let me = self.identity();
        let c = self.chats.get_mut(gh).ok_or(Error::NoChat)?;
        let out = c.mls.create_message(&self.provider, &self.signer, &plain).map_err(mls)?;
        let bytes = out.to_bytes().map_err(mls)?;
        let targets: Vec<QueueRef> = c.roster.iter().filter(|(i, _)| **i != me).map(|(_, q)| q.clone()).collect();
        let tag = match m {
            AppMsg::Data { id, .. } => Some((hex(gh), id.clone())),
            _ => None,
        };
        self.queue_spread(&targets, &Sealed::Mls { gh: gh.to_vec(), msg: bytes }, tag)
    }

    /// Put one envelope in the outbox (saved with the next `save`).
    fn queue(&mut self, q: &QueueRef, s: &Sealed, tag: Option<(String, String)>) -> Result<()> {
        self.queue_at(q, serde_json::to_vec(s).map_err(mls)?, tag, now_ms())
    }

    /// One envelope, not before `at` (ms). A mailbox still gets its
    /// envelopes in the order they were queued.
    fn queue_at(&mut self, q: &QueueRef, plain: Vec<u8>, tag: Option<(String, String)>, at: u64) -> Result<()> {
        let after = self.outbox.iter().filter(|o| o.q.qid == q.qid).map(|o| o.at_ms).max().unwrap_or(0);
        self.outbox.push(Outgoing { q: q.clone(), plain, tag, at_ms: at.max(after) });
        Ok(())
    }

    /// The same envelope for many phones, spread over SPREAD_MS in random
    /// order (one of them, picked at random, at once).
    fn queue_spread(&mut self, targets: &[QueueRef], s: &Sealed, tag: Option<(String, String)>) -> Result<()> {
        let plain = serde_json::to_vec(s).map_err(mls)?;
        let t = now_ms();
        let r = if targets.len() > 1 && self.spread_ms > 0 { self.provider.rand().random_vec(4 * targets.len()).map_err(mls)? } else { vec![] };
        let first = r.first().map(|b| *b as usize % targets.len()).unwrap_or(0);
        for (i, q) in targets.iter().enumerate() {
            let delay = match r.get(4 * i..4 * i + 4) {
                Some(b) if i != first => u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as u64 % (self.spread_ms + 1),
                _ => 0,
            };
            self.queue_at(q, plain.clone(), tag.clone(), t + delay)?;
        }
        Ok(())
    }

    /// Send what waits in the outbox, oldest first. Stops at the first
    /// network problem (the rest waits, in order); drops an envelope the
    /// server refuses for good (e.g. a mailbox that no longer exists).
    /// true = the outbox is empty.
    /// Envelopes whose time (SPREAD_MS) hasn't come wait for a later call
    /// (`sync` calls this; see `next_send_ms`).
    pub async fn flush(&mut self) -> bool {
        let t = now_ms();
        let mut sent = vec![false; self.outbox.len()];
        let mut waiting: Vec<Vec<u8>> = vec![];
        let mut net_ok = true;
        for (i, o) in self.outbox.iter().enumerate() {
            if o.at_ms > t || waiting.contains(&o.q.qid) {
                waiting.push(o.q.qid.clone());
                continue;
            }
            match self.post_plain(&o.q, o.plain.clone()).await {
                // No network: everything waits.
                Err(Error::Ds(e)) if e.code == 0 => {
                    net_ok = false;
                    break;
                }
                // Busy or full on that one mailbox: only its letters wait
                // (a stranger filling someone's mailbox can't stop mine to
                // everyone else).
                Err(Error::Ds(e)) if is_transient(&e) => {
                    net_ok = false;
                    waiting.push(o.q.qid.clone());
                }
                // Sent, or refused for good.
                _ => sent[i] = true,
            }
        }
        if sent.iter().any(|s| *s) {
            let mut i = 0;
            self.outbox.retain(|_| {
                i += 1;
                !sent[i - 1]
            });
            let _ = self.save();
        }
        net_ok && self.outbox.is_empty()
    }

    /// Time blur window in ms (0 = send to everyone at once).
    pub fn set_send_spread(&mut self, ms: u64) {
        self.spread_ms = ms.min(10_000);
    }

    /// The in-page test world only: message times as the sender says.
    pub fn set_trust_sender_clock(&mut self, on: bool) {
        self.trust_sender_clock = on;
    }

    /// When the next waiting envelope may go (ms since 1970), if any.
    pub fn next_send_ms(&self) -> Option<u64> {
        self.outbox.iter().map(|o| o.at_ms).min()
    }

    /// Chat messages of mine not yet handed to the server (chat, message
    /// id): the app shows them as "sending".
    pub fn unsent(&self) -> Vec<(ChatId, String)> {
        let mut v: Vec<(ChatId, String)> = vec![];
        // Ones held back on purpose (time blur) are not "stuck".
        let t0 = now_ms();
        for t in self.outbox.iter().filter(|o| o.at_ms <= t0).filter_map(|o| o.tag.as_ref()) {
            if !v.contains(t) {
                v.push(t.clone());
            }
        }
        v
    }

    /// Seal and drop one envelope in one mailbox.
    async fn post(&self, q: &QueueRef, s: &Sealed) -> Result<()> {
        self.post_plain(q, serde_json::to_vec(s).map_err(mls)?).await
    }

    async fn post_plain(&self, q: &QueueRef, plain: Vec<u8>) -> Result<()> {
        post_plain_with(&self.provider, &self.ds, q, plain).await
    }
    fn open_envelope(&self, mb: &Mailbox, blob: &[u8]) -> Option<Sealed> {
        open_with(&self.provider, mb, blob)
    }

    /// Read both mailboxes and handle everything in them; then finish any
    /// work that came out of it (adding my newly linked phones).
    pub async fn sync(&mut self) -> Result<Vec<Event>> {
        // First finish what an earlier run left half done.
        self.resume_inflight().await?;
        self.flush().await;
        let mut ev = std::mem::take(&mut self.held);
        ev.append(&mut self.sync_once().await?);
        while let Some(dev) = self.links_todo.first().cloned() {
            self.add_my_phone(&dev).await?;
            self.links_todo.remove(0);
            self.save()?;
            ev.append(&mut std::mem::take(&mut self.held));
        }
        while let Some(gh) = self.commits_todo.first().cloned() {
            if self.chats.contains_key(&gh) {
                self.commit(&gh, Op::CommitPending, vec![]).await?;
            }
            self.commits_todo.remove(0);
            self.save()?;
            ev.append(&mut std::mem::take(&mut self.held));
        }
        self.guard_pc(&mut ev).await?;
        // Quiet closes whose time has come (best effort, next sync again).
        let _ = self.run_wills().await;
        ev.append(&mut std::mem::take(&mut self.held));
        while let Some(h) = self.heal_todo.first().cloned() {
            self.heal(&h).await?;
            self.heal_todo.remove(0);
            self.save()?;
            ev.append(&mut std::mem::take(&mut self.held));
        }
        while let Some((gh, user, drop)) = self.rejoin_todo.first().cloned() {
            self.do_rejoin(&gh, &user, &drop).await?;
            self.rejoin_todo.remove(0);
            self.save()?;
            ev.append(&mut std::mem::take(&mut self.held));
        }
        self.backup_if_needed().await?;
        // Our-server history backup, a little each sync (best effort).
        let _ = self.hist_if_needed(&mut ev).await;
        // My mailbox changes by itself now and then (best effort; a chat
        // that couldn't be told is tried again next sync).
        let _ = self.rotate_if_due().await;
        // Anonymous call tickets for later calls (best effort).
        let _ = self.refill_call_tickets_if_low().await;
        // Today's anonymous channel pass (every account asks, follower or
        // not, so asking says nothing).
        let _ = self.refill_pass_if_needed().await;
        ev.append(&mut std::mem::take(&mut self.held));
        // Best effort: the server may be an old one without log-in.
        let _ = self.login_if_needed().await;
        // Half the one-time cards used: a new batch (best effort, next sync
        // tries again; the last-resort card covers the time between).
        if self.cards_used as usize >= KEY_PACKAGES / 2 {
            let _ = self.publish_cards().await;
        }
        ev.append(&mut self.read_channels().await?);
        self.take_group_joins().await?;
        ev.append(&mut std::mem::take(&mut self.held));
        // Chats I joined since: give them my profile key. Not to chats
        // still waiting for my yes (500명 검수 CW1): that would show a
        // stranger my name/photo before I said yes, and every sync of mine
        // would tell them "online now" (silent ping).
        for id in self.all_chats() {
            if self.invites.iter().any(|(c, _, _)| *c == id) {
                continue;
            }
            let Some(gh) = unhex(&id) else { continue };
            self.share_profile_key(&gh).await?;
            ev.append(&mut std::mem::take(&mut self.held));
        }
        Ok(self.hide_my_chat(ev))
    }

    async fn do_rejoin(&mut self, gh: &[u8], user: &str, drop: &[String]) -> Result<()> {
        // New phone in first, then old ones out: the person never leaves
        // the chat, so nobody sees a "removed" warning.
        if !self.chats.contains_key(gh) {
            return Ok(());
        }
        self.add(&hex(gh), &[user]).await?;
        let Some(c) = self.chats.get(gh) else { return Ok(()) };
        let gone: Vec<LeafNodeIndex> = c
            .mls
            .members()
            .filter(|m| {
                let id = identity::ident_of(m.credential.serialized_content());
                user_of(&id) == user && drop.iter().any(|d| format!("{user}/{d}") == id)
            })
            .map(|m| m.index)
            .collect();
        if !gone.is_empty() {
            self.commit(gh, Op::Remove(gone), vec![]).await?;
        }
        Ok(())
    }

    /// Leave a chat. My phone asks to be removed (only members can carry out
    /// a removal); the first member who is online does it. The chat and its
    /// history are deleted from this phone at once.
    pub async fn leave(&mut self, id: &str) -> Result<()> {
        let (gh, _) = self.chat(id)?;
        self.invites.retain(|(c, _, _)| *c != hex(&gh));
        let me = self.identity();
        let c = self.chats.get_mut(&gh).ok_or(Error::NoChat)?;
        let out = c.mls.leave_group(&self.provider, &self.signer).map_err(mls)?;
        let targets: Vec<QueueRef> = c.roster.iter().filter(|(i, _)| **i != me).map(|(_, q)| q.clone()).collect();
        let bytes = out.to_bytes().map_err(mls)?;
        // The ask goes in the outbox: offline (or a delete password in
        // airplane mode) it still goes out once the network is back.
        self.queue_spread(&targets, &Sealed::Mls { gh: gh.clone(), msg: bytes }, None)?;
        if self.inflight.as_ref().is_some_and(|i| i.gh == gh) {
            self.inflight = None;
        }
        if let Some(mut c) = self.chats.remove(&gh) {
            let _ = c.mls.delete(self.provider.storage());
        }
        self.db.drop_msgs(&gh)?;
        self.save()?;
        if !self.flush().await {
            return Ok(());
        }
        self.backup_if_needed().await
    }

    /// Chats someone put me in that wait for my yes: (chat, who added me).
    pub fn invites(&self) -> Vec<(ChatId, String)> {
        self.invites
            .iter()
            .filter(|(c, _, _)| unhex(c).is_some_and(|gh| self.chats.contains_key(&gh)))
            .map(|(c, u, _)| (c.clone(), u.clone()))
            .collect()
    }

    /// Yes to an invitation: from now on my phone takes part (tells the
    /// others where to write to me). No = `leave`.
    pub async fn accept_invite(&mut self, id: &str) -> Result<()> {
        let (gh, _) = self.chat(id)?;
        let chat = hex(&gh);
        if !self.invites.iter().any(|(c, _, _)| *c == chat) {
            return Ok(());
        }
        self.invites.retain(|(c, _, _)| *c != chat);
        self.save()?;
        let hello = AppMsg::Hello { queue: self.private.r.clone() };
        self.send_app(&gh, &hello).await?;
        // Now they may see my name and photo.
        self.share_profile_key(&gh).await
    }

    // ---- recovery code (대화 복구 키) ----

    fn rk_part(&self, rk: &[u8], label: &[u8]) -> Result<Vec<u8>> {
        Ok(self.provider.crypto().hmac(HashType::Sha2_256, rk, label).map_err(mls)?.as_slice().to_vec())
    }

    /// Turn on the recovery code. Returns the code to show once (the user
    /// writes it down). With it, a brand-new phone can become me again and
    /// ask my chats to take it back, even if all my phones are gone.
    pub async fn enable_recovery(&mut self) -> Result<String> {
        if let Some(old) = self.recovery.clone() {
            let slot = self.rk_part(&old, b"burumy backup slot v0")?;
            let token = self.rk_part(&old, b"burumy backup put v0")?;
            match self.ds.backup_delete(BackupDelete { slot, token }).await {
                Ok(()) | Err(DsErr { code: 404, .. }) => {}
                Err(e) => return Err(e.into()),
            }
        }
        let rk = self.provider.rand().random_vec(20).map_err(mls)?;
        self.recovery = Some(rk.clone());
        self.backed_up.clear();
        self.save()?;
        self.backup_if_needed().await?;
        Ok(recovery_code(&rk))
    }

    async fn backup_if_needed(&mut self) -> Result<()> {
        let Some(rk) = self.recovery.clone() else { return Ok(()) };
        let mut chats: Vec<(String, Vec<(String, QueueRef)>)> = self
            .chats
            .iter()
            .map(|(gh, c)| (hex(gh), c.roster.iter().map(|(a, b)| (a.clone(), b.clone())).collect()))
            .collect();
        chats.sort_by(|a, b| a.0.cmp(&b.0));
        let b = Backup { user: self.user.clone(), uik_sk: self.uik.0.clone(), uik_pub: self.uik.1.clone(), chats, hist: self.hist_key() };
        let plain = serde_json::to_vec(&b).map_err(mls)?;
        let h = self.sha(&plain)?;
        if h == self.backed_up && now() < self.backed_up_at.saturating_add(BACKUP_REFRESH_SECS) {
            return Ok(());
        }
        let slot = self.rk_part(&rk, b"burumy backup slot v0")?;
        let key = self.rk_part(&rk, b"burumy backup key v0")?;
        let token = self.rk_part(&rk, b"burumy backup put v0")?;
        let nonce = self.provider.rand().random_vec(12).map_err(mls)?;
        let mut blob = nonce.clone();
        blob.extend(
            self.provider
                .crypto()
                .aead_encrypt(openmls_traits::types::AeadType::ChaCha20Poly1305, &key, &plain, &nonce, &slot)
                .map_err(mls)?,
        );
        self.ds.backup_put(BackupPut { slot, token, blob }).await?;
        self.backed_up = h;
        self.backed_up_at = now();
        self.save()
    }

    /// A brand-new phone, with the recovery code: becomes me again (same
    /// identity key), takes my old phones out of the phone book and asks
    /// every chat to swap them for this phone. History is not recovered.
    pub async fn recover(code: &str, device: &str, ds: D, db: Db) -> Result<Self> {
        let rk = parse_recovery_code(code).ok_or(Error::Other("not a recovery code"))?;
        let c = store::safe_crypto::SafeCrypto::new().map_err(mls)?;
        let part = |l: &[u8]| -> Result<Vec<u8>> { Ok(c.hmac(HashType::Sha2_256, &rk, l).map_err(mls)?.as_slice().to_vec()) };
        let slot = part(b"burumy backup slot v0")?;
        let key = part(b"burumy backup key v0")?;
        let got = ds.backup_get(BackupGet { slot: slot.clone() }).await?;
        if got.blob.len() < 12 {
            return Err(Error::Other("backup damaged"));
        }
        let plain = c
            .aead_decrypt(openmls_traits::types::AeadType::ChaCha20Poly1305, &key, &got.blob[12..], &got.blob[..12], &slot)
            .map_err(|_| Error::Other("wrong recovery code"))?;
        let b: Backup = serde_json::from_slice(&plain).map_err(mls)?;
        let mut old: Vec<String> = b
            .chats
            .iter()
            .flat_map(|(_, r)| r.iter().map(|(i, _)| i.clone()))
            .filter(|i| user_of(i) == b.user)
            .map(|i| i.split('/').nth(1).unwrap_or_default().to_string())
            .filter(|d| d != device)
            .collect();
        old.sort();
        old.dedup();
        for d in &old {
            let ts = now();
            let sig = c.sign(SignatureScheme::ED25519, &unpublish_sig_text(&b.user, d, ts), &b.uik_sk).map_err(mls)?;
            // Already gone is fine.
            let _ = ds.unpublish(Unpublish { user: b.user.clone(), device: d.clone(), ts, sig }).await;
        }
        let link = LinkSecret { user: b.user.clone(), uik_private: b.uik_sk.clone(), uik_public: b.uik_pub.clone() };
        let mut me = Self::create_linked(&link, device, ds, db).await?;
        me.recovery = Some(rk);
        me.save()?;
        me.expect = b.chats.iter().map(|(gid, _)| (gid.clone(), now())).collect();
        me.hist_came_back(&b.hist, &b.chats.iter().map(|(g, _)| g.clone()).collect::<Vec<_>>(), true);
        me.save()?;
        for (gid, roster) in &b.chats {
            let Some(gh) = unhex(gid) else { continue };
            let sig = c.sign(SignatureScheme::ED25519, &rejoin_text(&gh, &b.user, device, &old), &b.uik_sk).map_err(mls)?;
            let s = Sealed::Rejoin { gh: gh.clone(), user: b.user.clone(), device: device.to_string(), drop: old.clone(), sig, ask: me.my_ask().ok() };
            for (ident, q) in roster {
                if user_of(ident) != b.user {
                    let _ = me.post(q, &s).await;
                }
            }
        }
        // The old "my phones" chat went with the lost phones: start a new one.
        me.make_my_chat().await?;
        // This phone keeps the history backup going (the old one is gone).
        if !b.hist.is_empty() {
            let _ = me.set_history_backup(true).await;
        }
        Ok(me)
    }

    async fn sync_once(&mut self) -> Result<Vec<Event>> {
        let mut events = vec![];
        if !self.welcome_waiting.is_empty() {
            self.fetch_welcomes(&mut events).await;
        }
        if !self.mls_waiting.is_empty() {
            self.fetch_big_changes(&mut events).await;
        }
        for which in 0..2 + self.old_private.len() {
            loop {
                let mb = self.mailbox(which);
                let ts = now();
                let sig = mb.auth.sign(&fetch_sig_text(&mb.r.qid, mb.after, ts)).map_err(mls)?;
                let got = self.ds.fetch(Fetch { qid: mb.r.qid.clone(), after: mb.after, ts, sig }).await?;
                if got.items.is_empty() {
                    break;
                }
                let mut last = mb.after;
                for it in got.items {
                    last = it.seq;
                    let mb = self.mailbox(which);
                    // A broken or foreign envelope is skipped, never fatal.
                    if let Some(s) = self.open_envelope(mb, &it.blob) {
                        // First-contact letters carry only the hour (the
                        // server keeps no exact time there): no clock check.
                        self.arrived = if which == 0 { 0 } else { it.at };
                        self.handle(s, &mut events).await;
                        self.arrived = 0;
                    }
                }
                self.mailbox_mut(which).after = last;
                self.save()?;
                let mb = self.mailbox(which);
                let ts = now();
                let sig = mb.auth.sign(&ack_sig_text(&mb.r.qid, last, ts)).map_err(mls)?;
                let q = mb.r.qid.clone();
                self.ds.ack(Ack { qid: q, upto: last, ts, sig }).await?;
            }
        }
        // Old mailboxes past their time are emptied and dropped.
        let t = now();
        if self.rotate_todo.is_empty() && self.old_private.iter().any(|(_, until)| *until < t) {
            // Closed on the server too (best effort; 30-day clean-up else).
            for i in (0..self.old_private.len()).rev() {
                if self.old_private[i].1 < t {
                    let _ = self.close_mailbox(i + 2).await;
                    self.old_private.remove(i);
                }
            }
            self.save()?;
        }
        Ok(events)
    }

    /// 0 = first-contact mailbox, 1 = private mailbox, 2.. = old private ones.
    fn mailbox(&self, i: usize) -> &Mailbox {
        match i {
            0 => &self.intro,
            1 => &self.private,
            n => &self.old_private[n - 2].0,
        }
    }
    fn mailbox_mut(&mut self, i: usize) -> &mut Mailbox {
        match i {
            0 => &mut self.intro,
            1 => &mut self.private,
            n => &mut self.old_private[n - 2].0,
        }
    }

    /// Join a chat from its welcome letter (checks every phone first).
    async fn join_welcome(&mut self, gh: Vec<u8>, welcome: Vec<u8>, roster: Vec<(String, QueueRef)>, given: Option<room::RoomData>, ev: &mut Vec<Event>) {
        if self.chats.contains_key(&gh) {
            return;
        }
        let Ok(MlsMessageBodyIn::Welcome(w)) = MlsMessageIn::tls_deserialize_exact(&welcome).map(|m| m.extract()) else {
            return;
        };
        let Ok(staged) = StagedWelcome::new_from_welcome(&self.provider, &join_cfg(), w, None) else { return };
        // Check every phone in the chat before joining.
        let mut bad = None;
        let mut changed = vec![];
        let mut fakes = vec![];
        let seen: Vec<(Vec<u8>, Vec<u8>)> = staged.members().map(|m| (m.credential.serialized_content().to_vec(), m.signature_key.clone())).collect();
        for (cred, sk) in seen {
            match identity::check(self.provider.crypto(), &cred, &sk) {
                None => bad = Some(format!("{} has no valid certificate", identity::ident_of(&cred))),
                Some((id, uik)) => match self.pin_state(user_of(&id), &uik) {
                    // Pinned only when our phone book agrees (v3 검수 A2).
                    Ok(PinState::New) => match self.book_agrees(user_of(&id), &uik).await {
                        Some(true) => {
                            let _ = self.set_pin(user_of(&id), &uik, false);
                        }
                        Some(false) => fakes.push(id),
                        None => {}
                    },
                    Ok(PinState::Same) => {}
                    Ok(PinState::Changed { verified: true }) => bad = Some(format!("verified person {} changed key", user_of(&id))),
                    Ok(PinState::Changed { verified: false }) => changed.push(user_of(&id).to_string()),
                    Err(_) => bad = Some("store".into()),
                },
            }
        }
        if let Some(reason) = bad {
            ev.push(Event::JoinRefused { reason });
            return;
        }
        changed.sort();
        changed.dedup();
        for user in changed {
            ev.push(Event::IdentityChanged { user });
        }
        let adder = staged
            .welcome_sender()
            .map(|l| identity::ident_of(l.credential().serialized_content()))
            .unwrap_or_default();
        let Ok(g) = staged.into_group(&self.provider) else { return };
        self.cards_used += 1;
        let mut r: BTreeMap<String, QueueRef> = roster.into_iter().collect();
        r.insert(self.identity(), self.private.r.clone());
        // The chat's maker is leaf 0 (first in the tree).
        let creator = g
            .member(LeafNodeIndex::new(0))
            .map(|c| user_of(&identity::ident_of(c.serialized_content())).to_string())
            .unwrap_or_default();
        let room = given.unwrap_or(room::RoomData { creator, ..Default::default() });
        let epoch = g.epoch().as_u64();
        let after = room::users_in(&g);
        let me = self.identity();
        // A new phone of someone already here (me) is not a "joined".
        let first_of_mine = !g.members().any(|m| {
            let id = identity::ident_of(m.credential.serialized_content());
            id != me && user_of(&id) == self.user
        });
        self.chats.insert(gh.clone(), Chat { mls: g, roster: r, later: vec![], room });
        self.prune_roster(&gh);
        // Put in by someone else, not asked for: an invitation. The
        // app shows it (or keeps it hidden by my "who may add me"
        // setting); my phone stays quiet in it until I say yes.
        let chat = hex(&gh);
        for member in fakes {
            ev.push(Event::IdentityProblem { chat: chat.clone(), member });
        }
        let t = now();
        let mine = user_of(&adder) == self.user;
        let asked = self.asked.iter().any(|(c, _)| *c == chat) || self.expect.iter().any(|(c, _)| *c == chat);
        let invited = !mine && !asked;
        if invited {
            self.invites.retain(|(c, _, _)| *c != chat);
            self.invites.push((chat.clone(), user_of(&adder).to_string(), t));
        }
        self.expect.retain(|(c, at)| *c != chat && t <= at + joins::ASK_WAIT_SECS);
        let _ = self.save();
        ev.push(Event::Joined { chat: hex(&gh) });
        // My own "joined" line (same id the others made).
        let mut before = after.clone();
        if first_of_mine {
            before.remove(&self.user);
        }
        self.membership_events(&gh, &before, &after, &Default::default(), &adder, epoch, ev);
        if !invited {
            let hello = AppMsg::Hello { queue: self.private.r.clone() };
            let _ = self.send_app(&gh, &hello).await;
        }
    }

    /// After a rule-breaking change: the admin present with the lowest
    /// place in the tree (one phone, so not everyone commits at once)
    /// undoes it.
    fn plan_heal(&mut self, gh: &[u8], committer: &str, b: room::Broken) {
        if b.added.is_empty() && b.removed.is_empty() {
            return;
        }
        let Some(c) = self.chats.get(gh) else { return };
        let levels = c.room.levels();
        let breaker = user_of(committer).to_string();
        let first = c
            .mls
            .members()
            .filter(|m| {
                let u = user_of(&identity::ident_of(m.credential.serialized_content())).to_string();
                u != breaker && levels.user(&u) >= levels.kick && levels.user(&u) >= levels.invite
            })
            .map(|m| m.index)
            .min();
        if first != Some(c.mls.own_leaf_index()) {
            return;
        }
        self.heal_todo.push(Heal { gh: gh.to_vec(), breaker, back: b.removed, out: b.added });
        let _ = self.save();
    }

    async fn heal(&mut self, h: &Heal) -> Result<()> {
        let id = hex(&h.gh);
        if !self.chats.contains_key(&h.gh) {
            return Ok(());
        }
        let mut out = h.out.clone();
        out.push(h.breaker.clone());
        for u in out {
            if u != self.user && self.chats.get(&h.gh).is_some_and(|c| room::users_in(&c.mls).contains(&u)) {
                // Best effort: one failing (e.g. already gone) doesn't stop the rest.
                let _ = self.remove(&id, &u).await;
            }
        }
        let back: Vec<&str> = h
            .back
            .iter()
            .filter(|u| self.chats.get(&h.gh).is_some_and(|c| !room::users_in(&c.mls).contains(u.as_str())))
            .map(|u| u.as_str())
            .collect();
        if !back.is_empty() {
            let _ = self.add(&id, &back).await;
        }
        Ok(())
    }

    /// Fetch big welcome letters still waiting in the file store. A network
    /// problem keeps them for the next sync (with the chat's letters that
    /// came meanwhile); a missing or broken one is dropped.
    async fn fetch_welcomes(&mut self, ev: &mut Vec<Event>) {
        let waiting = std::mem::take(&mut self.welcome_waiting);
        for mut w in waiting {
            if self.chats.contains_key(&w.gh) {
                continue;
            }
            match self.download(&w.at).await {
                Ok(plain) => {
                    let Ok(Sealed::Welcome { gh, welcome, roster, room }) = serde_json::from_slice::<Sealed>(&plain) else { continue };
                    if gh != w.gh {
                        continue;
                    }
                    self.join_welcome(gh.clone(), welcome, roster, room, ev).await;
                    if let Some(c) = self.chats.get_mut(&gh) {
                        c.later.append(&mut w.held);
                        self.drain(&gh, ev).await;
                    }
                }
                Err(Error::Ds(e)) if is_transient(&e) && w.tries + 1 < WELCOME_TRIES => {
                    w.tries += 1;
                    self.welcome_waiting.push(w);
                }
                Err(_) => {}
            }
        }
        let _ = self.save();
    }

    /// One chat letter (change or message): kept in order, then applied.
    async fn take_mls(&mut self, gh: Vec<u8>, msg: Vec<u8>, ev: &mut Vec<Event>) {
        let Some(c) = self.chats.get_mut(&gh) else {
            // A chat whose big welcome is still being fetched: keep
            // its letters for after the join.
            if let Some(w) = self.welcome_waiting.iter_mut().find(|w| w.gh == gh)
                && w.held.len() < MAX_WAITING_LETTERS
            {
                w.held.push(msg);
                let _ = self.save();
            }
            return;
        };
        // Step 13: someone who was in the chat (and so knows its
        // handle and my mailbox) could send piles of "future"
        // letters that wait forever. Real ones are at most a few
        // changes ahead; unreadable or far-ahead ones are dropped,
        // and only so many wait.
        let cur = c.mls.epoch().as_u64();
        let Ok(pm) = MlsMessageIn::tls_deserialize_exact(&msg).map_err(|_| ()).and_then(|x| x.try_into_protocol_message().map_err(|_| ())) else {
            return;
        };
        if pm.epoch().as_u64() > cur + MAX_EPOCHS_AHEAD {
            return;
        }
        if c.later.len() >= MAX_WAITING_LETTERS {
            c.later.remove(0);
        }
        c.later.push(msg);
        self.drain(&gh, ev).await;
    }

    /// Fetch big chat changes left in the file store (see `Sealed::MlsAt`).
    async fn fetch_big_changes(&mut self, ev: &mut Vec<Event>) {
        let waiting = std::mem::take(&mut self.mls_waiting);
        for mut w in waiting {
            match self.download(&w.at).await {
                Ok(msg) => self.take_mls(w.gh, msg, ev).await,
                Err(Error::Ds(e)) if is_transient(&e) && w.tries + 1 < WELCOME_TRIES => {
                    w.tries += 1;
                    self.mls_waiting.push(w);
                }
                Err(_) => {}
            }
        }
        let _ = self.save();
    }

    async fn handle(&mut self, s: Sealed, ev: &mut Vec<Event>) {
        match s {
            Sealed::WelcomeAt { gh, at } => {
                if self.chats.contains_key(&gh) || at.size > WELCOME_MAX {
                    return;
                }
                if !self.welcome_waiting.iter().any(|w| w.at.id == at.id) {
                    self.welcome_waiting.push(WaitingWelcome { gh, at, tries: 0, held: vec![] });
                }
                self.fetch_welcomes(ev).await;
            }
            Sealed::Welcome { gh, welcome, roster, room: given } => self.join_welcome(gh, welcome, roster, given, ev).await,
            Sealed::Mls { gh, msg } => self.take_mls(gh, msg, ev).await,
            Sealed::MlsAt { gh, at } => {
                if at.size > WELCOME_MAX || !(self.chats.contains_key(&gh) || self.welcome_waiting.iter().any(|w| w.gh == gh)) {
                    return;
                }
                if !self.mls_waiting.iter().any(|w| w.at.id == at.id) {
                    self.mls_waiting.push(WaitingWelcome { gh, at, tries: 0, held: vec![] });
                }
                self.fetch_big_changes(ev).await;
            }
            Sealed::LinkDone { device, sig } => {
                let ok = self
                    .provider
                    .crypto()
                    .verify_signature(SignatureScheme::ED25519, &link_done_text(&self.user, &device), &self.uik.1, &sig)
                    .is_ok();
                if ok && self.pending_links.contains(&device) {
                    self.pending_links.retain(|d| *d != device);
                    self.links_todo.push(device);
                    let _ = self.save();
                }
            }
            Sealed::PhoneJoin { device, kind, ts, sig } => self.take_phone_join(device, kind, ts, sig, ev),
            Sealed::History { gh, msgs, sig } => {
                let ok = self
                    .provider
                    .crypto()
                    .verify_signature(SignatureScheme::ED25519, &history_text(&gh, &msgs), &self.uik.1, &sig)
                    .is_ok();
                if !ok || !self.chats.contains_key(&gh) {
                    return;
                }
                let Ok(list) = serde_json::from_slice::<Vec<StoredMsg>>(&msgs) else { return };
                // Older messages go before anything that arrived live.
                let pairs: Vec<(String, Vec<u8>)> =
                    list.iter().filter_map(|m| serde_json::to_vec(m).ok().map(|v| (m.id.clone(), v))).collect();
                let _ = self.db.add_old_msgs(&gh, &pairs);
                self.state_from_history(&gh, &list);
                let _ = self.save();
                ev.push(Event::HistoryArrived { chat: hex(&gh), count: list.len() });
            }
            Sealed::Rejoin { gh, user, device, drop, sig, ask } => {
                let Some(c) = self.chats.get(&gh) else { return };
                let is_member = c.mls.members().any(|m| user_of(&identity::ident_of(m.credential.serialized_content())) == user);
                let Ok(Some(pin)) = self.get_pin(&user) else { return };
                let ok = self
                    .provider
                    .crypto()
                    .verify_signature(SignatureScheme::ED25519, &rejoin_text(&gh, &user, &device, &drop), &pin.uik, &sig)
                    .is_ok();
                if ok && is_member && user != self.user {
                    if let Some(a) = &ask {
                        let _ = self.remember_ask(&user, a);
                    }
                    self.rejoin_todo.push((gh, user, drop));
                    let _ = self.save();
                }
            }
            Sealed::Direct { gh, from, id, kind, body, sig } => self.receive_direct(&gh, from, id, kind, body, sig, ev),
            Sealed::ChannelInvite { from, to, link, name, ts, sig } => self.take_channel_invite(from, to, link, name, ts, sig, ev).await,
            // Only a new phone reads Link (in finish_link); channel
            // envelopes come in channel boxes (channel.rs).
            Sealed::Link { .. } | Sealed::ChannelJoin { .. } | Sealed::ChannelKeys { .. } | Sealed::GroupJoin { .. } => {}
        }
    }

    /// Process every waiting message whose epoch has come; keep later ones.
    async fn drain(&mut self, gh: &[u8], ev: &mut Vec<Event>) {
        // Changes that could not be read yet (실전 시험 2026-12-02: a leave
        // proposal reaches me after the change that carries it out, since
        // they come from two different phones, each with its own time
        // blur). Tried again after anything else is read, and kept for the
        // next sync, instead of dropped (which left the phone stuck on the
        // old epoch, getting nothing more from that chat).
        let mut parked: Vec<Vec<u8>> = vec![];
        loop {
            let Some(c) = self.chats.get_mut(gh) else { return };
            let cur = c.mls.epoch().as_u64();
            let mut idx = None;
            let mut stale = vec![];
            for (i, m) in c.later.iter().enumerate() {
                if parked.contains(m) {
                    continue;
                }
                let Ok(pm) = MlsMessageIn::tls_deserialize_exact(m).map_err(|_| ()).and_then(|x| x.try_into_protocol_message().map_err(|_| ())) else {
                    stale.push(i);
                    continue;
                };
                let e = pm.epoch().as_u64();
                if e == cur {
                    idx = Some(i);
                    break;
                }
                if e < cur {
                    // An old-epoch message can still be readable (we keep 3
                    // past epochs); try it, drop it if not.
                    idx = Some(i);
                    break;
                }
            }
            for i in stale.into_iter().rev() {
                c.later.remove(i);
            }
            let Some(i) = idx else { return };
            let m = c.later.remove(i);
            if self.process(gh, &m, ev).await {
                // Back in the queue; not tried again until something else
                // is read.
                if let Some(c) = self.chats.get_mut(gh) {
                    c.later.push(m.clone());
                }
                parked.push(m);
            } else {
                parked.clear();
            }
        }
    }

    /// true = a change for my current epoch I can't read yet (keep it).
    async fn process(&mut self, gh: &[u8], m: &[u8], ev: &mut Vec<Event>) -> bool {
        let Some(c) = self.chats.get_mut(gh) else { return false };
        let Ok(pm) = MlsMessageIn::tls_deserialize_exact(m).map_err(|_| ()).and_then(|x| x.try_into_protocol_message().map_err(|_| ())) else {
            return false;
        };
        let msg_epoch = pm.epoch().as_u64();
        let retry = pm.content_type() == ContentType::Commit && msg_epoch == c.mls.epoch().as_u64();
        let Ok(p) = c.mls.process_message(&self.provider, pm) else { return retry };
        self.handle_processed(gh, msg_epoch, p, ev).await;
        false
    }

    async fn handle_processed(&mut self, gh: &[u8], msg_epoch: u64, p: ProcessedMessage, ev: &mut Vec<Event>) {
        let chat = hex(gh);
        let Some(c) = self.chats.get_mut(gh) else { return };
        let from = identity::ident_of(p.credential().serialized_content());
        match p.into_content() {
            ProcessedMessageContent::ApplicationMessage(a) => {
                let Ok(app) = serde_json::from_slice::<AppMsg>(&a.into_bytes()) else { return };
                match app {
                    AppMsg::Hello { queue } => {
                        c.roster.insert(from, queue);
                    }
                    AppMsg::Roster { entries } => {
                        for (i, q) in entries {
                            c.roster.entry(i).or_insert(q);
                        }
                        self.prune_roster(gh);
                    }
                    AppMsg::Data { id, mut ts, kind, body, state_key } => {
                        if self.arrived > 0 && !self.trust_sender_clock && ts.abs_diff(self.arrived) > CLOCK_SLACK {
                            ts = self.arrived;
                        }
                        let m = StoredMsg { n: 0, id, from, ts, kind, body, state_key, epoch: msg_epoch, redacted: false };
                        self.receive_event(gh, m, ev);
                    }
                    AppMsg::Ephemeral { kind, body } => self.receive_ephemeral(gh, &from, &kind, &body, ev),
                }
            }
            ProcessedMessageContent::StagedCommitMessage(sc) => {
                let removed_me = sc.self_removed();
                let mut problems = vec![];
                let mut added = vec![];
                for a in sc.add_proposals() {
                    let leaf = a.add_proposal().key_package().leaf_node();
                    let cred = leaf.credential().serialized_content();
                    match identity::check(self.provider.crypto(), cred, leaf.signature_key().as_slice()) {
                        None => problems.push(identity::ident_of(cred)),
                        Some((id, uik)) => added.push((id, uik)),
                    }
                }
                for (id, uik) in added {
                    // A person seen before with another key: warn.
                    match self.pin_state(user_of(&id), &uik) {
                        Ok(PinState::Changed { .. }) => ev.push(Event::IdentityChanged { user: user_of(&id).to_string() }),
                        Ok(PinState::New) => match self.book_agrees(user_of(&id), &uik).await {
                            // Pinned only when our phone book has the same
                            // key: a member can't teach me a fake key for
                            // someone (v3 검수 A2).
                            Some(true) => {
                                let _ = self.set_pin(user_of(&id), &uik, false);
                            }
                            Some(false) => problems.push(id),
                            None => {}
                        },
                        _ => {}
                    }
                }
                for member in problems {
                    ev.push(Event::IdentityProblem { chat: chat.clone(), member });
                }
                let was_mine = self.is_my_chat(gh);
                let Some(c) = self.chats.get_mut(gh) else { return };
                let before = room::users_in(&c.mls);
                let mut left = room::leavers(&c.mls, &sc);
                // People who left a will (quiet close) go by their own wish.
                left.extend(self.will_leavers(gh));
                let Some(c) = self.chats.get_mut(gh) else { return };
                let committer = from.clone();
                if c.mls.merge_staged_commit(&self.provider, *sc).is_err() {
                    return;
                }
                if removed_me || !c.mls.is_active() {
                    // Put out by someone without the level (a changed app):
                    // the room's admin puts me back (see heal_todo), so keep
                    // my messages and take the way back in without asking.
                    let levels = c.room.levels();
                    let by = user_of(&committer).to_string();
                    let wrongly = by != self.user && levels.user(&by) < levels.kick && !left.contains(&self.user);
                    let _ = c.mls.delete(self.provider.storage());
                    self.chats.remove(gh);
                    if wrongly {
                        ev.push(Event::RuleBroken { chat: chat.clone(), by: committer.clone(), what: format!("removed {} without the level to remove", self.user) });
                        self.expect.retain(|(c, _)| *c != chat);
                        self.expect.push((chat.clone(), now()));
                    } else {
                        let _ = self.db.drop_msgs(gh);
                    }
                    let _ = self.save();
                    // Out of my own "my phones" chat: my phone unlinked me.
                    if was_mine && removed_me {
                        ev.push(Event::Unlinked);
                    }
                    ev.push(Event::Removed { chat });
                    return;
                }
                let after = room::users_in(&c.mls);
                let epoch = c.mls.epoch().as_u64();
                let broken = self.membership_events(gh, &before, &after, &left, &committer, epoch, ev);
                self.plan_heal(gh, &committer, broken);
                self.prune_roster(gh);
                ev.push(Event::MembersChanged { chat });
            }
            ProcessedMessageContent::ProposalMessage(p) => {
                // Only "remove me" proposals are expected (someone leaving).
                // Anything else (remove someone else, add, …) would make my
                // phone carry out a change the sender may not make: dropped
                // and shown (v3 검수 A1).
                let own = match (p.proposal(), p.sender()) {
                    (Proposal::Remove(r), Sender::Member(l)) => r.removed() == *l,
                    _ => false,
                };
                if !own {
                    ev.push(Event::RuleBroken { chat, by: from, what: "proposal".into() });
                    return;
                }
                if c.mls.store_pending_proposal(self.provider.storage(), *p).is_err() {
                    return;
                }
                // The member with the lowest place in the tree (not leaving)
                // carries it out, so not everyone commits at once. Others do
                // it when they next send something.
                let leaving: Vec<LeafNodeIndex> = c
                    .mls
                    .pending_proposals()
                    .filter_map(|q| match q.proposal() {
                        Proposal::Remove(r) => Some(r.removed()),
                        _ => match q.sender() {
                            Sender::Member(l) => Some(*l),
                            _ => None,
                        },
                    })
                    .collect();
                let first = c.mls.members().map(|m| m.index).filter(|i| !leaving.contains(i)).min();
                if first == Some(c.mls.own_leaf_index()) && !self.commits_todo.contains(&gh.to_vec()) {
                    self.commits_todo.push(gh.to_vec());
                }
                let _ = self.save();
            }
            _ => {}
        }
    }
}

/// Seal and send to a mailbox without a device (a log-in screen that
/// only passes on an order, login.rs).
pub(crate) async fn post_with<D: DsApi>(provider: &BurumyProvider, ds: &D, q: &QueueRef, s: &Sealed) -> Result<()> {
    post_plain_with(provider, ds, q, serde_json::to_vec(s).map_err(mls)?).await
}

async fn post_plain_with<D: DsApi>(provider: &BurumyProvider, ds: &D, q: &QueueRef, mut plain: Vec<u8>) -> Result<()> {
    // A wrong-size lock (from a broken or hostile peer) would make
    // libcrux panic: refuse it as a permanent error instead.
    if q.hpke_pub.len() != XWING_PUB_LEN {
        return Err(Error::Ds(DsErr { code: 400, epoch: None }));
    }
    let n = plain.len() as u32;
    let mut padded = n.to_be_bytes().to_vec();
    padded.append(&mut plain);
    padded.resize(padded.len().div_ceil(PAD) * PAD, 0);
    let ct = provider.crypto().hpke_seal(SEAL, &q.hpke_pub, SEAL_INFO, &q.qid, &padded).map_err(mls)?;
    let blob = ct.tls_serialize_detached().map_err(mls)?;
    ds.send(burumy_mls_proto::Send { qid: q.qid.clone(), token: q.token.clone(), blob }).await?;
    Ok(())
}
