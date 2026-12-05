// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Public addresses and invite links for groups (step 8): how people who
//! are not invited by name come in.
//!
//! - A chat gets one "join box" (a hand-made mailbox, its secrets in the
//!   chat's state so every admin can read it) and an address key.
//! - Each way in is a code: a public address ("cats_club") or a private
//!   invite code. The server's address book maps the code to a card
//!   {join box, code}; a listed public address also carries what anyone may
//!   see (name, about, member count, small photo). Rules per code (needs an
//!   admin's yes, most uses, end time, ended) live in the chat's state
//!   (`burumy.joinlink`), so the server can't change them.
//! - Joining sends a request signed with my identity key to the join box.
//!   An admin phone (one that may change state and add people) reads it on
//!   sync: checks the signature against the phone book, the code's rules
//!   and bans, then either adds the person (MLS add, so their phone gets
//!   the chat as for any invite) or, with approval on, writes a request
//!   (`burumy.knock`) that all admins see and answer.
//! - Limits: someone is let in when an admin phone next syncs (not at once
//!   like a server would); the server sees that a join box gets envelopes,
//!   not who sent them; a public listing is public on purpose.
use serde::{Deserialize, Serialize};

use super::*;
use channel::RawBox;
use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use openmls_traits::types::AeadType;
pub use burumy_mls_proto::{AddrInfo, MAX_ADDR_PHOTO, MAX_WEB_PHOTO, MAX_WEB_TEXT, WebPost, addr_name_ok};

const JOINBOX: &str = "burumy.joinbox";
/// To-device kind: the admins' key of a chat's join box.
pub(crate) const ADMKEY: &str = "burumy.admkey";

fn joinbox_aad(gh: &[u8]) -> Vec<u8> {
    [b"burumy joinbox v1".as_slice(), gh].concat()
}
/// Private invite codes (12-03): codes starting "j_" (the app's invite
/// links) are kept under a name made from the code ("h_" + 40 hex) with
/// the card sealed by a key from the code. Only people who have the link
/// can find or read it; the server (or anyone reading its database) can't
/// use it to get in, and doesn't learn which chat it leads to. Every other
/// code (public addresses) stays as it is: anyone may read those.
const CARD_SEAL: &[u8] = b"BCS1";
/// Is this code a private invite code (kept hidden)?
pub fn is_private_code(code: &str) -> bool {
    code.starts_with("j_")
}
fn code_mac(code: &str, label: &[u8]) -> Result<Vec<u8>> {
    let c = store::safe_crypto::SafeCrypto::new().map_err(mls)?;
    Ok(c.hmac(openmls_traits::types::HashType::Sha2_256, code.as_bytes(), label).map_err(mls)?.as_slice().to_vec())
}
/// Where the server keeps a private code.
pub fn hidden_name(code: &str) -> Result<String> {
    Ok(format!("h_{}", hex(&code_mac(code, b"burumy card name v1")?[..20])))
}
fn open_card(code: &str, name: &str, blob: &[u8]) -> Option<Vec<u8>> {
    let rest = blob.strip_prefix(CARD_SEAL)?;
    if rest.len() < 12 + 16 {
        return None;
    }
    let key = code_mac(code, b"burumy card key v1").ok()?;
    let c = store::safe_crypto::SafeCrypto::new().ok()?;
    c.aead_decrypt(AeadType::ChaCha20Poly1305, &key, &rest[12..], &rest[..12], name.as_bytes()).ok()
}
const LINK: &str = "burumy.joinlink";
const KNOCK: &str = "burumy.knock";
const BANNED: &str = "burumy.ban";
/// The app's room settings (engine) and the join helper's log.
const ROOM_CONFIG: &str = "app.burumy.room_config";
const GATE_LOG: &str = "app.burumy.gate_log";

/// 가입 심사 도우미 rules (same as server/gate/src/lib.rs, which the v2
/// helper account ran on the Matrix server; free rules only, the AI check
/// and the trust list's marks stay there for now).
pub mod gate {
    use serde_json::Value;

    pub const LOG_KEEP: usize = 50;
    /// Turned down this often within DOWN_SECS: further requests are
    /// dropped until the day is over (stops guessing by a changed app).
    pub const DOWN_MAX: usize = 3;
    pub const DOWN_SECS: u64 = 24 * 3600;
    const MAX_QUESTIONS: usize = 5;
    const MAX_ANSWER: usize = 300;
    const KNOCK_PREFIX: &str = "burumy-join:";

    /// The answers inside a join request ("burumy-join:" + {"a": [...]}).
    pub fn answers_of(raw: &[String]) -> Vec<String> {
        let one = raw.first().map(String::as_str).unwrap_or_default();
        let Some(rest) = one.strip_prefix(KNOCK_PREFIX) else { return raw.to_vec() };
        let v: Value = serde_json::from_str(rest).unwrap_or(Value::Null);
        v["a"].as_array().map(|a| a.iter().take(MAX_QUESTIONS).map(|x| x.as_str().unwrap_or("").chars().take(MAX_ANSWER).collect()).collect()).unwrap_or_default()
    }

    /// (quiz right answer or None for a written question) per question.
    fn questions(cfg: &Value) -> Vec<Option<usize>> {
        let Some(list) = cfg["join_questions"].as_array() else { return vec![] };
        list.iter()
            .take(MAX_QUESTIONS)
            .filter_map(|v| match v {
                Value::String(s) if !s.trim().is_empty() => Some(None),
                Value::Object(o) => {
                    o.get("q")?.as_str()?;
                    let n = o.get("choices").and_then(Value::as_array).map_or(0, Vec::len);
                    if n == 0 {
                        return Some(None);
                    }
                    let right = o.get("right").and_then(Value::as_u64).map(|r| r as usize);
                    ((2..=6).contains(&n) && right.is_some_and(|r| r < n)).then_some(right)
                }
                _ => None,
            })
            .collect()
    }

    /// "ok" (let in), "quiz" / "empty" / "words" (turned down), or "held"
    /// (left for the admins).
    pub fn screen(cfg: &Value, answers: &[String], name: &str) -> &'static str {
        let g = &cfg["gate"];
        let words: Vec<String> =
            g["words"].as_array().map(|a| a.iter().filter_map(|w| w.as_str()).map(|w| w.trim().to_lowercase()).filter(|w| !w.is_empty()).collect()).unwrap_or_default();
        let text = format!("{} {}", name.to_lowercase(), answers.join(" ").to_lowercase());
        if words.iter().any(|w| text.contains(w.as_str())) {
            return "words";
        }
        let qs = questions(cfg);
        let wrong = qs.iter().enumerate().any(|(i, r)| r.is_some_and(|r| answers.get(i).and_then(|a| a.trim().parse::<usize>().ok()) != Some(r)));
        if wrong {
            return "quiz";
        }
        let need = g["need_answers"].as_bool() != Some(false);
        let empty = qs.iter().enumerate().any(|(i, r)| r.is_none() && answers.get(i).is_none_or(|a| a.trim().chars().count() < 2));
        if need && empty {
            return "empty";
        }
        // Written answers to judge and AI asked for: an admin decides.
        if g["ai"] == true && qs.iter().any(Option::is_none) {
            return "held";
        }
        "ok"
    }
}
/// Most answers to join questions, and their size.
const MAX_ANSWERS: usize = 10;
const MAX_ANSWER: usize = 500;

#[derive(Clone, Serialize, Deserialize)]
struct JoinSecrets {
    req: RawBox,
    #[serde(with = "b64")]
    addr_sk: Vec<u8>,
    #[serde(with = "b64")]
    addr_pub: Vec<u8>,
}

/// The rules of one way in (admins' view).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinLink {
    /// An admin must say yes to each request.
    pub approval: bool,
    /// 0 = no limit.
    #[serde(default)]
    pub max_uses: u64,
    /// Unix seconds; 0 = no end.
    #[serde(default)]
    pub until: u64,
    /// People let in with it so far.
    #[serde(default)]
    pub uses: u64,
    /// Turned off by an admin.
    #[serde(default)]
    pub ended: bool,
    /// Admins' label ("for the newsletter").
    #[serde(default)]
    pub label: String,
    /// Join questions anyone with the link may read before asking (right
    /// answers only as checks, see `Device::gate_public`). None = none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub questions: Option<serde_json::Value>,
}

impl JoinLink {
    fn open_now(&self) -> bool {
        !self.ended && (self.until == 0 || now() <= self.until) && (self.max_uses == 0 || self.uses < self.max_uses)
    }
}

/// What the server's address book holds for a code.
#[derive(Serialize, Deserialize)]
struct Card {
    req: QueueRef,
    code: String,
    /// The chat's id, so the asking phone knows which chat it waits for
    /// (it tells nobody anything without being a member).
    chat: String,
    /// Join questions (`JoinLink::questions`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    questions: Option<serde_json::Value>,
    /// The chat runs a channel: its id (feed hex), what people see.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    channel: Option<String>,
    /// Public channel: its follow link (anyone with the address may read
    /// it, as anyone with the link), so following needs no admin's phone.
    /// Only for a code without approval or use limit, and until `until`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    follow: Option<String>,
    #[serde(default)]
    until: u64,
    /// The channel's write key (checks the keys an admin sends to someone
    /// who asked to follow).
    #[serde(default, with = "b64", skip_serializing_if = "Vec::is_empty")]
    channel_pub: Vec<u8>,
}

/// How long a "sent as my channel" proof holds (the phone makes a new one
/// as it sends, so a removed admin's old proof runs out).
const SPEAK_DAYS: u64 = 30;

/// How long an unanswered request is shown as waiting.
pub const ASK_WAIT_SECS: u64 = 14 * 24 * 3600;

/// A listed group or channel found in search.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicAddr {
    pub name: String,
    pub info: AddrInfo,
    pub chat: ChatId,
}

/// Someone waiting for an admin's yes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinRequest {
    pub user: String,
    pub code: String,
    pub answers: Vec<String>,
    pub ts: u64,
    /// Asking to follow a channel: where its keys go if let in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inbox: Option<QueueRef>,
}

fn join_text(req_qid: &[u8], code: &str, user: &str, answers: &[String], ts: u64, inbox: Option<&QueueRef>) -> Vec<u8> {
    let mut v = b"burumy group join v0".to_vec();
    let mut parts: Vec<&[u8]> = vec![req_qid, code.as_bytes(), user.as_bytes()];
    parts.extend(answers.iter().map(|a| a.as_bytes()));
    v.extend_from_slice(&(answers.len() as u32).to_be_bytes());
    for p in parts {
        v.extend_from_slice(&(p.len() as u32).to_be_bytes());
        v.extend_from_slice(p);
    }
    v.extend_from_slice(&ts.to_be_bytes());
    if let Some(i) = inbox {
        v.extend_from_slice(b"inbox");
        for p in [&i.qid, &i.token, &i.hpke_pub] {
            v.extend_from_slice(&(p.len() as u32).to_be_bytes());
            v.extend_from_slice(p);
        }
    }
    v
}

impl<D: DsApi> Device<D> {
    fn state_json<T: serde::de::DeserializeOwned>(&self, gh: &[u8], kind: &str, key: &str) -> Option<T> {
        let m = self.chats.get(gh)?.room.state.get(&format!("{kind}\0{key}"))?;
        serde_json::from_slice(&m.body).ok()
    }

    fn can_admit(&self, gh: &[u8]) -> bool {
        let Some(c) = self.chats.get(gh) else { return false };
        let l = c.room.levels();
        let me = l.user(&self.user);
        me >= l.invite && me >= l.needed(KNOCK, true) && me >= l.needed(LINK, true)
    }

    async fn joinbox(&mut self, gh: &[u8]) -> Result<JoinSecrets> {
        if let Some(s) = self.join_secrets(gh) {
            return Ok(s);
        }
        if self.state_json::<serde_json::Value>(gh, JOINBOX, "").is_some() {
            // Sealed, and the admins' key hasn't reached this phone yet.
            return Err(Error::Other("waiting for the admins' key"));
        }
        let req = self.raw_box().await?;
        let (addr_sk, addr_pub) = self.provider.crypto().signature_key_gen(SignatureScheme::ED25519).map_err(mls)?;
        let s = JoinSecrets { req, addr_sk, addr_pub };
        self.put_join_secrets(gh, &s, true).await?;
        Ok(s)
    }

    // ---- the join box's secrets: admins only (12-03) ----
    //
    // The join box's secrets (address key, request box) are chat state, and
    // chat state reaches every member. So they are sealed with an admins'
    // key that only admins' phones get (to-device, signed, per phone). When
    // an admin is taken down (or the secrets were ever in the clear), one
    // admin's phone makes new secrets: a new address key takes over every
    // address (signed by the old one), a new request box, a new admins' key.

    fn admin_key(&self, gh: &[u8]) -> Option<Vec<u8>> {
        self.db.get(NS_APP, &[b"admkey:".as_slice(), gh].concat()).ok().flatten().filter(|k| k.len() == 32)
    }

    fn shared_with(&self, gh: &[u8]) -> Vec<String> {
        self.db.get(NS_APP, &[b"admshared:".as_slice(), gh].concat()).ok().flatten().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn set_shared_with(&self, gh: &[u8], v: &[String]) -> Result<()> {
        self.db.apply(&[(NS_APP, [b"admshared:".as_slice(), gh].concat(), Some(serde_json::to_vec(v).map_err(mls)?))])?;
        Ok(())
    }

    fn is_admitter(&self, gh: &[u8], user: &str) -> bool {
        let Some(c) = self.chats.get(gh) else { return false };
        let l = c.room.levels();
        let u = l.user(user);
        u >= l.invite && u >= l.needed(KNOCK, true) && u >= l.needed(LINK, true)
    }

    /// Can this phone read the chat's join box secrets (admins only)?
    pub fn holds_join_secrets(&self, chat: &str) -> bool {
        unhex(chat).is_some_and(|gh| self.join_secrets(&gh).is_some())
    }

    /// The join box's secrets, if this phone may read them.
    fn join_secrets(&self, gh: &[u8]) -> Option<JoinSecrets> {
        let v = self.state_json::<serde_json::Value>(gh, JOINBOX, "")?;
        let Some(sealed) = v["sealed"].as_str() else {
            // Old, in the clear (before 12-03): rotated soon by an admin.
            return serde_json::from_value(v).ok();
        };
        let blob = B64.decode(sealed).ok()?;
        let key = self.admin_key(gh)?;
        if blob.len() < 12 + 16 {
            return None;
        }
        let pt = self.provider.crypto().aead_decrypt(AeadType::ChaCha20Poly1305, &key, &blob[12..], &blob[..12], &joinbox_aad(gh)).ok()?;
        serde_json::from_slice(&pt).ok()
    }

    /// Write the secrets sealed; `new_key` = a fresh admins' key (and share
    /// it again from scratch).
    async fn put_join_secrets(&mut self, gh: &[u8], s: &JoinSecrets, new_key: bool) -> Result<()> {
        let key = match self.admin_key(gh) {
            Some(k) if !new_key => k,
            _ => {
                let k = self.provider.rand().random_vec(32).map_err(mls)?;
                self.db.apply(&[(NS_APP, [b"admkey:".as_slice(), gh].concat(), Some(k.clone()))])?;
                self.set_shared_with(gh, &[])?;
                k
            }
        };
        let nonce = self.provider.rand().random_vec(12).map_err(mls)?;
        let ct = self
            .provider
            .crypto()
            .aead_encrypt(AeadType::ChaCha20Poly1305, &key, &serde_json::to_vec(s).map_err(mls)?, &nonce, &joinbox_aad(gh))
            .map_err(mls)?;
        let mut blob = nonce;
        blob.extend_from_slice(&ct);
        let body = serde_json::to_vec(&serde_json::json!({ "sealed": B64.encode(&blob) })).map_err(mls)?;
        self.send_event(gh, JOINBOX, Some(""), &body).await?;
        self.share_admin_key(gh).await
    }

    /// Give the admins' key to admins' phones that don't have it yet.
    async fn share_admin_key(&mut self, gh: &[u8]) -> Result<()> {
        let Some(key) = self.admin_key(gh) else { return Ok(()) };
        let Some(c) = self.chats.get(gh) else { return Ok(()) };
        let me = self.identity();
        let mut shared = self.shared_with(gh);
        let todo: Vec<String> =
            c.roster.keys().filter(|i| **i != me && !shared.contains(i) && self.is_admitter(gh, user_of(i))).cloned().collect();
        let id = hex(gh);
        for ident in todo {
            if self.send_to_device(&id, &ident, ADMKEY, &key).await.is_ok() {
                shared.push(ident);
            }
        }
        self.set_shared_with(gh, &shared)
    }

    /// A phone of an admin sent the admins' key (see receive_direct).
    pub(crate) fn take_admin_key(&mut self, gh: &[u8], from: &str, key: &[u8]) -> bool {
        if key.len() != 32 || !self.is_admitter(gh, user_of(from)) {
            return false;
        }
        self.db.apply(&[(NS_APP, [b"admkey:".as_slice(), gh].concat(), Some(key.to_vec()))]).is_ok()
    }

    /// Admin upkeep on sync: seal old secrets, renew after someone lost
    /// admin rights, share the key with new admins' phones. Only one admin
    /// (the first by name among admins in the chat who have the secrets)
    /// renews, so two phones don't renew at once.
    pub(crate) async fn joinbox_upkeep(&mut self, gh: &[u8]) -> Result<()> {
        let Some(v) = self.state_json::<serde_json::Value>(gh, JOINBOX, "") else { return Ok(()) };
        let Some(old) = self.join_secrets(gh) else { return Ok(()) };
        let in_room: Vec<String> = self.chats.get(gh).map(|c| room::users_in(&c.mls).into_iter().collect()).unwrap_or_default();
        let shared = self.shared_with(gh);
        let lost = shared.iter().any(|i| !self.is_admitter(gh, user_of(i)) || !in_room.iter().any(|u| u == user_of(i)));
        let legacy = v["sealed"].as_str().is_none();
        if !(legacy || lost) {
            return self.share_admin_key(gh).await;
        }
        let mut admins: Vec<&String> = in_room.iter().filter(|u| self.is_admitter(gh, u)).collect();
        admins.sort();
        if admins.first().map(|u| u.as_str()) != Some(self.user.as_str()) {
            return Ok(());
        }
        self.renew_joinbox(gh, old).await
    }

    /// New address key and request box; every open code moves to them
    /// (signed by the old key, so the server lets the new key take over).
    async fn renew_joinbox(&mut self, gh: &[u8], old: JoinSecrets) -> Result<()> {
        let chat = hex(gh);
        let req = self.raw_box().await?;
        let (addr_sk, addr_pub) = self.provider.crypto().signature_key_gen(SignatureScheme::ED25519).map_err(mls)?;
        let new = JoinSecrets { req, addr_sk, addr_pub };
        for (code, link) in self.join_links(&chat)? {
            if link.ended {
                continue;
            }
            let info = match self.addr_find(&code).await {
                Ok((g, _)) => g.info,
                Err(e) if is_transient(&e) => return Err(e.into()),
                Err(_) => continue,
            };
            let card = self.card_for(&chat, gh, &code, &link, &new.req.r)?;
            self.addr_store(&code, &new.addr_pub, card, info, &old.addr_sk).await?;
        }
        self.put_join_secrets(gh, &new, true).await
    }

    /// An address or code as the server has it, card opened (private codes
    /// first, by their hidden name, so the code itself isn't sent).
    /// Returns (answer, private).
    pub(crate) async fn addr_find(&self, code: &str) -> std::result::Result<(AddrGetOk, bool), DsErr> {
        if is_private_code(code) {
            let h = hidden_name(code).map_err(|_| DsErr { code: 400, epoch: None })?;
            let mut g = self.ds.addr_get(AddrGet { name: h.clone() }).await?;
            g.card = open_card(code, &h, &g.card).unwrap_or_default();
            return Ok((g, true));
        }
        self.ds.addr_get(AddrGet { name: code.to_string() }).await.map(|g| (g, false))
    }

    /// Put a code's card: a private code (`is_private_code`, never listed)
    /// under its hidden name and sealed, any other under the code itself.
    /// Signed with `sk`.
    async fn addr_store(&self, code: &str, owner_pub: &[u8], card: Vec<u8>, info: Option<AddrInfo>, sk: &[u8]) -> Result<()> {
        let (name, card) = if !is_private_code(code) {
            (code.to_string(), card)
        } else {
            let name = hidden_name(code)?;
            let key = code_mac(code, b"burumy card key v1")?;
            let nonce = self.provider.rand().random_vec(12).map_err(mls)?;
            let ct = self.provider.crypto().aead_encrypt(AeadType::ChaCha20Poly1305, &key, &card, &nonce, name.as_bytes()).map_err(mls)?;
            (name, [CARD_SEAL, &nonce, &ct].concat())
        };
        let mut put = AddrPut { name, owner_pub: owner_pub.to_vec(), card, info, ts: now(), sig: vec![] };
        put.sig = self.provider.crypto().sign(SignatureScheme::ED25519, &addr_put_sig_text(&put), sk).map_err(mls)?;
        self.ds.addr_put(put).await?;
        Ok(())
    }

    fn card_for(&self, chat: &str, gh: &[u8], code: &str, link: &JoinLink, req: &QueueRef) -> Result<Vec<u8>> {
        serde_json::to_vec(&Card {
            req: req.clone(),
            code: code.to_string(),
            chat: chat.to_string(),
            questions: link.questions.clone(),
            channel: self.channel_of_chat(chat),
            follow: self
                .channel_of_chat(chat)
                .filter(|_| link.open_now() && !link.approval && link.max_uses == 0 && self.channel_is_private(chat).is_ok_and(|p| !p))
                .and_then(|_| self.channel_link(chat).ok()),
            until: link.until,
            channel_pub: self.channel_write_pub(gh),
        })
        .map_err(mls)
    }

    /// Open (or change) a way into this chat: a public address or an
    /// invite code (`addr_name_ok`). `listing` Some = findable in search
    /// with that public info. Admins only.
    pub async fn set_join_link(&mut self, chat: &str, code: &str, link: &JoinLink, listing: Option<AddrInfo>) -> Result<()> {
        if !addr_name_ok(code) {
            return Err(Error::Other("bad address"));
        }
        let (gh, _) = self.chat(chat)?;
        if !self.can_admit(&gh) {
            return Err(Error::Other("level too low to open a way in"));
        }
        let s = self.joinbox(&gh).await?;
        let card = self.card_for(chat, &gh, code, link, &s.req.r)?;
        if is_private_code(code) && listing.is_some() {
            return Err(Error::Other("invite codes can't be listed"));
        }
        // The address first: if it is taken, nothing changes here.
        self.addr_store(code, &s.addr_pub, card, listing, &s.addr_sk).await?;
        self.send_event(&gh, LINK, Some(code), &serde_json::to_vec(link).map_err(mls)?).await?;
        Ok(())
    }

    /// A public channel's web page on our server (`AddrWebPut`): on/off
    /// (off forgets every post), one post to show or change, ids to take
    /// off. Signed with the chat's address key; the server takes it only
    /// for a listed (public) address. Admins only.
    pub async fn set_web_page(&mut self, chat: &str, code: &str, on: bool, post: Option<WebPost>, drop: Vec<String>) -> Result<()> {
        let (gh, _) = self.chat(chat)?;
        if !self.can_admit(&gh) {
            return Err(Error::Other("level too low for the web page"));
        }
        let s: JoinSecrets = self.join_secrets(&gh).ok_or(Error::Other("no public address"))?;
        let mut put = AddrWebPut { name: code.to_string(), on, post, drop, ts: now(), sig: vec![] };
        put.sig = self.provider.crypto().sign(SignatureScheme::ED25519, &addr_web_sig_text(&put), &s.addr_sk).map_err(mls)?;
        self.ds.addr_web_put(put).await?;
        Ok(())
    }

    /// Close a way in: the code stops working and leaves the address book.
    pub async fn end_join_link(&mut self, chat: &str, code: &str) -> Result<()> {
        let (gh, _) = self.chat(chat)?;
        let mut l: JoinLink = self.state_json(&gh, LINK, code).ok_or(Error::Other("no such link"))?;
        l.ended = true;
        self.send_event(&gh, LINK, Some(code), &serde_json::to_vec(&l).map_err(mls)?).await?;
        if let Some(s) = self.join_secrets(&gh) {
            let name = if is_private_code(code) { hidden_name(code)? } else { code.to_string() };
            let ts = now();
            let sig = self.provider.crypto().sign(SignatureScheme::ED25519, &addr_del_sig_text(&name, ts), &s.addr_sk).map_err(mls)?;
            match self.ds.addr_del(AddrDel { name, ts, sig }).await {
                Ok(()) => {}
                Err(e) if e.code == 404 => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    /// This chat's ways in (code, rules), ended ones too.
    pub fn join_links(&self, chat: &str) -> Result<Vec<(String, JoinLink)>> {
        let (_, c) = self.chat(chat)?;
        let prefix = format!("{LINK}\0");
        Ok(c.room
            .state
            .iter()
            .filter_map(|(k, m)| Some((k.strip_prefix(&prefix)?.to_string(), serde_json::from_slice(&m.body).ok()?)))
            .collect())
    }

    /// Is this address free (or already this chat's)?
    pub async fn address_free(&self, chat: &str, code: &str) -> Result<bool> {
        match self.addr_find(code).await.map(|(g, _)| g) {
            Err(e) if e.code == 404 => Ok(true),
            Err(e) => Err(e.into()),
            Ok(got) => {
                let (gh, _) = self.chat(chat)?;
                let mine = self.join_secrets(&gh).map(|s| s.req.r);
                let card: Option<Card> = serde_json::from_slice(&got.card).ok();
                Ok(mine.is_some() && card.map(|c| c.req) == mine)
            }
        }
    }

    /// What anyone may see of an address (None: exists but not listed).
    pub async fn peek_address(&self, code: &str) -> Result<Option<AddrInfo>> {
        Ok(self.addr_find(code).await?.0.info)
    }

    /// Listed groups and channels matching the words, biggest first.
    pub async fn search_addresses(&self, term: &str, limit: u32) -> Result<Vec<PublicAddr>> {
        let got = self.ds.addr_search(AddrSearch { term: term.to_string(), limit }).await?;
        Ok(got
            .items
            .into_iter()
            .filter_map(|h| {
                let card: Card = serde_json::from_slice(&h.card).ok()?;
                (card.code == h.name).then_some(PublicAddr { name: h.name, info: h.info, chat: card.channel.unwrap_or(card.chat) })
            })
            .collect())
    }

    /// 공개 글 검색: posts public channels put on their web page.
    pub async fn search_web_posts(&self, term: &str) -> Result<Vec<WebHit>> {
        Ok(self.ds.addr_web_search(AddrWebSearch { term: term.to_string() }).await?.hits)
    }

    /// Is this address or code taken (by any chat)?
    pub async fn address_taken(&self, code: &str) -> Result<bool> {
        match self.addr_find(code).await {
            Ok(_) => Ok(true),
            Err(e) if e.code == 404 => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    /// Is someone waiting for an answer from this chat's admins?
    pub fn join_request(&self, chat: &str, user: &str) -> Result<Option<JoinRequest>> {
        let (gh, _) = self.chat(chat)?;
        Ok(self.state_json::<Option<JoinRequest>>(&gh, KNOCK, user).flatten())
    }

    /// The join questions of an address or code (anyone may read them).
    pub async fn address_questions(&self, code: &str) -> Result<Option<serde_json::Value>> {
        let got = self.addr_find(code).await?.0;
        let card: Card = serde_json::from_slice(&got.card).map_err(|_| Error::Other("broken address"))?;
        Ok(if card.code == code { card.questions } else { None })
    }

    /// A quiz answer's check: the first 8 bytes of SHA-256 over the code,
    /// question number and choice. Six choices at most, so this hides the
    /// answer only from a glance; trying is what the quiz allows anyway.
    fn gate_mark(&self, code: &str, i: usize, choice: usize) -> String {
        let text = format!("burumy gate v0|{code}|{i}|{choice}");
        let h = self.provider.crypto().hash(openmls_traits::types::HashType::Sha2_256, text.as_bytes()).unwrap_or_default();
        h.iter().take(8).map(|b| format!("{b:02x}")).collect()
    }

    /// The questions as people with the link see them: written ones as
    /// {"q"}, quizzes as {"q","choices","check"}. With rules to agree to
    /// first (gate.terms, 2026-12-05) it is {"qs": [...], "terms": "..."}
    /// (a plain list otherwise, as older apps read it). None when the
    /// helper is off or there is nothing to ask.
    pub fn gate_public(&self, cfg: &serde_json::Value, code: &str) -> Option<serde_json::Value> {
        if cfg["gate"]["on"] != true {
            return None;
        }
        let list: Vec<serde_json::Value> = cfg["join_questions"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .take(5)
            .enumerate()
            .filter_map(|(i, v)| match v {
                serde_json::Value::String(q) if !q.trim().is_empty() => Some(serde_json::json!({ "q": q })),
                serde_json::Value::Object(o) => {
                    let q = o.get("q")?.as_str()?;
                    let choices = o.get("choices").and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
                    if choices.is_empty() {
                        return Some(serde_json::json!({ "q": q }));
                    }
                    let right = o.get("right")?.as_u64()? as usize;
                    Some(serde_json::json!({ "q": q, "choices": choices, "check": self.gate_mark(code, i, right) }))
                }
                _ => None,
            })
            .collect();
        let terms: String = cfg["gate"]["terms"].as_str().unwrap_or_default().trim().chars().take(1000).collect();
        match (list.is_empty(), terms.is_empty()) {
            (true, true) => None,
            (_, false) => Some(serde_json::json!({ "qs": list, "terms": terms })),
            (false, true) => Some(serde_json::Value::Array(list)),
        }
    }

    /// Right / wrong per quiz question (None for written ones), checked
    /// on the asking phone against `gate_public`'s checks.
    pub fn gate_check(&self, public: &serde_json::Value, code: &str, answers: &[String]) -> Vec<Option<bool>> {
        let list = public.get("qs").unwrap_or(public).as_array().cloned().unwrap_or_default();
        list.iter()
            .enumerate()
            .map(|(i, q)| {
                let check = q["check"].as_str()?;
                let pick = answers.get(i).and_then(|a| a.trim().parse::<usize>().ok());
                Some(pick.is_some_and(|c| self.gate_mark(code, i, c) == check))
            })
            .collect()
    }

    /// "Sent as my channel" (310): my proof that I speak for this chat at
    /// its public address `code`, good for 30 days. Admins (level 50+) only.
    pub fn speak_proof(&self, chat: &str, code: &str) -> Result<(u64, Vec<u8>)> {
        let (gh, _) = self.chat(chat)?;
        let c = self.chats.get(&gh).ok_or(Error::Other("no such chat"))?;
        if c.room.levels().user(&self.user) < 50 {
            return Err(Error::Other("only admins speak for the channel"));
        }
        let s: JoinSecrets = self.join_secrets(&gh).ok_or(Error::Other("no public address"))?;
        let until = now() + SPEAK_DAYS * 24 * 3600;
        // A channel is known to everyone by its feed id.
        let shown = self.channel_of_chat(chat).unwrap_or_else(|| chat.to_string());
        let sig = self.provider.crypto().sign(SignatureScheme::ED25519, &speak_for_sig_text(code, &shown, &self.user, until), &s.addr_sk).map_err(mls)?;
        Ok((until, sig))
    }

    /// Someone else's [speak_proof]: the address must lead to that chat and
    /// its key must have signed it, not ended. Needs no membership.
    pub async fn check_speak_proof(&self, chat: &str, code: &str, user: &str, until: u64, sig: &[u8]) -> Result<bool> {
        let t = now();
        if until < t || until > t + (SPEAK_DAYS + 1) * 24 * 3600 {
            return Ok(false);
        }
        let got = self.addr_find(code).await?.0;
        let Ok(card) = serde_json::from_slice::<Card>(&got.card) else { return Ok(false) };
        if card.code != code || (card.chat != chat && card.channel.as_deref() != Some(chat)) || got.owner_pub.is_empty() {
            return Ok(false);
        }
        Ok(self.provider.crypto().verify_signature(SignatureScheme::ED25519, &speak_for_sig_text(code, chat, user, until), &got.owner_pub, sig).is_ok())
    }

    /// A public channel's address: (channel id, follow link).
    pub async fn address_follow(&self, code: &str) -> Result<Option<(String, String)>> {
        let got = self.addr_find(code).await?.0;
        let card: Card = serde_json::from_slice(&got.card).map_err(|_| Error::Other("broken address"))?;
        Ok(match (card.code == code, card.channel, card.follow) {
            (true, Some(ch), Some(link)) if Self::link_channel(&link).as_deref() == Some(ch.as_str()) && (card.until == 0 || now() <= card.until) => {
                Some((ch, link))
            }
            _ => None,
        })
    }

    /// Which chat an address or code leads to (its id).
    pub async fn address_chat(&self, code: &str) -> Result<ChatId> {
        let got = self.addr_find(code).await?.0;
        let card: Card = serde_json::from_slice(&got.card).map_err(|_| Error::Other("broken address"))?;
        Ok(card.channel.unwrap_or(card.chat))
    }

    /// Chats I asked to join and am still waiting for.
    pub fn asked(&self) -> Vec<ChatId> {
        let t = now();
        self.asked.iter().filter(|(c, at)| t <= at + ASK_WAIT_SECS && unhex(c).is_none_or(|gh| !self.chats.contains_key(&gh))).map(|(c, _)| c.clone()).collect()
    }

    /// Ask to come in through an address or invite code (with answers to
    /// the join questions, if any). The chat arrives like any invite once
    /// an admin's phone lets me in. Returns the chat's id.
    pub async fn join_address(&mut self, code: &str, answers: &[String]) -> Result<ChatId> {
        if answers.len() > MAX_ANSWERS || answers.iter().any(|a| a.len() > MAX_ANSWER) {
            return Err(Error::Other("answers too long"));
        }
        let got = self.addr_find(code).await?.0;
        let card: Card = serde_json::from_slice(&got.card).map_err(|_| Error::Other("broken address"))?;
        if card.code != code {
            return Err(Error::Other("broken address"));
        }
        // A channel: my own inbox for its keys (an admin's phone sends them
        // once I'm let in); I follow it with no key until then.
        let inbox = match &card.channel {
            Some(ch) if card.channel_pub.len() == 32 => {
                let b = self.raw_box().await?;
                self.wait_for_channel(ch, &card.channel_pub, b.clone())?;
                Some(b.r)
            }
            _ => None,
        };
        let ts = now();
        let sig = self
            .provider
            .crypto()
            .sign(SignatureScheme::ED25519, &join_text(&card.req.qid, code, &self.user, answers, ts, inbox.as_ref()), &self.uik.0)
            .map_err(mls)?;
        let ask = Sealed::GroupJoin { user: self.user.clone(), code: code.to_string(), answers: answers.to_vec(), ts, sig, inbox: inbox.clone(), ask: Some(self.my_ask()?) };
        self.queue(&card.req, &ask, None)?;
        let shown = if inbox.is_some() { card.channel.clone().unwrap_or(card.chat.clone()) } else { card.chat.clone() };
        if inbox.is_none() {
            let t = now();
            self.asked.retain(|(c, at)| *c != shown && t <= at + ASK_WAIT_SECS);
            self.asked.push((shown.clone(), t));
        }
        self.save()?;
        self.flush().await;
        Ok(shown)
    }

    /// People waiting for an admin's yes, oldest first.
    pub fn join_requests(&self, chat: &str) -> Result<Vec<JoinRequest>> {
        let (_, c) = self.chat(chat)?;
        let prefix = format!("{KNOCK}\0");
        let mut v: Vec<JoinRequest> = c
            .room
            .state
            .iter()
            .filter(|(k, _)| k.starts_with(&prefix))
            .filter_map(|(_, m)| serde_json::from_slice::<Option<JoinRequest>>(&m.body).ok().flatten())
            .collect();
        v.sort_by_key(|r| r.ts);
        Ok(v)
    }

    /// Admin's answer to a request: yes adds them, no just clears it.
    pub async fn answer_join(&mut self, chat: &str, user: &str, yes: bool) -> Result<()> {
        let (gh, _) = self.chat(chat)?;
        let req: Option<JoinRequest> = self.state_json::<Option<JoinRequest>>(&gh, KNOCK, user).flatten();
        let Some(req) = req else { return Err(Error::Other("no such request")) };
        if yes {
            match &req.inbox {
                Some(i) if self.channel_secrets_of(&gh) => self.let_follow(&gh, i, &req.code).await?,
                _ => {
                    self.add(chat, &[user]).await?;
                    self.count_use(&gh, &req.code).await?;
                }
            }
        }
        self.send_event(&gh, KNOCK, Some(user), b"null").await?;
        Ok(())
    }

    /// The helper's decision log for the admins (`{"e": [{u, n, v, t}]}`,
    /// newest last, at most gate::LOG_KEEP).
    async fn gate_log(&mut self, gh: &[u8], user: &str, name: &str, verdict: &str) -> Result<()> {
        let old: serde_json::Value = self.state_json(gh, GATE_LOG, "").unwrap_or_default();
        let mut e: Vec<serde_json::Value> = old["e"].as_array().cloned().unwrap_or_default();
        e.push(serde_json::json!({ "u": user, "n": name, "v": verdict, "t": now() * 1000 }));
        let n = e.len().saturating_sub(gate::LOG_KEEP);
        e.drain(..n);
        self.send_event(gh, GATE_LOG, Some(""), &serde_json::to_vec(&serde_json::json!({ "e": e })).map_err(mls)?).await?;
        Ok(())
    }

    /// How often the helper turned this person down in the last day.
    fn gate_turned_down(&self, gh: &[u8], user: &str) -> usize {
        let log: serde_json::Value = self.state_json(gh, GATE_LOG, "").unwrap_or_default();
        let since = now().saturating_sub(gate::DOWN_SECS) * 1000;
        log["e"]
            .as_array()
            .map(|e| {
                e.iter()
                    .filter(|x| x["u"] == user && x["t"].as_u64().unwrap_or(0) >= since && matches!(x["v"].as_str(), Some("quiz" | "empty" | "words")))
                    .count()
            })
            .unwrap_or(0)
    }

    async fn count_use(&mut self, gh: &[u8], code: &str) -> Result<()> {
        if let Some(mut l) = self.state_json::<JoinLink>(gh, LINK, code) {
            l.uses += 1;
            self.send_event(gh, LINK, Some(code), &serde_json::to_vec(&l).map_err(mls)?).await?;
        }
        Ok(())
    }

    /// Admin side, called by sync: handle join requests of every chat I
    /// may let people into.
    pub(crate) async fn take_group_joins(&mut self) -> Result<()> {
        for id in self.all_chats() {
            let Some(gh) = unhex(&id) else { continue };
            if !self.can_admit(&gh) {
                continue;
            }
            // Best effort: a network problem tries again next sync.
            let _ = self.joinbox_upkeep(&gh).await;
            let Some(s) = self.join_secrets(&gh) else { continue };
            let ck = [b"jreq:".as_slice(), &gh].concat();
            let mut after = self.db.get(NS_APP, &ck)?.and_then(|v| v.try_into().ok()).map(u64::from_be_bytes).unwrap_or(0);
            loop {
                let (got, last) = self.fetch_box(&s.req, after).await?;
                if last == after {
                    break;
                }
                for env in got {
                    let Sealed::GroupJoin { user, code, answers, ts, sig, inbox, ask } = env else { continue };
                    self.take_one_join(&id, &gh, &s, user, code, answers, ts, sig, inbox, ask).await?;
                }
                after = last;
                self.db.apply(&[(NS_APP, ck.clone(), Some(after.to_be_bytes().to_vec()))])?;
                self.save()?;
                self.ack_box(&s.req, after).await?;
                if !self.chats.contains_key(&gh) {
                    break;
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn take_one_join(&mut self, id: &str, gh: &[u8], s: &JoinSecrets, user: String, code: String, answers: Vec<String>, ts: u64, sig: Vec<u8>, inbox: Option<QueueRef>, ask: Option<Ask>) -> Result<()> {
        if answers.len() > MAX_ANSWERS || answers.iter().any(|a| a.len() > MAX_ANSWER) || !addr_name_ok(&code) {
            return Ok(());
        }
        let Some(link) = self.state_json::<JoinLink>(gh, LINK, &code) else { return Ok(()) };
        if !link.open_now() {
            return Ok(());
        }
        // A channel's followers follow its feed (they get its keys in their
        // inbox); the admins' chat only takes people an admin adds by name.
        let channel = self.channel_secrets_of(gh);
        if channel && inbox.is_none() {
            return Ok(());
        }
        let banned = self.state_json::<serde_json::Value>(gh, BANNED, &user).is_some_and(|v| v["banned"] == true);
        let present = !channel && self.chats.get(gh).is_some_and(|c| room::users_in(&c.mls).contains(&user));
        if banned || present {
            return Ok(());
        }
        let uik = match self.ds.uik_get(UikGet { user: user.clone(), find: None }).await {
            Ok(k) => k.uik,
            Err(e) if is_transient(&e) => return Err(e.into()),
            Err(_) => return Ok(()),
        };
        let text = join_text(&s.req.r.qid, &code, &user, &answers, ts, inbox.as_ref());
        if self.provider.crypto().verify_signature(SignatureScheme::ED25519, &text, &uik, &sig).is_err() {
            return Ok(());
        }
        // Signed by them: letting them in costs none of my invites.
        if let Some(a) = &ask {
            self.remember_ask(&user, a)?;
        }
        if link.approval {
            // 가입 심사 도우미 (v2: a helper account on the Matrix server):
            // here the admin's phone applies the same free rules.
            let cfg: serde_json::Value = self.state_json(gh, ROOM_CONFIG, "").unwrap_or_default();
            if cfg["gate"]["on"] == true {
                // Someone turned down again and again (only a changed app
                // sends wrong answers: ours checks them first) is not heard
                // for a day: no log line, no request.
                if self.gate_turned_down(gh, &user) >= gate::DOWN_MAX {
                    return Ok(());
                }
                let name = match self.profile(&user).await {
                    Ok(Some(b)) => serde_json::from_slice::<serde_json::Value>(&b).ok().and_then(|v| v["name"].as_str().map(str::to_string)).unwrap_or_default(),
                    _ => String::new(),
                };
                let verdict = gate::screen(&cfg, &gate::answers_of(&answers), &name);
                self.gate_log(gh, &user, &name, verdict).await?;
                match verdict {
                    "ok" => {
                        if let (true, Some(i)) = (channel, &inbox) {
                            return self.let_follow(gh, i, &code).await;
                        }
                        return match self.add(id, &[&user]).await {
                            Ok(()) => self.count_use(gh, &code).await,
                            Err(Error::Ds(e)) if is_transient(&e) => Err(Error::Ds(e)),
                            Err(_) => Ok(()),
                        };
                    }
                    "held" => {}
                    // Turned down: no request for the admins.
                    _ => return Ok(()),
                }
            }
            if self.state_json::<Option<JoinRequest>>(gh, KNOCK, &user).flatten().is_none() {
                let r = JoinRequest { user: user.clone(), code, answers, ts, inbox };
                self.send_event(gh, KNOCK, Some(&user), &serde_json::to_vec(&Some(r)).map_err(mls)?).await?;
            }
            return Ok(());
        }
        if let (true, Some(i)) = (channel, &inbox) {
            return self.let_follow(gh, i, &code).await;
        }
        match self.add(id, &[&user]).await {
            Ok(()) => self.count_use(gh, &code).await,
            Err(Error::Ds(e)) if is_transient(&e) => Err(Error::Ds(e)),
            // E.g. no phone of theirs has cards left: skip this request.
            Err(_) => Ok(()),
        }
    }

    /// Let someone follow a channel: its keys to their inbox, one use.
    async fn let_follow(&mut self, gh: &[u8], inbox: &QueueRef, code: &str) -> Result<()> {
        self.send_channel_keys(gh, inbox)?;
        self.count_use(gh, code).await?;
        self.save()?;
        self.flush().await;
        Ok(())
    }
}
