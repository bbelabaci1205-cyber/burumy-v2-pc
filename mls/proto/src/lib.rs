// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Requests and answers of the Burumy delivery server (v0).
//!
//! What the server can and cannot see is the whole point of this file, so
//! every type says it. In short: the server keeps mailboxes ("queues") with
//! random numbers, takes sealed envelopes for them without knowing who sent
//! them, keeps a public "phone book" of key packages so people can be added to
//! chats, and keeps one counter per chat so two changes to the same chat can't
//! both win. It never learns who is in a chat.

use serde::{Deserialize, Serialize};

/// Bytes as base64 in JSON.
pub mod b64 {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(v: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&STANDARD.encode(v))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let t = String::deserialize(d)?;
        STANDARD.decode(t).map_err(serde::de::Error::custom)
    }
}
/// A list of byte strings as base64 in JSON.
pub mod b64s {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde::{Deserialize, Deserializer, Serializer, ser::SerializeSeq};
    pub fn serialize<S: Serializer>(v: &[Vec<u8>], s: S) -> Result<S::Ok, S::Error> {
        let mut q = s.serialize_seq(Some(v.len()))?;
        for x in v {
            q.serialize_element(&STANDARD.encode(x))?;
        }
        q.end()
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Vec<u8>>, D::Error> {
        Vec::<String>::deserialize(d)?
            .into_iter()
            .map(|t| STANDARD.decode(t).map_err(serde::de::Error::custom))
            .collect()
    }
}

/// Largest sealed envelope the server takes (a message; media goes elsewhere).
pub const MAX_BLOB: usize = 256 * 1024;
/// How far a signed request's clock may be off (seconds).
pub const MAX_SKEW_SECS: u64 = 300;

/// Where to put envelopes for one phone. The token is the "stamp": the server
/// only keeps its hash and takes an envelope only with the right token, so
/// only people the phone gave it to can write. `hpke_pub` is the lock the
/// sender seals the envelope with, so the server can't read even the chat id.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct QueueRef {
    #[serde(with = "b64")]
    pub qid: Vec<u8>,
    #[serde(with = "b64")]
    pub token: Vec<u8>,
    #[serde(with = "b64")]
    pub hpke_pub: Vec<u8>,
}

/// Make a new mailbox. No account: the server can't tie it to a person.
/// `auth_pub` (Ed25519) is the key the owner signs fetches with.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct CreateQueue {
    #[serde(with = "b64")]
    pub auth_pub: Vec<u8>,
    /// SHA-256 of the send token.
    #[serde(with = "b64")]
    pub token_hash: Vec<u8>,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct CreateQueueOk {
    #[serde(with = "b64")]
    pub qid: Vec<u8>,
}

/// Put one sealed envelope in one mailbox. Nothing says who sent it
/// ("sealed sender"); who it is from is inside, signed by MLS.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Send {
    #[serde(with = "b64")]
    pub qid: Vec<u8>,
    #[serde(with = "b64")]
    pub token: Vec<u8>,
    #[serde(with = "b64")]
    pub blob: Vec<u8>,
}

/// Read my mailbox (signed with the mailbox key, fresh time stamp).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Fetch {
    #[serde(with = "b64")]
    pub qid: Vec<u8>,
    /// Only envelopes after this number.
    pub after: u64,
    pub ts: u64,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    pub seq: u64,
    #[serde(with = "b64")]
    pub blob: Vec<u8>,
    /// When the server got it (seconds; 0 = not told). A phone's own clock
    /// can say anything; this one can't be changed by the sender.
    #[serde(default)]
    pub at: u64,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct FetchOk {
    pub items: Vec<Envelope>,
}
/// Delete my envelopes up to and including `upto` (signed like Fetch).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Ack {
    #[serde(with = "b64")]
    pub qid: Vec<u8>,
    pub upto: u64,
    pub ts: u64,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}

/// Phone book: put my phone's key packages (one-time "add me" cards) and its
/// public "first contact" mailbox under my id. This is the only place the
/// server ties anything to an id, and only the first-contact mailbox: chats
/// later move to private mailboxes the server can't tie to anyone.
/// The first identity key seen for a user owns that user in the phone book
/// (until the real login is wired in, docs/DESIGN.md §6); every phone must
/// carry a certificate from it.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Publish {
    pub user: String,
    pub device: String,
    #[serde(with = "b64")]
    pub sign_pub: Vec<u8>,
    /// The person's identity key (same on all their phones) and its
    /// signature over this phone's key ("this phone is mine").
    #[serde(with = "b64")]
    pub uik_pub: Vec<u8>,
    #[serde(with = "b64")]
    pub cert_sig: Vec<u8>,
    pub intro: QueueRef,
    #[serde(with = "b64s")]
    pub key_packages: Vec<Vec<u8>>,
    pub ts: u64,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}
/// Take one key package for every phone of `user` (to add them to a chat).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Claim {
    pub user: String,
    /// "아이디로 못 찾게" (Eric 2026-12-03): the person's find code, from
    /// their QR / invite link or a chat shared with them. A person who
    /// turned hiding on is "not found" without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub find: Option<String>,
    /// 하루 초대 200명 (v1/v2 rule): an anonymous invite pass, spent here.
    /// The server can't tell whose pass it is, so it never learns who
    /// added whom; it only knows one account can't add more than
    /// INVITE_PASSES_PER_DAY people a day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pass: Option<ChanPass>,
    /// Instead of a pass: a token the person being added handed out
    /// themselves (they asked to come in: an invite link, a join request,
    /// their own new phone). See [Ask].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<Ask>,
}

/// Invites one account may send a day (v1 and v2: 200).
pub const INVITE_PASSES_PER_DAY: u32 = 200;
/// Invite passes asked for at once.
pub const INVITE_PASSES_PER_ASK: usize = 20;
/// How long an ask token works (a join request may wait for an admin).
pub const ASK_SECS: u64 = 30 * 24 * 3600;

/// What the VOPRF runs on for an invite pass (own key and words, so a
/// channel pass is no invite pass).
pub fn invite_pass_input(day: u64, ticket: &[u8]) -> Vec<u8> {
    let mut v = b"burumy invite pass v1".to_vec();
    v.extend_from_slice(&day.to_be_bytes());
    v.extend_from_slice(ticket);
    v
}
/// Ask for blind-signed invite passes for `day` (signed with my identity key).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct InvitePasses {
    pub user: String,
    pub day: u64,
    #[serde(with = "b64s")]
    pub blinded: Vec<Vec<u8>>,
    pub ts: u64,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}
pub fn invite_passes_sig_text(user: &str, day: u64, blinded: &[Vec<u8>], ts: u64) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 invite passes".to_vec();
    v.extend_from_slice(&(user.len() as u32).to_be_bytes());
    v.extend_from_slice(user.as_bytes());
    v.extend_from_slice(&day.to_be_bytes());
    for b in blinded {
        v.extend_from_slice(&(b.len() as u32).to_be_bytes());
        v.extend_from_slice(b);
    }
    v.extend_from_slice(&ts.to_be_bytes());
    v
}
/// "Whoever shows this may add me until `until`", signed with my
/// identity key. It goes inside my join request (or my new phone's
/// rejoin), so the admin who lets me in spends no invite of their own.
/// The server keeps nothing: it checks the signature at the claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    pub until: u64,
    #[serde(with = "b64")]
    pub nonce: Vec<u8>,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}
pub fn ask_sig_text(user: &str, until: u64, nonce: &[u8]) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 ask".to_vec();
    for s in [user.as_bytes(), nonce] {
        v.extend_from_slice(&(s.len() as u32).to_be_bytes());
        v.extend_from_slice(s);
    }
    v.extend_from_slice(&until.to_be_bytes());
    v
}

/// Turns "아이디로 못 찾게" on (`find_hash` = SHA-256 of the find code) or
/// off (None), signed with the person's identity key.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct DirHide {
    pub user: String,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "b64_opt")]
    pub find_hash: Option<Vec<u8>>,
    pub ts: u64,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}
pub fn hide_sig_text(user: &str, find_hash: Option<&[u8]>, ts: u64) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 hide".to_vec();
    for s in [user.as_bytes(), find_hash.unwrap_or_default()] {
        v.extend_from_slice(&(s.len() as u32).to_be_bytes());
        v.extend_from_slice(s);
    }
    v.extend_from_slice(&ts.to_be_bytes());
    v
}

pub mod b64_opt {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(v: &Option<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
        match v {
            Some(b) => super::b64::serialize(b, s),
            None => s.serialize_none(),
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u8>>, D::Error> {
        let t: Option<String> = Option::deserialize(d)?;
        use base64::{Engine, engine::general_purpose::STANDARD};
        t.map(|t| STANDARD.decode(t).map_err(serde::de::Error::custom)).transpose()
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClaimedDevice {
    pub device: String,
    #[serde(with = "b64")]
    pub key_package: Vec<u8>,
    pub intro: QueueRef,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct ClaimOk {
    pub devices: Vec<ClaimedDevice>,
}

/// Change counter for one chat. `gh` is a random handle that only members
/// know (not the MLS group id). The server keeps (epoch, hash of the
/// current "turn key"); only members can work out the turn key, from the
/// chat's own secrets. The server never sees the change itself.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct SeqInit {
    #[serde(with = "b64")]
    pub gh: Vec<u8>,
    #[serde(with = "b64")]
    pub key_hash: Vec<u8>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SeqCommit {
    #[serde(with = "b64")]
    pub gh: Vec<u8>,
    pub epoch: u64,
    /// This epoch's turn key (its hash must match what the server has).
    #[serde(with = "b64")]
    pub key: Vec<u8>,
    /// Hash of the next epoch's turn key.
    #[serde(with = "b64")]
    pub next_hash: Vec<u8>,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct SeqOk {
    pub epoch: u64,
}

/// Text that a mailbox fetch / ack signs.
pub fn fetch_sig_text(qid: &[u8], after: u64, ts: u64) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 fetch".to_vec();
    v.extend_from_slice(qid);
    v.extend_from_slice(&after.to_be_bytes());
    v.extend_from_slice(&ts.to_be_bytes());
    v
}
pub fn ack_sig_text(qid: &[u8], upto: u64, ts: u64) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 ack".to_vec();
    v.extend_from_slice(qid);
    v.extend_from_slice(&upto.to_be_bytes());
    v.extend_from_slice(&ts.to_be_bytes());
    v
}
/// Text that a phone-book publish signs.
pub fn publish_sig_text(p: &Publish) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 publish".to_vec();
    for s in [p.user.as_bytes(), p.device.as_bytes(), &p.sign_pub, &p.uik_pub, &p.cert_sig, &p.intro.qid, &p.intro.token, &p.intro.hpke_pub] {
        v.extend_from_slice(&(s.len() as u32).to_be_bytes());
        v.extend_from_slice(s);
    }
    for k in &p.key_packages {
        v.extend_from_slice(&(k.len() as u32).to_be_bytes());
        v.extend_from_slice(k);
    }
    v.extend_from_slice(&p.ts.to_be_bytes());
    v
}

/// What a person's identity key signs to vouch for one of their phones.
pub fn cert_payload(ident: &str, device_sign_pub: &[u8]) -> Vec<u8> {
    let mut v = b"burumy device cert v0".to_vec();
    v.extend_from_slice(&(ident.len() as u32).to_be_bytes());
    v.extend_from_slice(ident.as_bytes());
    v.extend_from_slice(device_sign_pub);
    v
}

/// Take one of my phones out of the phone book (lost phone). Signed with my
/// identity key.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Unpublish {
    pub user: String,
    pub device: String,
    pub ts: u64,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}
pub fn unpublish_sig_text(user: &str, device: &str, ts: u64) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 unpublish".to_vec();
    for s in [user.as_bytes(), device.as_bytes()] {
        v.extend_from_slice(&(s.len() as u32).to_be_bytes());
        v.extend_from_slice(s);
    }
    v.extend_from_slice(&ts.to_be_bytes());
    v
}

/// Recovery backup: one sealed blob per recovery code. `slot` and `token`
/// are made from the code; the server can't read the blob or link it to a
/// person. First put sets the token; later puts must show it.
///
/// A recovery backup not refreshed for this long is deleted (Eric 12-03:
/// "장기간 미접속 시 삭제"). The slot is random, so the server learns no
/// one's last visit from it.
pub const BACKUP_KEEP_SECS: u64 = 182 * 24 * 3600;
/// Phones in use put their backup up again at least this often.
pub const BACKUP_REFRESH_SECS: u64 = 30 * 24 * 3600;
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct BackupPut {
    #[serde(with = "b64")]
    pub slot: Vec<u8>,
    #[serde(with = "b64")]
    pub token: Vec<u8>,
    #[serde(with = "b64")]
    pub blob: Vec<u8>,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct BackupGet {
    #[serde(with = "b64")]
    pub slot: Vec<u8>,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct BackupGetOk {
    #[serde(with = "b64")]
    pub blob: Vec<u8>,
}
/// Delete a recovery backup (a new code replaces the old one).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct BackupDelete {
    #[serde(with = "b64")]
    pub slot: Vec<u8>,
    #[serde(with = "b64")]
    pub token: Vec<u8>,
}

// ---- password log-in (Eric 2026-12-02 "비밀번호 로그인 추가") ----
// A new phone can become me with my ID and password. My phone puts up to
// LOGIN_SLOTS sealed copies of what a new phone needs (normal, hide,
// delete password); each is opened with a key made from that password
// (Argon2id on the phone; the server never sees a password). The server
// keeps only a hash of a proof made from the same key, hands the sealed
// copy to whoever shows a matching proof, and locks after LOGIN_TRIES
// wrong proofs in a row (until my phone puts new copies).

/// Most sealed copies per person (normal + hide + delete password).
/// (12-04: + the account password, which quietly closes the account.)
pub const LOGIN_SLOTS: usize = 4;
/// Wrong tries in a row before log-in by password is locked.
pub const LOGIN_TRIES: u32 = 10;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoginSlot {
    /// SHA-256 of the proof (32 bytes).
    #[serde(with = "b64")]
    pub verifier: Vec<u8>,
    #[serde(with = "b64")]
    pub blob: Vec<u8>,
}
/// Replace all my sealed copies (signed with my identity key). An empty
/// list turns log-in by password off.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct LoginPut {
    pub user: String,
    pub slots: Vec<LoginSlot>,
    pub ts: u64,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}
pub fn login_put_sig_text(user: &str, slots: &[LoginSlot], ts: u64) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 login put".to_vec();
    v.extend_from_slice(&(user.len() as u32).to_be_bytes());
    v.extend_from_slice(user.as_bytes());
    v.extend_from_slice(&(slots.len() as u32).to_be_bytes());
    for s in slots {
        for b in [&s.verifier, &s.blob] {
            v.extend_from_slice(&(b.len() as u32).to_be_bytes());
            v.extend_from_slice(b);
        }
    }
    v.extend_from_slice(&ts.to_be_bytes());
    v
}
/// Password hardening with the server's secret (12-03, Eric: fix what
/// can be fixed now): before using a password key, the phone asks the server to
/// mix in a secret only the server holds (an oblivious PRF, RFC 9497,
/// ristretto255). The server never sees the password key (it is blinded),
/// and someone who copies the server's database can't test passwords
/// offline without that secret. Counts as one try (see LOGIN_TRIES).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct LoginOprf {
    pub user: String,
    /// Blinded element (32 bytes).
    #[serde(with = "b64")]
    pub blinded: Vec<u8>,
    /// My own phone putting copies: signed with my identity key, then it
    /// is not a try and works while log-in is locked. Empty for a new phone.
    #[serde(default)]
    pub ts: u64,
    #[serde(with = "b64", default)]
    pub sig: Vec<u8>,
}
pub fn login_oprf_sig_text(user: &str, blinded: &[u8], ts: u64) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 login oprf".to_vec();
    v.extend_from_slice(&(user.len() as u32).to_be_bytes());
    v.extend_from_slice(user.as_bytes());
    v.extend_from_slice(blinded);
    v.extend_from_slice(&ts.to_be_bytes());
    v
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct LoginOprfOk {
    /// Evaluated element (32 bytes).
    #[serde(with = "b64")]
    pub evaluated: Vec<u8>,
}

/// Delete my whole account (12-03): every phone, cards, log-in copies,
/// profile. Signed with my identity key. The ID can't be taken again for
/// ACCOUNT_HOLD_SECS (nobody can pose as me right away).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct AccountDelete {
    pub user: String,
    pub ts: u64,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}
/// One year (Eric 12-04): the same for a normal delete and a quiet close,
/// so how long an ID stays locked never tells which of the two it was.
pub const ACCOUNT_HOLD_SECS: u64 = 365 * 24 * 3600;
/// Quiet close (account password, Eric 12-04): the account stays as it is
/// (findable by ID, profile kept) until `at`, then the server deletes it
/// the same way as `AccountDelete`. Its log-in copies go at once. The
/// phone has already told each chat, end-to-end, when to let it go (see
/// core/src/will.rs): the server learns only "this account ends at `at`".
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct AccountClose {
    pub user: String,
    /// When (seconds since 1970) the account is deleted.
    pub at: u64,
    pub ts: u64,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}
/// The latest a quiet close may be put (a phone with hundreds of chats:
/// 14 days + 2 days per chat, capped by the phone).
pub const ACCOUNT_CLOSE_MAX_SECS: u64 = 400 * 24 * 3600;
pub fn account_close_sig_text(user: &str, at: u64, ts: u64) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 account close".to_vec();
    v.extend_from_slice(&(user.len() as u32).to_be_bytes());
    v.extend_from_slice(user.as_bytes());
    v.extend_from_slice(&at.to_be_bytes());
    v.extend_from_slice(&ts.to_be_bytes());
    v
}
pub fn account_delete_sig_text(user: &str, ts: u64) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 account delete".to_vec();
    v.extend_from_slice(&(user.len() as u32).to_be_bytes());
    v.extend_from_slice(user.as_bytes());
    v.extend_from_slice(&ts.to_be_bytes());
    v
}

/// Close one of my mailboxes for good (an old one after rotation, or all of
/// them when the account goes). Signed with the mailbox key.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct QueueDelete {
    #[serde(with = "b64")]
    pub qid: Vec<u8>,
    pub ts: u64,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}
pub fn queue_delete_sig_text(qid: &[u8], ts: u64) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 queue delete".to_vec();
    v.extend_from_slice(qid);
    v.extend_from_slice(&ts.to_be_bytes());
    v
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct LoginGet {
    pub user: String,
    #[serde(with = "b64")]
    pub proof: Vec<u8>,
}
/// `blob` is empty when the proof was wrong; `left` = wrong tries left
/// before the lock. Locked: HTTP 423. Nothing put up: 404.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct LoginGetOk {
    #[serde(with = "b64")]
    pub blob: Vec<u8>,
    pub left: u32,
}

// ---- media (step 6) ----
// Photos, videos, files: the phone encrypts them with a fresh key and
// uploads only ciphertext in equal-size chunks; the key travels inside the
// MLS message. The server sees a random id, a chunk count and when.

/// Plaintext bytes per chunk (each chunk is padded to this, so the server
/// learns the size only to the nearest 64 KB).
pub const MEDIA_CHUNK: usize = 64 * 1024;
/// Largest file: 2 GB.
pub const MEDIA_MAX_CHUNKS: u32 = 32 * 1024;

/// Start an upload. `id` is 32 random bytes chosen by the phone; `token`
/// (32 random bytes) is needed to write chunks.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct BlobCreate {
    #[serde(with = "b64")]
    pub id: Vec<u8>,
    #[serde(with = "b64")]
    pub token: Vec<u8>,
    pub chunks: u32,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct BlobPut {
    #[serde(with = "b64")]
    pub id: Vec<u8>,
    #[serde(with = "b64")]
    pub token: Vec<u8>,
    pub index: u32,
    #[serde(with = "b64")]
    pub data: Vec<u8>,
}
/// Anyone with the id may download (it is useless without the key).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct BlobGet {
    #[serde(with = "b64")]
    pub id: Vec<u8>,
    pub index: u32,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct BlobGetOk {
    #[serde(with = "b64")]
    pub data: Vec<u8>,
}
/// Which pieces of my upload the server already has (to continue after a
/// broken connection). Needs the write token.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct BlobHave {
    #[serde(with = "b64")]
    pub id: Vec<u8>,
    #[serde(with = "b64")]
    pub token: Vec<u8>,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct BlobHaveOk {
    pub have: Vec<u32>,
}

// ---- push wake-ups (step 7) ----

/// Ask the server to wake my phone when something arrives in this mailbox.
/// `wake` is opaque to the server: it hands the bytes, as they are, to our
/// push gateway (which sends an EMPTY wake-up through Apple/Google). Empty =
/// stop waking. Signed with the mailbox key.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct QueueWake {
    #[serde(with = "b64")]
    pub qid: Vec<u8>,
    #[serde(with = "b64")]
    pub wake: Vec<u8>,
    pub ts: u64,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}
/// Most bytes a wake can be (a sealed one is ~1.7 KB).
pub const MAX_WAKE: usize = 4096;
/// X-Wing (draft 6) sizes: public key and KEM output. libcrux panics on
/// other sizes, so check before opening anything from outside.
pub const XWING_PUB_LEN: usize = 1216;
pub const XWING_CT_LEN: usize = 1120;
/// A sealed wake starts with this; then `wake_frame`.
pub const WAKE_MAGIC: &[u8] = b"BWK0";
/// HPKE info for sealed wakes (X-Wing, HKDF-SHA256, ChaCha20-Poly1305, like
/// envelopes; empty aad).
pub const WAKE_INFO: &[u8] = b"burumy wake v0";

// ---- reports ----

/// A report: what the reporter chose to show (the reported message, their
/// note), signed with their identity key and sealed to the operator's report
/// key. The delivery server only keeps the sealed bytes until the operator
/// reads them with `burumy-reports`.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct ReportPut {
    #[serde(with = "b64")]
    pub blob: Vec<u8>,
}
pub const REPORT_MAGIC: &[u8] = b"BRP0";
pub const REPORT_INFO: &[u8] = b"burumy report v0";
pub const MAX_REPORT: usize = 96 * 1024;
/// Most reports waiting to be read (then the server says "full").
pub const MAX_REPORTS_WAITING: i64 = 100_000;
pub fn report_sig_text(body: &[u8]) -> Vec<u8> {
    let mut v = b"burumy report sig v0".to_vec();
    v.extend_from_slice(body);
    v
}

/// Sealed to an operator key (wakes, reports) = magic ‖ kem_output length
/// (u32) ‖ kem_output ‖ ciphertext.
pub fn op_frame(magic: &[u8], kem_output: &[u8], ciphertext: &[u8]) -> Vec<u8> {
    let mut v = magic.to_vec();
    v.extend_from_slice(&(kem_output.len() as u32).to_be_bytes());
    v.extend_from_slice(kem_output);
    v.extend_from_slice(ciphertext);
    v
}

/// (kem_output, ciphertext) of something sealed to an operator key.
pub fn op_unframe<'a>(magic: &[u8], b: &'a [u8]) -> Option<(&'a [u8], &'a [u8])> {
    let rest = b.strip_prefix(magic)?;
    let n = u32::from_be_bytes(rest.get(..4)?.try_into().ok()?) as usize;
    let kem = rest.get(4..4 + n)?;
    Some((kem, rest.get(4 + n..)?))
}
/// At most one wake-up per mailbox in this many seconds.
pub const WAKE_GAP_SECS: u64 = 10;

pub fn wake_sig_text(qid: &[u8], wake: &[u8], ts: u64) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 wake".to_vec();
    v.extend_from_slice(qid);
    v.extend_from_slice(&(wake.len() as u32).to_be_bytes());
    v.extend_from_slice(wake);
    v.extend_from_slice(&ts.to_be_bytes());
    v
}

// ---- profiles (step 8) ----
// Name, photo, bio: encrypted on the phone with the person's profile key,
// which only people in a chat with them get. The server keeps one sealed,
// padded blob per user id and can't read it.

pub const MAX_PROFILE: usize = 8 * 1024;

/// Write my profile blob. Signed with my identity key (the one the phone book
/// has for this user).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct ProfilePut {
    pub user: String,
    #[serde(with = "b64")]
    pub blob: Vec<u8>,
    pub ts: u64,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct ProfileGet {
    pub user: String,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct ProfileGetOk {
    #[serde(with = "b64")]
    pub blob: Vec<u8>,
}
pub fn profile_sig_text(user: &str, blob: &[u8], ts: u64) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 profile".to_vec();
    v.extend_from_slice(&(user.len() as u32).to_be_bytes());
    v.extend_from_slice(user.as_bytes());
    v.extend_from_slice(&(blob.len() as u32).to_be_bytes());
    v.extend_from_slice(blob);
    v.extend_from_slice(&ts.to_be_bytes());
    v
}

// ---- channels (step 9) ----
// A channel's posts go into a "feed": an append-only list under a random id.
// Only holders of the feed's write key (the channel's admins) can add; anyone
// with the id can read, but posts are sealed with the channel key from the
// invite link. Subscribers are not known to the server or to each other.

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedCreate {
    #[serde(with = "b64")]
    pub id: Vec<u8>,
    #[serde(with = "b64")]
    pub write_pub: Vec<u8>,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedPost {
    #[serde(with = "b64")]
    pub id: Vec<u8>,
    #[serde(with = "b64")]
    pub blob: Vec<u8>,
    pub ts: u64,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}
/// Read posts after `after`. Each item's blob is ts (8 bytes, big end) ‖
/// write-key signature (64) ‖ the posted blob.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedRead {
    #[serde(with = "b64")]
    pub id: Vec<u8>,
    pub after: u64,
}
/// A follower's reaction to one post. `handle` is a per-post secret only
/// that person's phones know (the server keeps its hash, so only they can
/// change or take back the reaction); `blob` is the emoji sealed with the
/// channel key (`REACT_BLOB` bytes), empty = take it back.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedReact {
    #[serde(with = "b64")]
    pub id: Vec<u8>,
    pub seq: u64,
    #[serde(with = "b64")]
    pub handle: Vec<u8>,
    #[serde(with = "b64")]
    pub blob: Vec<u8>,
    /// Needed for a new reaction (not to change or take back one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pass: Option<ChanPass>,
}
pub const REACT_BLOB: usize = 12 + 32 + 16;
/// One more view of a post (no name, just a count).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedView {
    #[serde(with = "b64")]
    pub id: Vec<u8>,
    pub seq: u64,
    /// One view per pass per post counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pass: Option<ChanPass>,
}
/// Views and sealed reactions of some posts (at most `MAX_STATS_SEQS`).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedStats {
    #[serde(with = "b64")]
    pub id: Vec<u8>,
    pub seqs: Vec<u64>,
}
pub const MAX_STATS_SEQS: usize = 50;
/// Newest reactions returned per post (counts beyond are in `reactions`).
pub const MAX_REACT_BLOBS: usize = 2000;
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct PostStats {
    pub seq: u64,
    pub views: u64,
    pub reactions: u64,
    #[serde(with = "b64s")]
    pub blobs: Vec<Vec<u8>>,
    /// Comments under the post (older servers: 0).
    #[serde(default)]
    pub comments: u64,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedStatsOk {
    pub posts: Vec<PostStats>,
}
// ---- public addresses (groups and channels people can find / join) ----

/// What anyone sees of a listed group or channel (public on purpose).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AddrInfo {
    pub name: String,
    pub about: String,
    pub members: u64,
    pub channel: bool,
    /// Joining needs an admin's yes.
    pub approval: bool,
    /// Small photo (≤ MAX_ADDR_PHOTO bytes), empty = none.
    #[serde(with = "b64", default)]
    pub photo: Vec<u8>,
}
pub const MAX_ADDR_PHOTO: usize = 48 * 1024;
/// The join card: opaque to the server (the phone reads it).
/// "Sent as my channel" (310): an admin's phone signs with the channel's
/// address key that `user` may speak for chat `chat` at `code` until
/// `until` (unix seconds).
pub fn speak_for_sig_text(code: &str, chat: &str, user: &str, until: u64) -> Vec<u8> {
    format!("burumy speak for v0|{code}|{chat}|{user}|{until}").into_bytes()
}
pub const MAX_ADDR_CARD: usize = 16 * 1024;
/// Take or update an address. The first put claims it for `owner_pub`;
/// after that every change is signed by the key that holds it.
/// `info` Some = listed in search.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AddrPut {
    pub name: String,
    #[serde(with = "b64")]
    pub owner_pub: Vec<u8>,
    #[serde(with = "b64")]
    pub card: Vec<u8>,
    pub info: Option<AddrInfo>,
    pub ts: u64,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct AddrGet {
    pub name: String,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct AddrGetOk {
    #[serde(with = "b64")]
    pub card: Vec<u8>,
    pub info: Option<AddrInfo>,
    /// The key that holds the address (checks what its admins signed).
    #[serde(with = "b64", default)]
    pub owner_pub: Vec<u8>,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct AddrDel {
    pub name: String,
    pub ts: u64,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}
/// May this ID be taken? Asked while typing at sign-up (no account yet).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct NameCheck {
    pub id: String,
}
/// `why` = "" (free) / "reserved" / "lookalike" / "mark"; `claim` =
/// system / owner / sale for held IDs (owner and sale open with a code).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct NameCheckOk {
    pub why: String,
    #[serde(default)]
    pub claim: String,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct AddrSearch {
    pub term: String,
    pub limit: u32,
}
/// 공개방 지킴이 (operator's guard account): every listed address, page by
/// page (names after `after`). Needs the guard key the operator set on
/// the server (BURUMY_GUARD_KEY); a server without one answers 404.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct AddrList {
    pub key: String,
    #[serde(default)]
    pub after: String,
    pub limit: u32,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct AddrListOk {
    pub items: Vec<AddrHit>,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct AddrHit {
    pub name: String,
    pub info: AddrInfo,
    #[serde(with = "b64", default)]
    pub card: Vec<u8>,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct AddrSearchOk {
    pub items: Vec<AddrHit>,
}
/// Address names: 1–64 of a-z 0-9 _ .
/// A new account's ID: 2–32 of a–z, 0–9, '.', '_', '-', starting with a
/// letter or digit (no capitals, spaces, other alphabets or emoji, so no
/// ID can look like someone else's).
pub fn user_id_ok(u: &str) -> bool {
    (2..=32).contains(&u.len())
        && u.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'_' || b == b'-')
        && u.as_bytes()[0].is_ascii_alphanumeric()
}

/// Words only our own accounts may use anywhere in an ID or a public
/// address (same list as the name service, server/trust/src/names.rs).
pub const OUR_WORDS: &[&str] = &["admin", "official", "burumy", "support"];

/// An ID or address held back: one of our words in it (dots, dashes and
/// underscores ignored), or on the server's own list.
pub fn name_reserved(n: &str, extra: &[String]) -> bool {
    let bare: String = n.chars().filter(|c| !matches!(c, '.' | '_' | '-')).collect::<String>().to_ascii_lowercase();
    OUR_WORDS.iter().any(|w| bare.contains(w)) || extra.iter().any(|x| *x == bare)
}

pub fn addr_name_ok(n: &str) -> bool {
    (1..=64).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}
pub fn addr_put_sig_text(r: &AddrPut) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 addr put".to_vec();
    let mut info = vec![];
    if let Some(i) = &r.info {
        info.push(1);
        for part in [i.name.as_bytes(), i.about.as_bytes(), &i.photo] {
            info.extend_from_slice(&(part.len() as u32).to_be_bytes());
            info.extend_from_slice(part);
        }
        info.extend_from_slice(&i.members.to_be_bytes());
        info.push(i.channel as u8);
        info.push(i.approval as u8);
    }
    for part in [r.name.as_bytes(), &r.owner_pub, &r.card, &info] {
        v.extend_from_slice(&(part.len() as u32).to_be_bytes());
        v.extend_from_slice(part);
    }
    v.extend_from_slice(&r.ts.to_be_bytes());
    v
}
/// A public channel's web page (/ch/<address>, Telegram's t.me/s/…): the
/// posts its admins chose to show OUTSIDE encryption, so people without
/// the app can read them. Only for a listed public address; every change
/// is signed with the address key. One post per call (bodies stay small).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WebPost {
    pub id: String,
    pub text: String,
    pub ts: u64,
    /// A small JPEG (≤ MAX_WEB_PHOTO), empty = none. Not sent back by
    /// `AddrWebGet` (see `AddrWebPhoto`).
    #[serde(with = "b64", default)]
    pub photo: Vec<u8>,
}
pub const MAX_WEB_POSTS: usize = 50;
pub const MAX_WEB_TEXT: usize = 16 * 1024;
pub const MAX_WEB_PHOTO: usize = 96 * 1024;
/// Page on/off (off forgets every post), plus one post to add or change
/// and ids to take off.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AddrWebPut {
    pub name: String,
    pub on: bool,
    pub post: Option<WebPost>,
    #[serde(default)]
    pub drop: Vec<String>,
    pub ts: u64,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct AddrWebGet {
    pub name: String,
}
/// Posts newest first; `photo` is empty here, `has_photo` says one exists.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct AddrWebGetOk {
    pub on: bool,
    pub posts: Vec<WebPostRow>,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct WebPostRow {
    pub id: String,
    pub text: String,
    pub ts: u64,
    pub has_photo: bool,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct AddrWebPhoto {
    pub name: String,
    pub id: String,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct AddrWebPhotoOk {
    #[serde(with = "b64")]
    pub photo: Vec<u8>,
}
/// Addresses whose web page is on (for 공개 글 검색, public on purpose).
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AddrWebList {}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct AddrWebListOk {
    pub names: Vec<String>,
}
/// 공개 글 검색: words in the posts public channels put on their web page
/// (already public at /ch/<address>; the words travel in the body only).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct AddrWebSearch {
    pub term: String,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct AddrWebSearchOk {
    pub hits: Vec<WebHit>,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct WebHit {
    pub name: String,
    pub info: AddrInfo,
    pub id: String,
    pub text: String,
    pub ts: u64,
}
pub const MAX_WEB_HITS: usize = 50;
pub fn addr_web_sig_text(r: &AddrWebPut) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 addr web".to_vec();
    let mut parts: Vec<Vec<u8>> = vec![r.name.as_bytes().to_vec(), vec![r.on as u8]];
    match &r.post {
        Some(p) => {
            parts.push(vec![1]);
            parts.push(p.id.as_bytes().to_vec());
            parts.push(p.text.as_bytes().to_vec());
            parts.push(p.ts.to_be_bytes().to_vec());
            parts.push(p.photo.clone());
        }
        None => parts.push(vec![0]),
    }
    for d in &r.drop {
        parts.push(d.as_bytes().to_vec());
    }
    for part in parts {
        v.extend_from_slice(&(part.len() as u32).to_be_bytes());
        v.extend_from_slice(&part);
    }
    v.extend_from_slice(&r.ts.to_be_bytes());
    v
}
pub fn addr_del_sig_text(name: &str, ts: u64) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 addr del".to_vec();
    v.extend_from_slice(&(name.len() as u32).to_be_bytes());
    v.extend_from_slice(name.as_bytes());
    v.extend_from_slice(&ts.to_be_bytes());
    v
}

/// "Who I am" for our small services (call pass, trust list): signed with
/// my identity key; the server answers with a short-lived token the
/// service checks at `/_matrix/federation/v1/openid/userinfo` (same shape
/// as Matrix OpenID, so the services work unchanged).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct IdToken {
    pub user: String,
    pub ts: u64,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct IdTokenOk {
    pub token: String,
    pub expires_in: u64,
}
pub const ID_TOKEN_SECS: u64 = 3600;

/// Call tickets (12-03, Eric: the call server must not learn who calls).
/// My phone gets blind-signed tickets from the delivery server ahead of
/// time (signed as me, VOPRF RFC 9497, the server can't see the ticket),
/// then hands one to the call-pass service with a call: the service asks
/// the delivery server "is this ticket good and unused?" and learns only
/// "some Burumy user". The LiveKit name is random per call.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct CallTickets {
    pub user: String,
    /// Blinded elements (32 bytes each), at most CALL_TICKETS_PER_ASK.
    #[serde(with = "b64s")]
    pub blinded: Vec<Vec<u8>>,
    pub ts: u64,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct CallTicketsOk {
    /// Evaluated elements, same order.
    #[serde(with = "b64s")]
    pub evaluated: Vec<Vec<u8>>,
    /// One proof for the whole batch (made with the public key below).
    #[serde(with = "b64")]
    pub proof: Vec<u8>,
}
pub const CALL_TICKETS_PER_ASK: usize = 8;
/// Tickets one person may get in a day (each call uses one).
pub const CALL_TICKETS_PER_DAY: u32 = 64;
pub fn call_tickets_sig_text(user: &str, blinded: &[Vec<u8>], ts: u64) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 call tickets".to_vec();
    v.extend_from_slice(&(user.len() as u32).to_be_bytes());
    v.extend_from_slice(user.as_bytes());
    for b in blinded {
        v.extend_from_slice(&(b.len() as u32).to_be_bytes());
        v.extend_from_slice(b);
    }
    v.extend_from_slice(&ts.to_be_bytes());
    v
}
/// The ticket key's public half: phones keep the first one they saw, so
/// the server can't give each person their own key (that would tie
/// tickets to people).
#[derive(Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CallKey {}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct CallKeyOk {
    #[serde(with = "b64")]
    pub public: Vec<u8>,
}
/// Spend a ticket (asked by the call-pass service, not by phones).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct CallRedeem {
    /// The random ticket (32 bytes).
    #[serde(with = "b64")]
    pub ticket: Vec<u8>,
    /// The phone's VOPRF output for it (64 bytes).
    #[serde(with = "b64")]
    pub output: Vec<u8>,
}
/// 계정 상태 · 이의신청 (2026-12-04): a paused person sees why and until
/// when, and can ask the operator to look again (one open appeal at a
/// time; after a "no", again after APPEAL_AGAIN_SECS).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Standing {
    pub user: String,
    /// Some = send this appeal (10..=1000 characters).
    #[serde(default)]
    pub appeal: Option<String>,
    pub ts: u64,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StandingOk {
    pub paused: bool,
    /// 0 = for good (when paused).
    pub until: u64,
    pub why: String,
    /// "" none · "open" waiting · "rejected" · "accepted" · "shortened".
    pub appeal: String,
    /// The operator's answer (shown to the person).
    pub answer: String,
    /// When a new appeal may be sent (0 = now).
    pub appeal_after: u64,
}
/// The operator's notice every app shows (e.g. maintenance). Same for all.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NoticeGet {}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NoticeOk {
    /// Empty = no notice.
    pub text: String,
    /// "info" or "maint".
    pub kind: String,
    /// 0 = until taken down.
    pub until: u64,
    pub at: u64,
}
pub const APPEAL_MIN_CHARS: usize = 10;
pub const APPEAL_MAX_CHARS: usize = 1000;
pub const APPEAL_AGAIN_SECS: u64 = 7 * 24 * 3600;
pub fn standing_sig_text(user: &str, appeal: Option<&str>, ts: u64) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 standing".to_vec();
    v.extend_from_slice(&(user.len() as u32).to_be_bytes());
    v.extend_from_slice(user.as_bytes());
    let a = appeal.unwrap_or("");
    v.push(appeal.is_some() as u8);
    v.extend_from_slice(&(a.len() as u32).to_be_bytes());
    v.extend_from_slice(a.as_bytes());
    v.extend_from_slice(&ts.to_be_bytes());
    v
}

pub fn id_token_sig_text(user: &str, ts: u64) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 id token".to_vec();
    v.extend_from_slice(&(user.len() as u32).to_be_bytes());
    v.extend_from_slice(user.as_bytes());
    v.extend_from_slice(&ts.to_be_bytes());
    v
}

/// A person's identity key from the phone book (to check things they
/// signed, e.g. channel comments). Counted like a lookup.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct UikGet {
    pub user: String,
    /// As in [Claim]: without it a hidden person answers `open: false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub find: Option<String>,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct UikGetOk {
    #[serde(with = "b64")]
    pub uik: Vec<u8>,
    /// False: the person hid their ID and no find code came (search shows
    /// nothing; their key still checks what they signed).
    #[serde(default = "yes")]
    pub open: bool,
}
fn yes() -> bool {
    true
}
/// A comment under a channel post: sealed with the channel key (the server
/// doesn't learn who wrote it); `handle` lets only its writer delete it.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedComment {
    #[serde(with = "b64")]
    pub id: Vec<u8>,
    pub seq: u64,
    #[serde(with = "b64")]
    pub handle: Vec<u8>,
    #[serde(with = "b64")]
    pub blob: Vec<u8>,
    /// Needed (at most PASS_COMMENTS_PER_DAY comments per pass).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pass: Option<ChanPass>,
}
pub const MAX_COMMENT_BLOB: usize = 4096;
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedCommentOk {
    pub n: u64,
}
/// Delete a comment: by its writer (`handle`) or by an admin (write-key
/// `sig` over `comment_del_sig_text`, fresh `ts`).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedUncomment {
    #[serde(with = "b64")]
    pub id: Vec<u8>,
    pub seq: u64,
    pub n: u64,
    #[serde(with = "b64", default)]
    pub handle: Vec<u8>,
    #[serde(default)]
    pub ts: u64,
    #[serde(with = "b64", default)]
    pub sig: Vec<u8>,
}
pub fn comment_del_sig_text(id: &[u8], seq: u64, n: u64, ts: u64) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 comment delete".to_vec();
    v.extend_from_slice(id);
    v.extend_from_slice(&seq.to_be_bytes());
    v.extend_from_slice(&n.to_be_bytes());
    v.extend_from_slice(&ts.to_be_bytes());
    v
}
/// Comments of one post after number `after` (oldest first, 200 at most;
/// `Envelope.seq` = the comment's number).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedComments {
    #[serde(with = "b64")]
    pub id: Vec<u8>,
    pub seq: u64,
    pub after: u64,
}
pub fn feed_post_sig_text(id: &[u8], blob: &[u8], ts: u64) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 feed post".to_vec();
    v.extend_from_slice(id);
    v.extend_from_slice(&(blob.len() as u32).to_be_bytes());
    v.extend_from_slice(blob);
    v.extend_from_slice(&ts.to_be_bytes());
    v
}

// ---- Channel day passes (500명 검수 CH1-CH3, Eric 2026-12-03 "익명 표") ----
// Views, new reactions and comments need an anonymous pass. Each account
// gets a few a day, blind-signed (VOPRF, like call tickets): the server
// can't tell whose pass it is, but one pass counts once per post, so one
// person can't pump the numbers by 1000 through the relay.

/// A day pass: random ticket + the VOPRF output for (day, ticket).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChanPass {
    pub day: u64,
    #[serde(with = "b64")]
    pub ticket: Vec<u8>,
    #[serde(with = "b64")]
    pub output: Vec<u8>,
}
/// What the VOPRF is run on for a pass (the day is inside, so a pass
/// works only on its own day and the next).
pub fn chan_pass_input(day: u64, ticket: &[u8]) -> Vec<u8> {
    let mut v = b"burumy chan pass v1".to_vec();
    v.extend_from_slice(&day.to_be_bytes());
    v.extend_from_slice(ticket);
    v
}
/// Ask for blind-signed passes for `day` (signed with my identity key).
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedPasses {
    pub user: String,
    pub day: u64,
    #[serde(with = "b64s")]
    pub blinded: Vec<Vec<u8>>,
    pub ts: u64,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedPassesOk {
    /// The pass key (the phone pins the first one it sees).
    #[serde(with = "b64")]
    pub public: Vec<u8>,
    #[serde(with = "b64s")]
    pub evaluated: Vec<Vec<u8>>,
    #[serde(with = "b64")]
    pub proof: Vec<u8>,
}
pub const PASSES_PER_ASK: usize = 2;
/// Passes one account may get for one day (a few phones, reinstalls).
pub const PASSES_PER_DAY: u32 = 6;
/// Comments one pass may write in a day.
pub const PASS_COMMENTS_PER_DAY: u32 = 100;
pub fn feed_passes_sig_text(user: &str, day: u64, blinded: &[Vec<u8>], ts: u64) -> Vec<u8> {
    let mut v = b"burumy-ds-v0 chan passes".to_vec();
    v.extend_from_slice(&(user.len() as u32).to_be_bytes());
    v.extend_from_slice(user.as_bytes());
    v.extend_from_slice(&day.to_be_bytes());
    for b in blinded {
        v.extend_from_slice(&(b.len() as u32).to_be_bytes());
        v.extend_from_slice(b);
    }
    v.extend_from_slice(&ts.to_be_bytes());
    v
}
