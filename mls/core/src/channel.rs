// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Channels (step 9): one-to-many posts to any number of followers.
//!
//! - The admins are an ordinary MLS chat. Its room state `burumy.channel`
//!   holds the channel's feed id, feed write key and channel key, so every
//!   admin (and admins added later) can post.
//! - Posts go to a server "feed": append-only, written only with the write
//!   key, sealed with the channel key, padded to 256 bytes.
//! - Followers join with a link that carries the feed id, the channel key and
//!   the write key's public half. They are NOT MLS members: the server, the
//!   admins and other followers don't learn who follows. Each post is checked
//!   against the write key, so a follower (who has the channel key) can't
//!   forge posts.
//! - Private channels (`create_private_channel`): the link carries no
//!   channel key, only a "request box" and a link secret. Joining sends a
//!   request signed with my identity key; an admin checks it, writes me into
//!   the admins' chat (`burumy.follower`, so all admins see who follows) and
//!   sends the keys to my own inbox. Admins can make a new link (old one
//!   stops letting people in) and remove a follower (new channel key for
//!   everyone else, so they can't read new posts). Public channels stay as
//!   above: nobody learns who follows.
//! - Known limits: a public link can't be taken back; the server sees reads
//!   of a feed id by network address (step 11); a follower's other phones
//!   follow on their own (subscriptions are per phone).
//! - Comments: signed with the writer's identity key, sealed with the
//!   channel key; writer deletes with a per-comment handle, admins with the
//!   write key.
//! - Views: a bare "+1" per post (the server keeps only the number).
//!   Reactions: the emoji sealed with the channel key, in a slot only the
//!   reacting person can change (slot = hash of a per-post handle derived
//!   from their identity key, so their phones agree and posts can't be
//!   linked to each other). Phones count the emoji themselves.
use openmls_traits::types::AeadType;
use serde::{Deserialize, Serialize};

use super::*;

const CHANNEL: &str = "burumy.channel";
/// Admins' chat state, key = user: one follower of a private channel.
const FOLLOWER: &str = "burumy.follower";
const LINK_PREFIX: &str = "burumy-channel:v0:";

/// A mailbox made by hand (a private channel's request box, a follower's
/// inbox), with its secrets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RawBox {
    pub(crate) r: QueueRef,
    #[serde(with = "b64")]
    auth_sk: Vec<u8>,
    #[serde(with = "b64")]
    hpke_sk: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ChannelSecrets {
    #[serde(with = "b64")]
    feed: Vec<u8>,
    #[serde(with = "b64")]
    write_sk: Vec<u8>,
    #[serde(with = "b64")]
    write_pub: Vec<u8>,
    /// Current channel key.
    #[serde(with = "b64")]
    key: Vec<u8>,
    /// Earlier keys, oldest first (private channels, after a removal).
    #[serde(default, with = "b64s")]
    old_keys: Vec<Vec<u8>>,
    /// Private channel: join requests come here (shared by all admins).
    #[serde(default)]
    requests: Option<RawBox>,
    /// Private channel: the secret in the current link.
    #[serde(default, with = "b64")]
    secret: Vec<u8>,
}

/// One follower of a private channel (admins' chat state).
#[derive(Serialize, Deserialize)]
struct FollowerRec {
    /// Where their keys go; None = removed by an admin.
    inbox: Option<QueueRef>,
}

/// A channel I follow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sub {
    #[serde(with = "b64")]
    feed: Vec<u8>,
    /// Current channel key (empty: private channel, not let in yet).
    #[serde(with = "b64")]
    key: Vec<u8>,
    #[serde(with = "b64")]
    write_pub: Vec<u8>,
    after: u64,
    /// Earlier keys, oldest first.
    #[serde(default, with = "b64s")]
    old_keys: Vec<Vec<u8>>,
    /// First post seq each key (old_keys, then key) opened; u64::MAX = none
    /// yet. Comments and reactions on a post must use that key or a newer
    /// one, so a removed follower can't comment on posts made after.
    #[serde(default)]
    key_start: Vec<u64>,
    /// Private channel: my inbox for its keys.
    #[serde(default)]
    inbox: Option<RawBox>,
    #[serde(default)]
    inbox_after: u64,
}

impl Sub {
    /// All keys, oldest first.
    fn keys(&self) -> Vec<&[u8]> {
        let mut v: Vec<&[u8]> = self.old_keys.iter().map(|k| k.as_slice()).collect();
        if !self.key.is_empty() {
            v.push(&self.key);
        }
        v
    }
    /// Take a new key list (oldest first); keeps what it knew per key.
    fn set_keys(&mut self, mut keys: Vec<Vec<u8>>) {
        let Some(key) = keys.pop() else { return };
        self.key = key;
        self.old_keys = keys;
        self.key_start.resize(self.old_keys.len() + 1, u64::MAX);
    }
    /// Lowest key index allowed for comments and reactions on post `seq`.
    fn min_key(&self, seq: u64) -> usize {
        self.key_start.iter().rposition(|&s| s <= seq).unwrap_or(0)
    }
}

#[derive(Serialize, Deserialize)]
struct LinkData {
    #[serde(with = "b64")]
    feed: Vec<u8>,
    /// Empty for a private channel.
    #[serde(with = "b64")]
    key: Vec<u8>,
    #[serde(with = "b64")]
    write_pub: Vec<u8>,
    /// Private channel: where to ask, and the link secret.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    req: Option<QueueRef>,
    #[serde(default, with = "b64", skip_serializing_if = "Vec::is_empty")]
    secret: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
struct Post {
    id: String,
    ts: u64,
    from: String,
    kind: String,
    #[serde(with = "b64")]
    body: Vec<u8>,
}

/// Views and reactions of one channel post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelStats {
    pub seq: u64,
    pub views: u64,
    /// All reactions (may exceed the sum of `emoji` on very big channels).
    pub total: u64,
    pub emoji: Vec<(String, u64)>,
    pub comments: u64,
}

/// How sure the app can be that a comment's writer is who it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentKey {
    /// Same identity key as the one I already know for them (or me).
    Known,
    /// Signed with the key the phone book has; I never met them.
    NotMet,
    /// Key differs from the one I know: show a warning.
    Changed,
    /// Couldn't look the key up now (shown greyed).
    Unchecked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub n: u64,
    pub from: String,
    pub ts: u64,
    pub text: String,
    pub mine: bool,
    pub key: CommentKey,
}

#[derive(Serialize, Deserialize)]
struct CommentBody {
    from: String,
    ts: u64,
    text: String,
    #[serde(with = "b64")]
    sig: Vec<u8>,
}

fn comment_aad(feed: &[u8], seq: u64) -> Vec<u8> {
    let mut v = b"burumy comment v0".to_vec();
    v.extend_from_slice(feed);
    v.extend_from_slice(&seq.to_be_bytes());
    v
}

fn comment_text(feed: &[u8], seq: u64, from: &str, ts: u64, text: &str) -> Vec<u8> {
    let mut v = b"burumy comment sig v0".to_vec();
    v.extend_from_slice(feed);
    v.extend_from_slice(&seq.to_be_bytes());
    v.extend_from_slice(&(from.len() as u32).to_be_bytes());
    v.extend_from_slice(from.as_bytes());
    v.extend_from_slice(&ts.to_be_bytes());
    v.extend_from_slice(text.as_bytes());
    v
}

fn react_aad(feed: &[u8], seq: u64) -> Vec<u8> {
    let mut v = b"burumy react v0".to_vec();
    v.extend_from_slice(feed);
    v.extend_from_slice(&seq.to_be_bytes());
    v
}

fn join_text(feed: &[u8], user: &str, secret: &[u8], inbox: &QueueRef, ts: u64) -> Vec<u8> {
    let mut v = b"burumy channel join v0".to_vec();
    for part in [feed, user.as_bytes(), secret, &inbox.qid, &inbox.token, &inbox.hpke_pub] {
        v.extend_from_slice(&(part.len() as u32).to_be_bytes());
        v.extend_from_slice(part);
    }
    v.extend_from_slice(&ts.to_be_bytes());
    v
}

fn keys_text(feed: &[u8], keys: &[Vec<u8>]) -> Vec<u8> {
    let mut v = b"burumy channel keys v0".to_vec();
    v.extend_from_slice(feed);
    for k in keys {
        v.extend_from_slice(&(k.len() as u32).to_be_bytes());
        v.extend_from_slice(k);
    }
    v
}

/// Post kinds with a meaning of their own (see `keep_post`).
pub const STATE_POST: &str = "state:";
pub const REDACTION: &str = "m.room.redaction";

const CH_INVITES: &[u8] = b"chinv";

/// An admin's "follow my channel" waiting for my answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelInvite {
    pub channel: String,
    pub from: String,
    #[serde(default)]
    pub link: String,
    /// The channel's name as the admin wrote it (shown until followed).
    pub name: String,
    pub ts: u64,
}

fn invite_text(from: &str, to: &str, link: &str, name: &str, ts: u64) -> Vec<u8> {
    let mut v = b"burumy channel invite v0".to_vec();
    for p in [from, to, link, name] {
        v.extend_from_slice(&(p.len() as u32).to_be_bytes());
        v.extend_from_slice(p.as_bytes());
    }
    v.extend_from_slice(&ts.to_be_bytes());
    v
}

/// Where a channel's posts are kept on the phone (message store key).
fn post_chat(feed: &[u8]) -> Vec<u8> {
    [b"feed:".as_slice(), feed].concat()
}

/// A channel post as kept on this phone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelPostRow {
    pub seq: u64,
    pub id: String,
    /// Writer's identity ("user/device").
    pub from: String,
    pub ts: u64,
    pub kind: String,
    #[serde(with = "b64")]
    pub body: Vec<u8>,
    #[serde(default)]
    pub redacted: bool,
}

fn post_aad(feed: &[u8]) -> Vec<u8> {
    let mut v = b"burumy channel v0".to_vec();
    v.extend_from_slice(feed);
    v
}

impl<D: DsApi> Device<D> {
    /// The write key's public half of the channel this chat runs (empty:
    /// none).
    pub(crate) fn channel_write_pub(&self, gh: &[u8]) -> Vec<u8> {
        self.channel_secrets(gh).map(|s| s.write_pub).unwrap_or_default()
    }

    /// All the channel's keys to one inbox (someone let in by an admin).
    pub(crate) fn send_channel_keys(&mut self, gh: &[u8], to: &QueueRef) -> Result<()> {
        let s = self.channel_secrets(gh).ok_or(Error::Other("not a channel"))?;
        self.queue_keys(&s, to)
    }

    /// Asked to follow a channel through its address or an invite code:
    /// follow it with no key; its keys come to `inbox` once an admin's
    /// phone lets me in.
    pub(crate) fn wait_for_channel(&mut self, channel: &str, write_pub: &[u8], inbox: RawBox) -> Result<()> {
        let feed = unhex(channel).ok_or(Error::Other("bad channel"))?;
        match self.subs.iter_mut().find(|s| s.feed == feed) {
            Some(s) => {
                s.inbox = Some(inbox);
                s.inbox_after = 0;
            }
            None => self.subs.push(Sub { feed, key: vec![], write_pub: write_pub.to_vec(), after: 0, old_keys: vec![], key_start: vec![], inbox: Some(inbox), inbox_after: 0 }),
        }
        self.save()
    }

    /// Ask someone to follow a channel I run (v2: inviting subscribers):
    /// the link goes sealed to each of their phones, signed by me. They
    /// see an invitation and follow on yes; nobody else learns of it.
    pub async fn invite_to_channel(&mut self, admin_chat: &str, user: &str, name: &str) -> Result<()> {
        let link = self.channel_link(admin_chat)?;
        let ts = now();
        let sig = self.provider.crypto().sign(SignatureScheme::ED25519, &invite_text(&self.user, user, &link, name, ts), &self.uik.0).map_err(mls)?;
        let ok = self.claim_to_add(user).await?;
        if ok.devices.is_empty() {
            return Err(Error::Other("no such person"));
        }
        let env = Sealed::ChannelInvite { from: self.user.clone(), to: user.to_string(), link, name: name.to_string(), ts, sig };
        for d in ok.devices {
            self.queue(&d.intro, &env, None)?;
        }
        self.save()?;
        self.flush().await;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn take_channel_invite(&mut self, from: String, to: String, link: String, name: String, ts: u64, sig: Vec<u8>, ev: &mut Vec<Event>) {
        let Some(ch) = Self::link_channel(&link) else { return };
        if to != self.user || self.subs.iter().any(|s| hex(&s.feed) == ch) || name.len() > 256 {
            return;
        }
        let Ok(k) = self.ds.uik_get(UikGet { user: from.clone(), find: None }).await else { return };
        if self.provider.crypto().verify_signature(SignatureScheme::ED25519, &invite_text(&from, &to, &link, &name, ts), &k.uik, &sig).is_err() {
            return;
        }
        let mut list = self.channel_invites();
        list.retain(|i| i.channel != ch);
        list.push(ChannelInvite { channel: ch.clone(), from, link, name, ts });
        if self.db.apply(&[(NS_APP, CH_INVITES.to_vec(), serde_json::to_vec(&list).ok())]).is_ok() {
            ev.push(Event::ChannelInvited { channel: ch });
        }
    }

    /// Channels an admin asked me to follow (not answered yet).
    pub fn channel_invites(&self) -> Vec<ChannelInvite> {
        self.db.get(NS_APP, CH_INVITES).ok().flatten().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Yes (follow it) or no to a channel invitation.
    pub fn answer_channel_invite(&mut self, channel: &str, yes: bool) -> Result<()> {
        let mut list = self.channel_invites();
        let Some(i) = list.iter().position(|x| x.channel == channel) else { return Err(Error::Other("no such invitation")) };
        let inv = list.remove(i);
        self.db.apply(&[(NS_APP, CH_INVITES.to_vec(), Some(serde_json::to_vec(&list).map_err(mls)?))])?;
        if yes {
            self.follow(&inv.link)?;
        }
        Ok(())
    }

    /// Does this chat run a channel?
    pub(crate) fn channel_secrets_of(&self, gh: &[u8]) -> bool {
        self.channel_secrets(gh).is_some()
    }

    fn channel_secrets(&self, gh: &[u8]) -> Option<ChannelSecrets> {
        let c = self.chats.get(gh)?;
        let m = c.room.state.get(&format!("{CHANNEL}\0"))?;
        serde_json::from_slice(&m.body).ok()
    }

    /// Make a public channel: anyone with the link reads it and nobody
    /// learns who follows. Returns the admins' chat id (add more admins to
    /// it with `add`). I follow it myself too.
    pub async fn create_channel(&mut self) -> Result<ChatId> {
        self.make_channel(false).await
    }

    /// Make a private channel: the link only lets people ask; admins see
    /// who follows, can make a new link and remove followers.
    pub async fn create_private_channel(&mut self) -> Result<ChatId> {
        self.make_channel(true).await
    }

    async fn make_channel(&mut self, private: bool) -> Result<ChatId> {
        let id = self.create_chat().await?;
        let (gh, _) = self.chat(&id)?;
        let rand = self.provider.rand();
        let feed = rand.random_vec(32).map_err(mls)?;
        let key = rand.random_vec(32).map_err(mls)?;
        let (write_sk, write_pub) = self.provider.crypto().signature_key_gen(SignatureScheme::ED25519).map_err(mls)?;
        self.ds.feed_create(FeedCreate { id: feed.clone(), write_pub: write_pub.clone() }).await?;
        let (requests, secret) = if private { (Some(self.raw_box().await?), self.provider.rand().random_vec(32).map_err(mls)?) } else { (None, vec![]) };
        let sec = ChannelSecrets { feed: feed.clone(), write_sk, write_pub: write_pub.clone(), key: key.clone(), old_keys: vec![], requests, secret };
        self.send_event(&gh, CHANNEL, Some(""), &serde_json::to_vec(&sec).map_err(mls)?).await?;
        self.subs.push(Sub { feed, key, write_pub, after: 0, old_keys: vec![], key_start: vec![u64::MAX], inbox: None, inbox_after: 0 });
        self.save()?;
        Ok(id)
    }

    /// Is this admins' chat a private channel?
    pub fn channel_is_private(&self, admin_chat: &str) -> Result<bool> {
        let (gh, _) = self.chat(admin_chat)?;
        Ok(self.channel_secrets(&gh).ok_or(Error::Other("not a channel"))?.requests.is_some())
    }

    /// The invite link of a channel I run. Public: anyone with it reads
    /// posts. Private: anyone with it can ask to follow (an admin's phone
    /// lets them in on its next sync).
    pub fn channel_link(&self, admin_chat: &str) -> Result<String> {
        let (gh, _) = self.chat(admin_chat)?;
        let s = self.channel_secrets(&gh).ok_or(Error::Other("not a channel"))?;
        let d = match &s.requests {
            None => LinkData { feed: s.feed, key: s.key, write_pub: s.write_pub, req: None, secret: vec![] },
            Some(b) => LinkData { feed: s.feed, key: vec![], write_pub: s.write_pub, req: Some(b.r.clone()), secret: s.secret },
        };
        Ok(format!("{LINK_PREFIX}{}", serde_json::to_string(&d).map_err(mls)?))
    }

    /// Private channel: make a new link. The old one stops letting people
    /// in (people already following stay). Returns the new link.
    pub async fn channel_new_link(&mut self, admin_chat: &str) -> Result<String> {
        let (gh, _) = self.chat(admin_chat)?;
        let mut s = self.channel_secrets(&gh).ok_or(Error::Other("not a channel"))?;
        if s.requests.is_none() {
            return Err(Error::Other("a public channel's link can't be changed"));
        }
        s.secret = self.provider.rand().random_vec(32).map_err(mls)?;
        self.send_event(&gh, CHANNEL, Some(""), &serde_json::to_vec(&s).map_err(mls)?).await?;
        self.channel_link(admin_chat)
    }

    /// Private channel: who follows (user names, sorted).
    pub fn channel_followers(&self, admin_chat: &str) -> Result<Vec<String>> {
        let (_, c) = self.chat(admin_chat)?;
        let prefix = format!("{FOLLOWER}\0");
        let mut v: Vec<String> = c
            .room
            .state
            .iter()
            .filter_map(|(k, m)| {
                let user = k.strip_prefix(&prefix)?;
                let r: FollowerRec = serde_json::from_slice(&m.body).ok()?;
                r.inbox.map(|_| user.to_string())
            })
            .collect();
        v.sort();
        Ok(v)
    }

    fn follower(&self, gh: &[u8], user: &str) -> Option<FollowerRec> {
        let m = self.chats.get(gh)?.room.state.get(&format!("{FOLLOWER}\0{user}"))?;
        serde_json::from_slice(&m.body).ok()
    }

    /// Private channel: take a follower out. Everyone else gets a new
    /// channel key, so they can't read posts made from now on (and can't
    /// comment or react under them). They can't come back with a link
    /// either; make a new link too if it may have spread.
    pub async fn channel_remove_follower(&mut self, admin_chat: &str, user: &str) -> Result<()> {
        let (gh, _) = self.chat(admin_chat)?;
        let mut s = self.channel_secrets(&gh).ok_or(Error::Other("not a channel"))?;
        if s.requests.is_none() {
            return Err(Error::Other("a public channel has no follower list"));
        }
        self.send_event(&gh, FOLLOWER, Some(user), &serde_json::to_vec(&FollowerRec { inbox: None }).map_err(mls)?).await?;
        let old = std::mem::replace(&mut s.key, self.provider.rand().random_vec(32).map_err(mls)?);
        s.old_keys.push(old);
        self.send_event(&gh, CHANNEL, Some(""), &serde_json::to_vec(&s).map_err(mls)?).await?;
        self.refresh_admin_sub(&s);
        let prefix = format!("{FOLLOWER}\0");
        let inboxes: Vec<QueueRef> = self.chats[&gh]
            .room
            .state
            .iter()
            .filter(|(k, _)| k.starts_with(&prefix))
            .filter_map(|(_, m)| serde_json::from_slice::<FollowerRec>(&m.body).ok()?.inbox)
            .collect();
        for q in inboxes {
            self.queue_keys(&s, &q)?;
        }
        self.save()?;
        self.flush().await;
        Ok(())
    }

    /// Put "all keys" for one follower in the outbox.
    fn queue_keys(&mut self, s: &ChannelSecrets, to: &QueueRef) -> Result<()> {
        let mut keys = s.old_keys.clone();
        keys.push(s.key.clone());
        let sig = self.provider.crypto().sign(SignatureScheme::ED25519, &keys_text(&s.feed, &keys), &s.write_sk).map_err(mls)?;
        self.queue(to, &Sealed::ChannelKeys { feed: s.feed.clone(), keys, sig }, None)
    }

    /// My own subscription to a channel I run follows its keys.
    fn refresh_admin_sub(&mut self, s: &ChannelSecrets) {
        if let Some(sub) = self.subs.iter_mut().find(|x| x.feed == s.feed)
            && (sub.key != s.key || sub.old_keys != s.old_keys)
        {
            let mut keys = s.old_keys.clone();
            keys.push(s.key.clone());
            sub.set_keys(keys);
        }
    }

    pub(crate) async fn raw_box(&self) -> Result<RawBox> {
        let p = &self.provider;
        let token = p.rand().random_vec(32).map_err(mls)?;
        let (auth_sk, auth_pub) = p.crypto().signature_key_gen(SignatureScheme::ED25519).map_err(mls)?;
        let ikm = p.rand().random_vec(32).map_err(mls)?;
        let kp = p.crypto().derive_hpke_keypair(SEAL, &ikm).map_err(mls)?;
        let token_hash = p.crypto().hash(HashType::Sha2_256, &token).map_err(mls)?;
        let ok = self.ds.create_queue(CreateQueue { auth_pub, token_hash }).await?;
        Ok(RawBox { r: QueueRef { qid: ok.qid, token, hpke_pub: kp.public }, auth_sk, hpke_sk: kp.private.as_ref().to_vec() })
    }

    /// Envelopes in a hand-made box after `after` (not acked yet), and the
    /// last number seen.
    pub(crate) async fn fetch_box(&self, b: &RawBox, after: u64) -> Result<(Vec<Sealed>, u64)> {
        let ts = now();
        let sig = self.provider.crypto().sign(SignatureScheme::ED25519, &fetch_sig_text(&b.r.qid, after, ts), &b.auth_sk).map_err(mls)?;
        let got = self.ds.fetch(Fetch { qid: b.r.qid.clone(), after, ts, sig }).await?;
        let last = got.items.last().map_or(after, |i| i.seq);
        Ok((got.items.iter().filter_map(|i| open_raw(&self.provider, &b.hpke_sk, &b.r.qid, &i.blob)).collect(), last))
    }

    pub(crate) async fn ack_box(&self, b: &RawBox, upto: u64) -> Result<()> {
        let ts = now();
        let sig = self.provider.crypto().sign(SignatureScheme::ED25519, &ack_sig_text(&b.r.qid, upto, ts), &b.auth_sk).map_err(mls)?;
        self.ds.ack(Ack { qid: b.r.qid.clone(), upto, ts, sig }).await?;
        Ok(())
    }

    /// Admin side: let in who asked with the current link (called by sync).
    /// Only phones that may write the follower list do it.
    async fn take_join_requests(&mut self, gh: &[u8]) -> Result<()> {
        let Some(req) = self.channel_secrets(gh).and_then(|s| s.requests) else { return Ok(()) };
        let levels = self.chats[gh].room.levels();
        if levels.user(&self.user) < levels.needed(FOLLOWER, true) {
            return Ok(());
        }
        let feed = self.channel_secrets(gh).map(|s| s.feed).unwrap_or_default();
        let ck = [b"chreq:".as_slice(), &feed].concat();
        let mut after = self.db.get(NS_APP, &ck)?.and_then(|v| v.try_into().ok()).map(u64::from_be_bytes).unwrap_or(0);
        loop {
            let (got, last) = self.fetch_box(&req, after).await?;
            if last == after {
                return Ok(());
            }
            for env in got {
                let Sealed::ChannelJoin { user, secret, inbox, ts, sig } = env else { continue };
                let Some(s) = self.channel_secrets(gh) else { return Ok(()) };
                // Old link, or taken out by an admin: not let in.
                if secret != s.secret || self.follower(gh, &user).is_some_and(|r| r.inbox.is_none()) {
                    continue;
                }
                let uik = match self.ds.uik_get(UikGet { user: user.clone(), find: None }).await {
                    Ok(k) => k.uik,
                    Err(e) if is_transient(&e) => return Err(e.into()),
                    Err(_) => continue,
                };
                let text = join_text(&s.feed, &user, &secret, &inbox, ts);
                if self.provider.crypto().verify_signature(SignatureScheme::ED25519, &text, &uik, &sig).is_err() {
                    continue;
                }
                if self.follower(gh, &user).and_then(|r| r.inbox) != Some(inbox.clone()) {
                    self.send_event(gh, FOLLOWER, Some(&user), &serde_json::to_vec(&FollowerRec { inbox: Some(inbox.clone()) }).map_err(mls)?).await?;
                }
                self.queue_keys(&s, &inbox)?;
            }
            after = last;
            self.db.apply(&[(NS_APP, ck.clone(), Some(after.to_be_bytes().to_vec()))])?;
            self.save()?;
            self.flush().await;
            self.ack_box(&req, after).await?;
        }
    }

    /// Post to a channel I run. Returns the post id.
    pub async fn channel_post(&mut self, admin_chat: &str, kind: &str, body: &[u8]) -> Result<String> {
        let (gh, _) = self.chat(admin_chat)?;
        let s = self.channel_secrets(&gh).ok_or(Error::Other("not a channel"))?;
        let id = hex(&self.provider.rand().random_vec(16).map_err(mls)?);
        let p = Post { id: id.clone(), ts: now(), from: self.identity(), kind: kind.to_string(), body: body.to_vec() };
        let mut plain = serde_json::to_vec(&p).map_err(mls)?;
        let n = plain.len() as u32;
        let mut padded = n.to_be_bytes().to_vec();
        padded.append(&mut plain);
        padded.resize(padded.len().div_ceil(PAD) * PAD, 0);
        let nonce = self.provider.rand().random_vec(12).map_err(mls)?;
        let ct = self.provider.crypto().aead_encrypt(AeadType::ChaCha20Poly1305, &s.key, &padded, &nonce, &post_aad(&s.feed)).map_err(mls)?;
        let mut blob = nonce;
        blob.extend_from_slice(&ct);
        let ts = now();
        let sig = self.provider.crypto().sign(SignatureScheme::ED25519, &feed_post_sig_text(&s.feed, &blob, ts), &s.write_sk).map_err(mls)?;
        self.ds.feed_post(FeedPost { id: s.feed, blob, ts, sig }).await?;
        Ok(id)
    }

fn parse_link(link: &str) -> Result<LinkData> {
        let d: LinkData = serde_json::from_str(link.strip_prefix(LINK_PREFIX).ok_or(Error::Other("not a channel link"))?)
            .map_err(|_| Error::Other("not a channel link"))?;
        let ok = d.feed.len() == 32
            && d.write_pub.len() == 32
            && match d.req {
                None => d.key.len() == 32,
                Some(_) => d.key.is_empty() && d.secret.len() == 32,
            };
        if ok { Ok(d) } else { Err(Error::Other("not a channel link")) }
    }

    /// The channel id a link is for (None: not a channel link).
    pub fn link_channel(link: &str) -> Option<String> {
        Self::parse_link(link).ok().map(|d| hex(&d.feed))
    }

    /// Follow a public channel from its link. Returns the channel id.
    /// (A private channel's link needs `join_channel`.)
    pub fn follow(&mut self, link: &str) -> Result<String> {
        let d = Self::parse_link(link)?;
        if d.req.is_some() {
            return Err(Error::Other("private channel: ask to join"));
        }
        let id = hex(&d.feed);
        if !self.subs.iter().any(|s| s.feed == d.feed) {
            self.subs.push(Sub { feed: d.feed, key: d.key, write_pub: d.write_pub, after: 0, old_keys: vec![], key_start: vec![u64::MAX], inbox: None, inbox_after: 0 });
            self.save()?;
        }
        Ok(id)
    }

    /// Follow any channel from its link. Private: sends the request (signed
    /// with my identity key, so admins see who asks); posts show up once an
    /// admin's phone lets me in. Returns the channel id.
    pub async fn join_channel(&mut self, link: &str) -> Result<String> {
        let d = Self::parse_link(link)?;
        let Some(req) = d.req.clone() else { return self.follow(link) };
        let id = hex(&d.feed);
        let inbox = self.raw_box().await?;
        let ts = now();
        let sig = self
            .provider
            .crypto()
            .sign(SignatureScheme::ED25519, &join_text(&d.feed, &self.user, &d.secret, &inbox.r, ts), &self.uik.0)
            .map_err(mls)?;
        let ask = Sealed::ChannelJoin { user: self.user.clone(), secret: d.secret, inbox: inbox.r.clone(), ts, sig };
        match self.subs.iter_mut().find(|s| s.feed == d.feed) {
            // Asking again (e.g. new link): keys I have stay.
            Some(s) => {
                s.inbox = Some(inbox);
                s.inbox_after = 0;
            }
            None => self.subs.push(Sub { feed: d.feed, key: vec![], write_pub: d.write_pub, after: 0, old_keys: vec![], key_start: vec![], inbox: Some(inbox), inbox_after: 0 }),
        }
        self.queue(&req, &ask, None)?;
        self.save()?;
        self.flush().await;
        Ok(id)
    }

    /// Have I been let into this channel yet (always true for public ones)?
    pub fn channel_let_in(&self, channel: &str) -> bool {
        self.sub(channel).is_ok_and(|s| !s.key.is_empty())
    }

    pub fn unfollow(&mut self, channel: &str) -> Result<()> {
        if let Some(feed) = unhex(channel) {
            self.db.drop_msgs(&post_chat(&feed))?;
        }
        self.subs.retain(|s| hex(&s.feed) != channel);
        self.save()
    }

    /// Keep a post on this phone. "state:<kind>" posts are the channel's
    /// name, photo and so on (followers aren't in the admins' chat); a
    /// "m.room.redaction" post takes the post it names off.
    fn keep_post(&mut self, feed: &[u8], seq: u64, p: &Post) -> Result<()> {
        if let Some(kind) = p.kind.strip_prefix(STATE_POST) {
            let key = [b"feedst:".as_slice(), feed, b"\0", kind.as_bytes()].concat();
            self.db.apply(&[(NS_APP, key, Some(p.body.clone()))])?;
            return Ok(());
        }
        let chat = post_chat(feed);
        if p.kind == REDACTION {
            let gone = serde_json::from_slice::<serde_json::Value>(&p.body).ok().and_then(|v| v["redacts"].as_str().map(|x| x.trim_start_matches('$').to_string()));
            if let Some(id) = gone
                && let Some((_, raw)) = self.db.get_msg(&chat, &id)?
                && let Ok(mut old) = serde_json::from_slice::<ChannelPostRow>(&raw)
            {
                old.body = b"{}".to_vec();
                old.redacted = true;
                self.db.put_msg(&chat, &id, &serde_json::to_vec(&old).map_err(mls)?)?;
            }
            return Ok(());
        }
        let row = ChannelPostRow { seq, id: p.id.clone(), from: p.from.clone(), ts: p.ts, kind: p.kind.clone(), body: p.body.clone(), redacted: false };
        self.db.add_msg(&chat, &p.id, &serde_json::to_vec(&row).map_err(mls)?)?;
        Ok(())
    }

    /// Posts of a channel I follow kept on this phone: newest `limit` before
    /// local number `before` (0 = newest), oldest first.
    pub fn channel_posts(&self, channel: &str, before: i64, limit: u32) -> Result<Vec<(i64, ChannelPostRow)>> {
        let feed = unhex(channel).ok_or(Error::Other("bad channel"))?;
        Ok(self.db.msgs(&post_chat(&feed), before, limit)?.into_iter().filter_map(|(n, v)| Some((n, serde_json::from_slice(&v).ok()?))).collect())
    }

    /// One kept post by id.
    pub fn channel_post_by_id(&self, channel: &str, id: &str) -> Result<Option<ChannelPostRow>> {
        let feed = unhex(channel).ok_or(Error::Other("bad channel"))?;
        Ok(self.db.get_msg(&post_chat(&feed), id)?.and_then(|(_, v)| serde_json::from_slice(&v).ok()))
    }

    /// A channel's newest "state:<kind>" post body (name, photo, …).
    pub fn channel_state(&self, channel: &str, kind: &str) -> Result<Option<Vec<u8>>> {
        let feed = unhex(channel).ok_or(Error::Other("bad channel"))?;
        Ok(self.db.get(NS_APP, &[b"feedst:".as_slice(), &feed, b"\0", kind.as_bytes()].concat())?)
    }

    /// The channel (feed id) an admins' chat runs, if it runs one.
    pub fn channel_of_chat(&self, admin_chat: &str) -> Option<String> {
        let (gh, _) = self.chat(admin_chat).ok()?;
        self.channel_secrets(&gh).map(|s| hex(&s.feed))
    }

    /// The admins' chat of a channel, when I am one of its admins.
    pub fn chat_of_channel(&self, channel: &str) -> Option<ChatId> {
        let feed = unhex(channel)?;
        self.chats.keys().find(|gh| self.channel_secrets(gh).is_some_and(|s| s.feed == feed)).map(|gh| hex(gh))
    }

    /// Channels I follow.
    pub fn following(&self) -> Vec<String> {
        self.subs.iter().map(|s| hex(&s.feed)).collect()
    }

    /// Read new posts of every channel I follow (called by `sync`).
    pub(crate) async fn read_channels(&mut self) -> Result<Vec<Event>> {
        // Channels I run: my own subscription follows their keys; let in
        // who asked.
        let mut run: Vec<Vec<u8>> = self.chats.keys().filter(|gh| self.channel_secrets(gh).is_some()).cloned().collect();
        run.sort();
        for gh in run {
            if let Some(s) = self.channel_secrets(&gh) {
                self.refresh_admin_sub(&s);
            }
            self.take_join_requests(&gh).await?;
        }
        let mut ev = vec![];
        for i in 0..self.subs.len() {
            self.read_inbox(i).await?;
            if self.subs[i].key.is_empty() {
                continue; // not let in yet
            }
            ev.append(&mut self.read_sub(i).await?);
        }
        Ok(ev)
    }

    /// New posts of one channel (kept on the phone), as events.
    async fn read_sub(&mut self, i: usize) -> Result<Vec<Event>> {
        let mut ev = vec![];
        loop {
            let s = self.subs[i].clone();
            let got = self.ds.feed_read(FeedRead { id: s.feed.clone(), after: s.after }).await?;
            if got.items.is_empty() {
                return Ok(ev);
            }
            for it in got.items {
                self.subs[i].after = it.seq;
                if let Some((k, p)) = self.open_post(&s, &it.blob) {
                    let start = &mut self.subs[i].key_start[k];
                    *start = (*start).min(it.seq);
                    self.keep_post(&s.feed, it.seq, &p)?;
                    ev.push(Event::ChannelPost { channel: hex(&s.feed), seq: it.seq, id: p.id, from: p.from, ts: p.ts, kind: p.kind, body: p.body });
                }
            }
            self.save()?;
        }
    }

    /// Read one channel now (e.g. right after posting, so my own post is
    /// on this phone at once). Its posts are not repeated by `sync`.
    pub async fn channel_catch_up(&mut self, channel: &str) -> Result<()> {
        let Some(i) = self.subs.iter().position(|s| hex(&s.feed) == channel && !s.key.is_empty()) else { return Ok(()) };
        self.read_sub(i).await.map(|_| ())
    }

    /// Private channel I follow: take keys an admin sent me.
    async fn read_inbox(&mut self, i: usize) -> Result<()> {
        let Some(b) = self.subs[i].inbox.clone() else { return Ok(()) };
        loop {
            let (got, last) = self.fetch_box(&b, self.subs[i].inbox_after).await?;
            if last == self.subs[i].inbox_after {
                return Ok(());
            }
            for env in got {
                let s = &self.subs[i];
                let Sealed::ChannelKeys { feed, keys, sig } = env else { continue };
                // Only the admins (write key) give keys; never go back to
                // an older list.
                if feed != s.feed || keys.len() < s.keys().len() || keys.iter().any(|k| k.len() != 32) {
                    continue;
                }
                if self.provider.crypto().verify_signature(SignatureScheme::ED25519, &keys_text(&feed, &keys), &s.write_pub, &sig).is_err() {
                    continue;
                }
                self.subs[i].set_keys(keys);
            }
            self.subs[i].inbox_after = last;
            self.save()?;
            self.ack_box(&b, last).await?;
        }
    }

    /// Open something sealed with one of the channel's keys, newest key
    /// first; only keys from index `min` on. Returns (key index, plain).
    fn open_any(&self, s: &Sub, min: usize, blob: &[u8], aad: &[u8]) -> Option<(usize, Vec<u8>)> {
        if blob.len() < 12 + 16 {
            return None;
        }
        let keys = s.keys();
        (min..keys.len()).rev().find_map(|k| {
            let pt = self.provider.crypto().aead_decrypt(AeadType::ChaCha20Poly1305, keys[k], &blob[12..], &blob[..12], aad).ok()?;
            Some((k, pt))
        })
    }

    fn sub(&self, channel: &str) -> Result<Sub> {
        self.subs.iter().find(|s| hex(&s.feed) == channel).cloned().ok_or(Error::Other("not following this channel"))
    }

    /// A channel I follow and have the key of.
    fn sub_in(&self, channel: &str) -> Result<Sub> {
        let s = self.sub(channel)?;
        if s.key.is_empty() { Err(Error::Other("not let in yet")) } else { Ok(s) }
    }

    /// Count one view of a post (call when the post is shown, once).
    pub async fn channel_view(&self, channel: &str, seq: u64) -> Result<()> {
        let s = self.sub(channel)?;
        self.ds.feed_view(FeedView { id: s.feed, seq, pass: self.pass_now() }).await?;
        Ok(())
    }

    /// My per-post handle: the same on all my phones, unlinkable between posts.
    fn react_handle(&self, feed: &[u8], seq: u64) -> Result<Vec<u8>> {
        let mut v = b"burumy react handle v0".to_vec();
        v.extend_from_slice(&self.uik.0);
        v.extend_from_slice(feed);
        v.extend_from_slice(&seq.to_be_bytes());
        self.sha(&v)
    }

    /// React to a post with one emoji, change it, or take it back (None).
    pub async fn channel_react(&self, channel: &str, seq: u64, emoji: Option<&str>) -> Result<()> {
        let s = self.sub_in(channel)?;
        let handle = self.react_handle(&s.feed, seq)?;
        let blob = match emoji {
            None => vec![],
            Some(e) => {
                let b = e.as_bytes();
                if b.is_empty() || b.len() > 31 {
                    return Err(Error::Other("one emoji"));
                }
                let mut padded = vec![b.len() as u8];
                padded.extend_from_slice(b);
                padded.resize(32, 0);
                let nonce = self.provider.rand().random_vec(12).map_err(mls)?;
                let ct = self
                    .provider
                    .crypto()
                    .aead_encrypt(AeadType::ChaCha20Poly1305, &s.key, &padded, &nonce, &react_aad(&s.feed, seq))
                    .map_err(mls)?;
                let mut blob = nonce;
                blob.extend_from_slice(&ct);
                blob
            }
        };
        self.ds.feed_react(FeedReact { id: s.feed, seq, handle, blob, pass: self.pass_now() }).await?;
        Ok(())
    }

    /// Views and emoji counts of some posts (seq, views, [(emoji, count)]
    /// most first). Counted from the newest `MAX_REACT_BLOBS` reactions per
    /// post; `total` reactions may be higher on very big channels.
    pub async fn channel_stats(&self, channel: &str, seqs: &[u64]) -> Result<Vec<ChannelStats>> {
        let s = self.sub(channel)?;
        let got = self.ds.feed_stats(FeedStats { id: s.feed.clone(), seqs: seqs.to_vec() }).await?;
        let mut out = vec![];
        for p in got.posts {
            let mut counts: Vec<(String, u64)> = vec![];
            for b in &p.blobs {
                if b.len() != REACT_BLOB {
                    continue;
                }
                let Some((_, pt)) = self.open_any(&s, s.min_key(p.seq), b, &react_aad(&s.feed, p.seq)) else { continue };
                let n = pt[0] as usize;
                let Some(e) = pt.get(1..1 + n).and_then(|x| std::str::from_utf8(x).ok()) else { continue };
                match counts.iter_mut().find(|(k, _)| k == e) {
                    Some((_, c)) => *c += 1,
                    None => counts.push((e.to_string(), 1)),
                }
            }
            counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            out.push(ChannelStats { seq: p.seq, views: p.views, total: p.reactions, emoji: counts, comments: p.comments });
        }
        Ok(out)
    }

    // ---- comments ----

    fn comment_handle(&self, feed: &[u8], seq: u64, ts: u64, text: &str) -> Result<Vec<u8>> {
        let mut v = b"burumy comment handle v0".to_vec();
        v.extend_from_slice(&self.uik.0);
        v.extend_from_slice(feed);
        v.extend_from_slice(&seq.to_be_bytes());
        v.extend_from_slice(&ts.to_be_bytes());
        v.extend_from_slice(&self.sha(text.as_bytes())?);
        self.sha(&v)
    }

    /// Comment under a post, signed with my identity key and sealed with
    /// the channel key: followers see who wrote it, the server doesn't.
    /// Returns the comment's number.
    pub async fn channel_comment(&self, channel: &str, seq: u64, text: &str) -> Result<u64> {
        self.comment_as(channel, seq, &self.user.clone(), text).await
    }

    /// For tests only: a cheat phone that claims to be someone else.
    #[cfg(feature = "test-hooks")]
    #[doc(hidden)]
    pub async fn channel_comment_as(&self, channel: &str, seq: u64, from: &str, text: &str) -> Result<u64> {
        self.comment_as(channel, seq, from, text).await
    }

    async fn comment_as(&self, channel: &str, seq: u64, from: &str, text: &str) -> Result<u64> {
        let s = self.sub_in(channel)?;
        let ts = now();
        let sig = self
            .provider
            .crypto()
            .sign(SignatureScheme::ED25519, &comment_text(&s.feed, seq, from, ts, text), &self.uik.0)
            .map_err(mls)?;
        let body = CommentBody { from: from.to_string(), ts, text: text.to_string(), sig };
        let mut plain = serde_json::to_vec(&body).map_err(mls)?;
        let n = plain.len() as u32;
        let mut padded = n.to_be_bytes().to_vec();
        padded.append(&mut plain);
        padded.resize(padded.len().div_ceil(PAD) * PAD, 0);
        if padded.len() + 12 + 16 > MAX_COMMENT_BLOB {
            return Err(Error::Other("comment too long"));
        }
        let nonce = self.provider.rand().random_vec(12).map_err(mls)?;
        let ct = self
            .provider
            .crypto()
            .aead_encrypt(AeadType::ChaCha20Poly1305, &s.key, &padded, &nonce, &comment_aad(&s.feed, seq))
            .map_err(mls)?;
        let mut blob = nonce;
        blob.extend_from_slice(&ct);
        let handle = self.comment_handle(&s.feed, seq, ts, text)?;
        Ok(self.ds.feed_comment(FeedComment { id: s.feed, seq, handle, blob, pass: self.pass_now() }).await?.n)
    }

    fn open_comment(&self, s: &Sub, seq: u64, blob: &[u8]) -> Option<CommentBody> {
        let (_, pt) = self.open_any(s, s.min_key(seq), blob, &comment_aad(&s.feed, seq))?;
        let n = u32::from_be_bytes(pt.get(..4)?.try_into().ok()?) as usize;
        serde_json::from_slice(pt.get(4..4 + n)?).ok()
    }

    /// Comments of a post after number `after`, oldest first (up to 200).
    /// Forged ones (signature doesn't match the writer's key) are left out.
    pub async fn channel_comments(&self, channel: &str, seq: u64, after: u64) -> Result<Vec<Comment>> {
        let s = self.sub(channel)?;
        // Junk that doesn't open (someone pumping the comments) must not
        // hide the real ones behind it (500명 검수 CH3): read on past a
        // page of junk, up to 50 pages.
        let mut items = vec![];
        let mut from = after;
        for _ in 0..50 {
            let got = self.ds.feed_comments(FeedComments { id: s.feed.clone(), seq, after: from }).await?.items;
            let full = got.len() >= 200;
            let Some(last) = got.last().map(|i| i.seq) else { break };
            from = last;
            let any = got.iter().any(|it| self.open_comment(&s, seq, &it.blob).is_some());
            items.extend(got);
            if any || !full {
                break;
            }
        }
        let mut keys: HashMap<String, Option<Vec<u8>>> = HashMap::new();
        keys.insert(self.user.clone(), Some(self.uik.1.clone()));
        let mut out = vec![];
        for it in items {
            let Some(b) = self.open_comment(&s, seq, &it.blob) else { continue };
            if !keys.contains_key(&b.from) {
                let k = self.ds.uik_get(UikGet { user: b.from.clone(), find: None }).await.ok().map(|x| x.uik);
                keys.insert(b.from.clone(), k);
            }
            let check = match &keys[&b.from] {
                None => CommentKey::Unchecked,
                Some(uik) => {
                    let text = comment_text(&s.feed, seq, &b.from, b.ts, &b.text);
                    if self.provider.crypto().verify_signature(SignatureScheme::ED25519, &text, uik, &b.sig).is_err() {
                        continue;
                    }
                    match self.pin_state(&b.from, uik)? {
                        PinState::Same => CommentKey::Known,
                        PinState::New => CommentKey::NotMet,
                        PinState::Changed { .. } => CommentKey::Changed,
                    }
                }
            };
            out.push(Comment { n: it.seq, mine: b.from == self.user && check == CommentKey::Known, from: b.from, ts: b.ts, text: b.text, key: check });
        }
        Ok(out)
    }

    /// Delete my own comment.
    pub async fn channel_uncomment(&self, channel: &str, seq: u64, n: u64) -> Result<()> {
        let s = self.sub(channel)?;
        let got = self.ds.feed_comments(FeedComments { id: s.feed.clone(), seq, after: n.saturating_sub(1) }).await?;
        let it = got.items.into_iter().find(|i| i.seq == n).ok_or(Error::Other("no such comment"))?;
        let b = self.open_comment(&s, seq, &it.blob).ok_or(Error::Other("no such comment"))?;
        if b.from != self.user {
            return Err(Error::Other("not my comment"));
        }
        let handle = self.comment_handle(&s.feed, seq, b.ts, &b.text)?;
        self.ds.feed_uncomment(FeedUncomment { id: s.feed, seq, n, handle, ts: 0, sig: vec![] }).await?;
        Ok(())
    }

    /// Admins: remove anyone's comment under a post of a channel I run.
    pub async fn channel_remove_comment(&self, admin_chat: &str, seq: u64, n: u64) -> Result<()> {
        let (gh, _) = self.chat(admin_chat)?;
        let s = self.channel_secrets(&gh).ok_or(Error::Other("not a channel"))?;
        let ts = now();
        let sig = self
            .provider
            .crypto()
            .sign(SignatureScheme::ED25519, &comment_del_sig_text(&s.feed, seq, n, ts), &s.write_sk)
            .map_err(mls)?;
        self.ds.feed_uncomment(FeedUncomment { id: s.feed, seq, n, handle: vec![], ts, sig }).await?;
        Ok(())
    }

    fn open_post(&self, s: &Sub, item: &[u8]) -> Option<(usize, Post)> {
        if item.len() < 8 + 64 + 12 + 16 + 4 {
            return None;
        }
        // Only the admins' write key makes posts (not the server, not a
        // follower who has the channel key).
        let ts = u64::from_be_bytes(item[..8].try_into().ok()?);
        let (sig, blob) = (&item[8..72], &item[72..]);
        self.provider.crypto().verify_signature(SignatureScheme::ED25519, &feed_post_sig_text(&s.feed, blob, ts), &s.write_pub, sig).ok()?;
        let (k, pt) = self.open_any(s, 0, blob, &post_aad(&s.feed))?;
        let n = u32::from_be_bytes(pt.get(..4)?.try_into().ok()?) as usize;
        Some((k, serde_json::from_slice(pt.get(4..4 + n)?).ok()?))
    }
}
