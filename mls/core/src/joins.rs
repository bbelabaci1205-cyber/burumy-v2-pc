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
pub use burumy_mls_proto::{AddrInfo, MAX_ADDR_PHOTO, addr_name_ok};

const JOINBOX: &str = "burumy.joinbox";
const LINK: &str = "burumy.joinlink";
const KNOCK: &str = "burumy.knock";
const BANNED: &str = "burumy.ban";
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
}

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
}

fn join_text(req_qid: &[u8], code: &str, user: &str, answers: &[String], ts: u64) -> Vec<u8> {
    let mut v = b"burumy group join v0".to_vec();
    let mut parts: Vec<&[u8]> = vec![req_qid, code.as_bytes(), user.as_bytes()];
    parts.extend(answers.iter().map(|a| a.as_bytes()));
    v.extend_from_slice(&(answers.len() as u32).to_be_bytes());
    for p in parts {
        v.extend_from_slice(&(p.len() as u32).to_be_bytes());
        v.extend_from_slice(p);
    }
    v.extend_from_slice(&ts.to_be_bytes());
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
        if let Some(s) = self.state_json::<JoinSecrets>(gh, JOINBOX, "") {
            return Ok(s);
        }
        let req = self.raw_box().await?;
        let (addr_sk, addr_pub) = self.provider.crypto().signature_key_gen(SignatureScheme::ED25519).map_err(mls)?;
        let s = JoinSecrets { req, addr_sk, addr_pub };
        self.send_event(gh, JOINBOX, Some(""), &serde_json::to_vec(&s).map_err(mls)?).await?;
        Ok(s)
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
        let card = serde_json::to_vec(&Card { req: s.req.r.clone(), code: code.to_string(), chat: chat.to_string() }).map_err(mls)?;
        let mut put = AddrPut { name: code.to_string(), owner_pub: s.addr_pub.clone(), card, info: listing, ts: now(), sig: vec![] };
        put.sig = self.provider.crypto().sign(SignatureScheme::ED25519, &addr_put_sig_text(&put), &s.addr_sk).map_err(mls)?;
        // The address first: if it is taken, nothing changes here.
        self.ds.addr_put(put).await?;
        self.send_event(&gh, LINK, Some(code), &serde_json::to_vec(link).map_err(mls)?).await?;
        Ok(())
    }

    /// Close a way in: the code stops working and leaves the address book.
    pub async fn end_join_link(&mut self, chat: &str, code: &str) -> Result<()> {
        let (gh, _) = self.chat(chat)?;
        let mut l: JoinLink = self.state_json(&gh, LINK, code).ok_or(Error::Other("no such link"))?;
        l.ended = true;
        self.send_event(&gh, LINK, Some(code), &serde_json::to_vec(&l).map_err(mls)?).await?;
        if let Some(s) = self.state_json::<JoinSecrets>(&gh, JOINBOX, "") {
            let ts = now();
            let sig = self.provider.crypto().sign(SignatureScheme::ED25519, &addr_del_sig_text(code, ts), &s.addr_sk).map_err(mls)?;
            match self.ds.addr_del(AddrDel { name: code.to_string(), ts, sig }).await {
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
        match self.ds.addr_get(AddrGet { name: code.to_string() }).await {
            Err(e) if e.code == 404 => Ok(true),
            Err(e) => Err(e.into()),
            Ok(got) => {
                let (gh, _) = self.chat(chat)?;
                let mine = self.state_json::<JoinSecrets>(&gh, JOINBOX, "").map(|s| s.req.r);
                let card: Option<Card> = serde_json::from_slice(&got.card).ok();
                Ok(mine.is_some() && card.map(|c| c.req) == mine)
            }
        }
    }

    /// What anyone may see of an address (None: exists but not listed).
    pub async fn peek_address(&self, code: &str) -> Result<Option<AddrInfo>> {
        Ok(self.ds.addr_get(AddrGet { name: code.to_string() }).await?.info)
    }

    /// Listed groups and channels matching the words, biggest first.
    pub async fn search_addresses(&self, term: &str, limit: u32) -> Result<Vec<PublicAddr>> {
        let got = self.ds.addr_search(AddrSearch { term: term.to_string(), limit }).await?;
        Ok(got
            .items
            .into_iter()
            .filter_map(|h| {
                let card: Card = serde_json::from_slice(&h.card).ok()?;
                (card.code == h.name).then_some(PublicAddr { name: h.name, info: h.info, chat: card.chat })
            })
            .collect())
    }

    /// Is this address or code taken (by any chat)?
    pub async fn address_taken(&self, code: &str) -> Result<bool> {
        match self.ds.addr_get(AddrGet { name: code.to_string() }).await {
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

    /// Which chat an address or code leads to (its id).
    pub async fn address_chat(&self, code: &str) -> Result<ChatId> {
        let got = self.ds.addr_get(AddrGet { name: code.to_string() }).await?;
        let card: Card = serde_json::from_slice(&got.card).map_err(|_| Error::Other("broken address"))?;
        Ok(card.chat)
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
        let got = self.ds.addr_get(AddrGet { name: code.to_string() }).await?;
        let card: Card = serde_json::from_slice(&got.card).map_err(|_| Error::Other("broken address"))?;
        if card.code != code {
            return Err(Error::Other("broken address"));
        }
        let ts = now();
        let sig = self
            .provider
            .crypto()
            .sign(SignatureScheme::ED25519, &join_text(&card.req.qid, code, &self.user, answers, ts), &self.uik.0)
            .map_err(mls)?;
        let ask = Sealed::GroupJoin { user: self.user.clone(), code: code.to_string(), answers: answers.to_vec(), ts, sig };
        self.queue(&card.req, &ask, None)?;
        let t = now();
        self.asked.retain(|(c, at)| *c != card.chat && t <= at + ASK_WAIT_SECS);
        self.asked.push((card.chat.clone(), t));
        self.save()?;
        self.flush().await;
        Ok(card.chat)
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
            self.add(chat, &[user]).await?;
            self.count_use(&gh, &req.code).await?;
        }
        self.send_event(&gh, KNOCK, Some(user), b"null").await?;
        Ok(())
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
            let Some(s) = self.state_json::<JoinSecrets>(&gh, JOINBOX, "") else { continue };
            if !self.can_admit(&gh) {
                continue;
            }
            let ck = [b"jreq:".as_slice(), &gh].concat();
            let mut after = self.db.get(NS_APP, &ck)?.and_then(|v| v.try_into().ok()).map(u64::from_be_bytes).unwrap_or(0);
            loop {
                let (got, last) = self.fetch_box(&s.req, after).await?;
                if last == after {
                    break;
                }
                for env in got {
                    let Sealed::GroupJoin { user, code, answers, ts, sig } = env else { continue };
                    self.take_one_join(&id, &gh, &s, user, code, answers, ts, sig).await?;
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
    async fn take_one_join(&mut self, id: &str, gh: &[u8], s: &JoinSecrets, user: String, code: String, answers: Vec<String>, ts: u64, sig: Vec<u8>) -> Result<()> {
        if answers.len() > MAX_ANSWERS || answers.iter().any(|a| a.len() > MAX_ANSWER) || !addr_name_ok(&code) {
            return Ok(());
        }
        let Some(link) = self.state_json::<JoinLink>(gh, LINK, &code) else { return Ok(()) };
        if !link.open_now() {
            return Ok(());
        }
        let banned = self.state_json::<serde_json::Value>(gh, BANNED, &user).is_some_and(|v| v["banned"] == true);
        let present = self.chats.get(gh).is_some_and(|c| room::users_in(&c.mls).contains(&user));
        if banned || present {
            return Ok(());
        }
        let uik = match self.ds.uik_get(UikGet { user: user.clone() }).await {
            Ok(k) => k.uik,
            Err(e) if is_transient(&e) => return Err(e.into()),
            Err(_) => return Ok(()),
        };
        let text = join_text(&s.req.r.qid, &code, &user, &answers, ts);
        if self.provider.crypto().verify_signature(SignatureScheme::ED25519, &text, &uik, &sig).is_err() {
            return Ok(());
        }
        if link.approval {
            if self.state_json::<Option<JoinRequest>>(gh, KNOCK, &user).flatten().is_none() {
                let r = JoinRequest { user: user.clone(), code, answers, ts };
                self.send_event(gh, KNOCK, Some(&user), &serde_json::to_vec(&Some(r)).map_err(mls)?).await?;
            }
            return Ok(());
        }
        match self.add(id, &[&user]).await {
            Ok(()) => self.count_use(gh, &code).await,
            Err(Error::Ds(e)) if is_transient(&e) => Err(Error::Ds(e)),
            // E.g. no phone of theirs has cards left: skip this request.
            Err(_) => Ok(()),
        }
    }
}
