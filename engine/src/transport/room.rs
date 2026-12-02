// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! A handle on one chat for engine code: the room id plus the transport.
//! Every method is a thin call into [`Transport`]; nothing here knows
//! about Matrix or MLS.

use anyhow::Result;
use serde_json::Value;

use super::{Active, Event, EventId, Levels, MemberInfo, Membership, RoomId, RoomInfo, Transport, UserId};

#[derive(Clone)]
pub struct Room {
    pub(crate) t: Active,
    pub(crate) id: RoomId,
}

impl Room {
    pub fn room_id(&self) -> &RoomId {
        &self.id
    }
    /// Local facts about the room (name, members count, 1:1 targets …).
    pub fn info(&self) -> RoomInfo {
        self.t.room_info(&self.id).unwrap_or_default()
    }
    pub fn name(&self) -> Option<String> {
        self.info().name
    }
    pub fn topic(&self) -> Option<String> {
        self.info().topic
    }
    pub fn joined_members_count(&self) -> u64 {
        self.info().joined_count
    }
    pub fn direct_targets(&self) -> Vec<UserId> {
        self.info().direct_targets
    }
    pub fn creators(&self) -> Vec<UserId> {
        self.info().creators
    }
    pub fn membership(&self) -> Option<Membership> {
        self.info().membership
    }
    pub fn join_rule(&self) -> Option<String> {
        self.info().join_rule
    }
    pub async fn display_name(&self) -> Option<String> {
        self.t.room_display_name(&self.id).await
    }
    pub async fn is_direct(&self) -> Result<bool> {
        self.t.is_direct(&self.id).await
    }
    pub async fn is_encrypted(&self) -> Result<bool> {
        self.t.is_encrypted(&self.id).await
    }
    pub async fn members(&self, which: &[Membership]) -> Result<Vec<MemberInfo>> {
        self.t.members(&self.id, which).await
    }
    pub async fn member(&self, user: &UserId) -> Result<Option<MemberInfo>> {
        self.t.member(&self.id, user).await
    }
    /// In the room right now.
    pub async fn is_joined(&self, user: &UserId) -> Result<bool> {
        Ok(self.member(user).await?.is_some_and(|m| m.membership == Membership::Joined))
    }
    pub async fn levels(&self) -> Result<Levels> {
        self.t.levels(&self.id).await
    }
    pub async fn state(&self, kind: &str, key: &str) -> Result<Option<Value>> {
        self.t.state(&self.id, kind, key).await
    }
    /// The state's content only (Null when there is none).
    pub async fn state_content(&self, kind: &str, key: &str) -> Value {
        match self.state(kind, key).await {
            Ok(Some(v)) => v["content"].clone(),
            _ => Value::Null,
        }
    }
    pub async fn state_all(&self, kind: &str) -> Result<Vec<Value>> {
        self.t.state_all(&self.id, kind).await
    }
    /// What this device keeps of the chat, oldest first.
    pub async fn events(&self) -> Result<Vec<Event>> {
        self.t.cached_events(&self.id).await
    }
    /// One event (asks the server).
    pub async fn event(&self, id: &EventId) -> Result<Event> {
        self.t.event(&self.id, id).await
    }
    pub async fn send_raw(&self, kind: &str, content: Value) -> Result<EventId> {
        self.t.send(&self.id, kind, content).await
    }
    /// A typed message-format content (text, location, reaction …):
    /// same JSON as `send_raw` with its own kind.
    pub async fn send<C: crate::format::MessageLikeEventContent>(&self, content: C) -> Result<EventId> {
        let kind = content.event_type().to_string();
        self.send_raw(&kind, serde_json::to_value(&content)?).await
    }
    /// A normal message (`m.room.message` content JSON).
    pub async fn send_message(&self, content: Value) -> Result<EventId> {
        self.t.send(&self.id, super::kinds::MESSAGE, content).await
    }
    pub async fn send_state(&self, kind: &str, key: &str, content: Value) -> Result<EventId> {
        self.t.send_state(&self.id, kind, key, content).await
    }
    pub async fn redact(&self, id: &EventId, reason: Option<&str>) -> Result<()> {
        self.t.redact(&self.id, id, reason).await
    }
    pub async fn leave(&self) -> Result<()> {
        self.t.leave(&self.id, None).await
    }
    pub async fn forget(&self) -> Result<()> {
        self.t.forget(&self.id).await
    }
    pub async fn invite_user_by_id(&self, user: &UserId) -> Result<()> {
        self.t.invite(&self.id, user).await
    }
    pub async fn kick_user(&self, user: &UserId, reason: Option<&str>) -> Result<()> {
        self.t.kick(&self.id, user, reason).await
    }
    pub async fn ban_user(&self, user: &UserId, reason: Option<&str>) -> Result<()> {
        self.t.ban(&self.id, user, reason).await
    }
    pub async fn unban_user(&self, user: &UserId) -> Result<()> {
        self.t.unban(&self.id, user).await
    }
    pub async fn set_level(&self, user: &UserId, level: i64) -> Result<()> {
        self.t.set_level(&self.id, user, level).await
    }
    pub async fn set_name(&self, name: &str) -> Result<()> {
        self.t.set_name(&self.id, name).await
    }
    pub async fn set_room_topic(&self, topic: &str) -> Result<()> {
        self.t.set_topic(&self.id, topic).await
    }
    pub async fn inviter(&self) -> Option<UserId> {
        self.t.inviter(&self.id).await
    }
    /// Asks the server for the newest `limit` events, newest first.
    pub async fn latest_from_server(&self, limit: u32) -> Result<Vec<Event>> {
        self.t.latest_from_server(&self.id, limit).await
    }
}

/// This device's own copy of one chat (works offline).
pub struct LocalCopy {
    room: Room,
}

/// What loading older messages found.
pub struct Older {
    pub reached_start: bool,
}

impl LocalCopy {
    /// Everything kept here, oldest first.
    pub async fn events(&self) -> Result<Vec<Event>> {
        self.room.events().await
    }
    pub fn pagination(&self) -> &Self {
        self
    }
    /// Asks the server for up to `n` older messages into this copy.
    pub async fn run_backwards_once(&self, n: u16) -> Result<Older> {
        Ok(Older { reached_start: self.room.t.load_older(&self.room.id, n).await? })
    }
}

impl Room {
    /// The local copy of this chat (the `()` keeps old call sites' shape).
    pub async fn event_cache(&self) -> Result<(LocalCopy, ())> {
        Ok((LocalCopy { room: self.clone() }, ()))
    }
}
