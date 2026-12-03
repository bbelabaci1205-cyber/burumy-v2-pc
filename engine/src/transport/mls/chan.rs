// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Channels on MLS (v2 parity #8, 2026-12-03): a channel is a feed
//! (mls/core/src/channel.rs), not a chat everyone is in.
//!
//! - Room id = "!<feed hex>:<server>" for everyone (64 hex, chats have 32).
//!   Admins: that id stands for their admins' chat too (`Snap::chan_admin`),
//!   so settings, admins and levels work as for any chat. Followers are not
//!   MLS members: the server, admins and other followers don't see them.
//! - Timeline = the feed's posts, kept on each phone (event id "$<post id>",
//!   same on every phone). Admins post with the feed's write key; edits are
//!   posts too, deletions a "m.room.redaction" post.
//! - Name, about, photo and the channel mark go out as "state:<kind>" posts,
//!   so followers can show the channel without being in the admins' chat.
use burumy_mls::channel::{ChannelPostRow, CommentKey, REDACTION, STATE_POST};

use crate::transport::{FeedComment, FeedStat};

use super::*;

/// Event id of my reaction on post `seq` ("$r<seq>"; post ids are hex).
const REACT_ID: &str = "$r";

/// My data key: the newest post whose view I counted.
const SEEN: &str = "seen";

/// State a follower needs to show the channel (copied to the feed).
pub(super) const SHOWN_STATE: [&str; 5] = [kinds::CREATE, kinds::NAME, kinds::TOPIC, kinds::AVATAR, kinds::JOIN_RULE];

/// Does this creation content make a channel?
pub(super) fn is_channel_create(c: &Value) -> bool {
    c["type"] == "app.burumy.channel" || c["im.securemessenger.channel"] == true
}

impl MlsTransport {
    /// The feed behind a room id, when the room is a channel I follow or run.
    pub(super) fn feed_of(&self, r: &RoomId) -> Option<String> {
        let s = r.as_str().strip_prefix('!')?;
        let h = s.split_once(':').map(|(h, _)| h).unwrap_or(s);
        self.0.snap.read().unwrap().chan_follow.contains(h).then(|| h.to_string())
    }

    /// I run this channel (its admins' chat is on this phone).
    pub(super) fn chan_admin_chat(&self, feed: &str) -> Option<String> {
        self.0.snap.read().unwrap().chan_admin.get(feed).cloned()
    }

    /// What a follower (not in the admins' chat) shows for a channel.
    pub(super) fn follower_info(d: &Dev, feed: &str) -> RoomInfo {
        let st = |k: &str| d.channel_state(feed, k).ok().flatten().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        RoomInfo {
            name: st(kinds::NAME).and_then(|v| v["name"].as_str().map(str::to_string)),
            topic: st(kinds::TOPIC).and_then(|v| v["topic"].as_str().map(str::to_string)),
            avatar_url: st(kinds::AVATAR).and_then(|v| v["url"].as_str().map(str::to_string)),
            membership: Some(Membership::Joined),
            join_rule: Some(st(kinds::JOIN_RULE).and_then(|v| v["join_rule"].as_str().map(str::to_string)).unwrap_or("public".into())),
            ..Default::default()
        }
    }

    /// A kept post as the engine's Event.
    pub(super) fn post_event(&self, feed: &str, p: &ChannelPostRow) -> Event {
        let user = burumy_mls::user_of(&p.from);
        let device = p.from.split_once('/').map(|(_, d)| d.to_string());
        let j = json!({
            "event_id": format!("${}", p.id),
            "sender": self.uid(user).to_string(),
            "origin_server_ts": p.ts * 1000,
            "type": p.kind,
            "content": if p.redacted { json!({}) } else { content_of(&p.body) },
            "unsigned": if p.redacted { json!({ "redacted_because": {} }) } else { json!({}) },
        });
        Event::from_json(self.rid(feed).as_str(), j, true, false, device)
    }

    pub(super) async fn chan_events(&self, feed: &str, limit: u32) -> Result<Vec<Event>> {
        let posts = self.with(async |d| Ok(d.channel_posts(feed, 0, limit)?)).await?;
        Ok(posts.iter().map(|(_, p)| self.post_event(feed, p)).collect())
    }

    pub(super) async fn chan_event(&self, feed: &str, id: &EventId) -> Result<Event> {
        let mid = id.as_str().trim_start_matches('$').to_string();
        let p = self.with(async |d| Ok(d.channel_post_by_id(feed, &mid)?)).await?.ok_or_else(|| anyhow!("no such event"))?;
        Ok(self.post_event(feed, &p))
    }

    /// A post, an edit or a reaction into a channel. Reactions are sealed
    /// per person (anyone following); everything else needs an admin.
    pub(super) async fn chan_send(&self, feed: &str, kind: &str, content: Value) -> Result<EventId> {
        if kind == "m.reaction" {
            let target = content["m.relates_to"]["event_id"].as_str().unwrap_or_default().trim_start_matches('$').to_string();
            let key = content["m.relates_to"]["key"].as_str().map(str::to_string);
            let seq = self.with(async |d| Ok(d.channel_post_by_id(feed, &target)?)).await?.ok_or_else(|| anyhow!("no such post"))?.seq;
            self.chan_react(feed, seq, key).await?;
            return Ok(EventId::from_trusted(&format!("{REACT_ID}{seq}")));
        }
        let chat = self.chan_admin_chat(feed).ok_or_else(|| anyhow!("only the channel's admins post"))?;
        let b = serde_json::to_vec(&content)?;
        let id = self
            .with(async |d| {
                let id = d.channel_post(&chat, kind, &b).await?;
                // My own post on this phone at once (best effort).
                let _ = d.channel_catch_up(feed).await;
                Ok(id)
            })
            .await?;
        Ok(EventId::from_trusted(&format!("${id}")))
    }

    pub(super) async fn chan_redact(&self, feed: &str, id: &EventId) -> Result<()> {
        // Taking my reaction back ("$r<seq>", see chan_send).
        if let Some(seq) = id.as_str().strip_prefix(REACT_ID).and_then(|n| n.parse::<u64>().ok()) {
            return self.chan_react(feed, seq, None).await;
        }
        self.chan_send(feed, REDACTION, json!({ "redacts": id.as_str() })).await.map(|_| ())
    }

    /// My reaction on a post (one per person; None = taken back). Which
    /// emoji I chose is kept in my own data, so my phones agree.
    async fn chan_react(&self, feed: &str, seq: u64, key: Option<String>) -> Result<()> {
        let k = format!("r{seq}");
        let b = key.clone().unwrap_or_default().into_bytes();
        self.with(async |d| {
            d.channel_react(feed, seq, key.as_deref()).await?;
            Ok(d.set_my_chat_data(feed, &k, &b).await?)
        })
        .await
    }

    /// Counts of some posts (by event id). Showing them counts my view of
    /// the posts I haven't seen yet: once per person (the newest seen post
    /// is kept in my own data, so my other phones don't count again).
    pub(super) async fn chan_stats(&self, feed: &str, ids: &[String]) -> Result<BTreeMap<String, FeedStat>> {
        self.with(async |d| {
            let mut by_seq = BTreeMap::new();
            for id in ids {
                if let Some(p) = d.channel_post_by_id(feed, id.trim_start_matches('$'))? {
                    by_seq.insert(p.seq, id.clone());
                }
            }
            let mut out = BTreeMap::new();
            let Some(&last) = by_seq.keys().next_back() else { return Ok(out) };
            let seen = d.my_chat_data(feed, SEEN).and_then(|b| String::from_utf8(b).ok()).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            if last > seen {
                for &seq in by_seq.keys().filter(|&&s| s > seen) {
                    // Best effort: a view not counted is not worth an error.
                    let _ = d.channel_view(feed, seq).await;
                }
                let _ = d.set_my_chat_data(feed, SEEN, last.to_string().as_bytes()).await;
            }
            let seqs: Vec<u64> = by_seq.keys().copied().collect();
            for chunk in seqs.chunks(burumy_mls_proto::MAX_STATS_SEQS) {
                for st in d.channel_stats(feed, chunk).await? {
                    let Some(id) = by_seq.get(&st.seq) else { continue };
                    let mine = d.my_chat_data(feed, &format!("r{}", st.seq)).and_then(|b| String::from_utf8(b).ok()).filter(|e| !e.is_empty());
                    let reactions = st
                        .emoji
                        .into_iter()
                        .map(|(e, n)| {
                            let m = (mine.as_deref() == Some(e.as_str())).then(|| format!("{REACT_ID}{}", st.seq));
                            (e, n as u32, m)
                        })
                        .collect();
                    out.insert(id.clone(), FeedStat { reactions, views: st.views, comments: st.comments });
                }
            }
            Ok(out)
        })
        .await
    }

    fn post_seq(d: &Dev, feed: &str, post: &str) -> Result<u64> {
        Ok(d.channel_post_by_id(feed, post.trim_start_matches('$'))?.ok_or_else(|| anyhow!("no such post"))?.seq)
    }

    /// Comments under a post, oldest first (all pages).
    pub(super) async fn chan_comments(&self, feed: &str, post: &str) -> Result<Vec<FeedComment>> {
        let admin = self.chan_admin_chat(feed).is_some();
        let list = self
            .with(async |d| {
                let seq = Self::post_seq(d, feed, post)?;
                let mut all = vec![];
                loop {
                    let after = all.last().map(|c: &burumy_mls::channel::Comment| c.n).unwrap_or(0);
                    let page = d.channel_comments(feed, seq, after).await?;
                    let full = page.len() >= 200;
                    all.extend(page);
                    if !full || all.len() >= 5000 {
                        break;
                    }
                }
                Ok(all)
            })
            .await?;
        Ok(list
            .into_iter()
            .map(|c| FeedComment {
                n: c.n,
                sender: self.uid(&c.from).to_string(),
                ts: c.ts * 1000,
                text: c.text,
                mine: c.mine,
                can_delete: c.mine || admin,
                key: match c.key {
                    CommentKey::Known => "known",
                    CommentKey::NotMet => "new",
                    CommentKey::Changed => "changed",
                    CommentKey::Unchecked => "unchecked",
                }
                .into(),
            })
            .collect())
    }

    pub(super) async fn chan_comment(&self, feed: &str, post: &str, text: &str) -> Result<u64> {
        let text = text.trim();
        anyhow::ensure!(!text.is_empty(), "empty comment");
        self.with(async |d| {
            let seq = Self::post_seq(d, feed, post)?;
            Ok(d.channel_comment(feed, seq, text).await?)
        })
        .await
    }

    /// Mine: taken back. Someone else's: removed by an admin (me).
    pub(super) async fn chan_uncomment(&self, feed: &str, post: &str, n: u64) -> Result<()> {
        let chat = self.chan_admin_chat(feed);
        self.with(async |d| {
            let seq = Self::post_seq(d, feed, post)?;
            match d.channel_uncomment(feed, seq, n).await {
                Ok(()) => Ok(()),
                Err(e) => match &chat {
                    Some(c) => Ok(d.channel_remove_comment(c, seq, n).await?),
                    None => Err(e.into()),
                },
            }
        })
        .await
    }

    /// After an admin changed shown state: followers get it as a post.
    pub(super) async fn chan_state_copy(&self, d: &mut Dev, chat: &str, kind: &str, key: &str, body: &[u8]) {
        if key.is_empty() && SHOWN_STATE.contains(&kind) && d.channel_of_chat(chat).is_some() {
            let _ = d.channel_post(chat, &format!("{STATE_POST}{kind}"), body).await;
        }
    }

    /// State of a channel I only follow (from its state posts).
    pub(super) async fn chan_state(&self, feed: &str, kind: &str, key: &str) -> Result<Option<Value>> {
        if !key.is_empty() {
            return Ok(None);
        }
        let b = self.with(async |d| Ok(d.channel_state(feed, kind)?)).await?;
        Ok(b.map(|b| json!({ "type": kind, "state_key": "", "content": content_of(&b), "sender": "", "event_id": "" })))
    }

    /// A follower's levels: may read and react, not post or change things.
    pub(super) fn follower_levels() -> Levels {
        Levels { events_default: 100, state_default: 100, invite: 100, kick: 100, ban: 100, redact: 100, ..Default::default() }
    }
}
