// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Hide and delete lists for the three-password lock.
//!
//! - Hide list: once a session is opened with the hide password, these
//!   people/chats disappear from every list (and stay hidden in later
//!   normal sessions) until released inside a hide-password session.
//! - Delete list: a session opened with the delete password erases them
//!   from this device only. 1:1 chats are left at once; groups and
//!   channels are left quietly much later, one at a time, so nobody sees
//!   a burst of "left" notices.
//!
//! The lists live in the encrypted local store (never on the server).
//! Quiet chats are muted on the server so no notification arrives.

use std::collections::BTreeMap;

use anyhow::Result;
use crate::transport::Transport as _;
use crate::{OwnedRoomId, RoomId};
use serde::{Deserialize, Serialize};

use crate::{Engine, lock::Role, to_err};

const KEY: &[u8] = b"burumy.quiet.v1";
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Default, Serialize, Deserialize, Debug)]
pub struct QuietState {
    /// User ids (@..) or chat ids (!..) chosen for hiding.
    pub hide: Vec<String>,
    /// User ids or chat ids chosen for deleting.
    pub delete: Vec<String>,
    /// Hiding is switched on (by a hide-password session).
    pub hide_active: bool,
    /// Chats already erased from this device (never shown again).
    pub erased: Vec<String>,
    /// Groups/channels still to leave: chat id -> time (ms).
    pub leave_at: BTreeMap<String, u64>,
    /// People and chats known when hiding was switched on. While hiding is
    /// on, anyone else (strangers, new invitations) is kept quietly too
    /// and shows only in a hide-password session.
    #[serde(default)]
    pub known: Vec<String>,
    /// Friends (user ids) who deleted a 1:1 chat for both, not yet told.
    #[serde(default)]
    pub erase_notices: Vec<String>,
    /// Single messages chosen for deleting: "chat id event id".
    #[serde(default)]
    pub marked: Vec<String>,
    /// Messages already erased from this device: event ids (never shown).
    #[serde(default)]
    pub gone: Vec<String>,
    /// Single messages chosen for hiding: "chat id event id". Like hidden
    /// chats: out of sight once a hide-password session switched hiding on,
    /// back only when released inside a hide-password session (no extra
    /// password, no toggle, no timer).
    #[serde(default)]
    pub veiled: Vec<String>,
    /// Erased chats whose server side is still to do: (chat id, 1:1, tell
    /// the friend). Written before anything goes out, so a phone killed
    /// halfway never shows them again, and the delete password opens as
    /// fast as the normal one (검수 C7, B2).
    #[serde(default)]
    pub pending: Vec<(String, bool, u8)>,
    /// My own messages chosen for deleting, not yet deleted on the server.
    #[serde(default)]
    pub pending_redact: Vec<String>,
    /// People erased by a delete-password session: out of sight
    /// everywhere, also in groups shared with them, even when there was
    /// no 1:1 chat to erase (검수 G6).
    #[serde(default)]
    pub erased_people: Vec<String>,
    /// What this phone hid or erased still has to reach my other devices
    /// (PC): sent on the next run_due_leaves, never while a password
    /// session is opening (검수 K1).
    #[serde(default)]
    pub share_due: bool,
    /// The newest such news from my phone this device has followed (ms).
    #[serde(default)]
    pub shared_at: u64,
}

/// My-data entry, end-to-end between my own devices only.
const SHARED: &str = "burumy.quiet";

fn mark_key(room_id: &RoomId, event_id: &str) -> String {
    format!("{room_id} {event_id}")
}

/// Whether the friend's phone is asked to erase a 1:1 chat too.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tell {
    No,
    /// Erase there too, without telling the friend (delete password).
    Quietly,
    /// Erase there too and tell the friend.
    Yes,
}

/// Inside a 1:1 chat: "delete this chat on your phone too".
pub const ERASE_TYPE: &str = "im.securemessenger.erase";

fn now_ms() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
    #[cfg(target_arch = "wasm32")]
    {
        js_sys_now()
    }
}

#[cfg(target_arch = "wasm32")]
fn js_sys_now() -> u64 {
    crate::format::now_ms()
}

/// Spread in ms around a centre: centre ± spread.
fn jitter(centre: u64, spread: u64) -> u64 {
    use rand::Rng;
    centre - spread + rand::thread_rng().gen_range(0..=spread * 2)
}

impl Engine {
    pub async fn quiet_state(&self) -> Result<QuietState> {
        let raw = self
            .t
            .local_get(KEY)
            .await
            .map_err(to_err)?;
        Ok(raw
            .and_then(|r| serde_json::from_slice(&r).ok())
            .unwrap_or_default())
    }

    pub(crate) async fn save_quiet(&self, q: &QuietState) -> Result<()> {
        self.t
            .local_set(KEY, serde_json::to_vec(q)?)
            .await
            .map_err(to_err)?;
        Ok(())
    }

    /// Chooses who/what the hide and delete passwords act on.
    /// While hiding is on, only a hide-password session can take anyone
    /// off the hide list (or see it): elsewhere new names are added and
    /// nobody comes back (검수 P2, F4).
    pub async fn set_quiet_lists(&self, hide: Vec<String>, delete: Vec<String>) -> Result<()> {
        let mut q = self.quiet_state().await?;
        if self.hide_locked(&q) {
            for h in hide {
                if !q.hide.contains(&h) {
                    q.hide.push(h);
                }
            }
        } else {
            q.hide = hide;
        }
        q.delete = delete;
        self.save_quiet(&q).await
    }

    /// The lists as settings may show them: while hiding is on, the hide
    /// list is shown only in a hide-password session (empty elsewhere, so
    /// someone looking over my shoulder learns nothing).
    pub async fn quiet_lists_shown(&self) -> Result<(Vec<String>, Vec<String>)> {
        let q = self.quiet_state().await?;
        let hide = if self.hide_locked(&q) { vec![] } else { q.hide.clone() };
        Ok((hide, q.delete))
    }

    /// Hiding is on and this is not a hide-password session.
    fn hide_locked(&self, q: &QuietState) -> bool {
        q.hide_active && self.session_role() != Role::Hide
    }

    /// Marks (or unmarks) one message for the delete password.
    pub async fn mark_for_delete(&self, room_id: &RoomId, event_id: &str, on: bool) -> Result<()> {
        anyhow::ensure!(event_id.starts_with('$'), "not a message id");
        let key = mark_key(room_id, event_id);
        let mut q = self.quiet_state().await?;
        q.marked.retain(|m| *m != key);
        if on {
            q.marked.push(key);
        }
        self.save_quiet(&q).await
    }

    /// Marks (or unmarks) one message for the hide password.
    pub async fn mark_for_hide(&self, room_id: &RoomId, event_id: &str, on: bool) -> Result<()> {
        anyhow::ensure!(event_id.starts_with('$'), "not a message id");
        let key = mark_key(room_id, event_id);
        let mut q = self.quiet_state().await?;
        if !on && self.hide_locked(&q) {
            // Only a hide-password session brings a hidden message back.
            return Ok(());
        }
        q.veiled.retain(|m| *m != key);
        if on {
            q.veiled.push(key);
        }
        self.save_quiet(&q).await
    }

    /// Event ids of this chat's messages marked for the hide password.
    pub async fn hide_marked_messages(&self, room_id: &RoomId) -> Result<Vec<String>> {
        let head = format!("{room_id} ");
        let q = self.quiet_state().await?;
        if self.hide_locked(&q) {
            return Ok(vec![]);
        }
        Ok(q
            .veiled
            .iter()
            .filter_map(|m| m.strip_prefix(&head).map(str::to_owned))
            .collect())
    }

    /// Event ids that must not be shown right now: erased ones, plus the
    /// messages chosen for hiding while hiding is on (outside a
    /// hide-password session).
    pub(crate) fn unseen(&self, q: &QuietState) -> Vec<String> {
        let mut out = q.gone.clone();
        if q.hide_active && self.session_role() != Role::Hide {
            out.extend(q.veiled.iter().filter_map(|k| k.split_once(' ').map(|(_, e)| e.to_owned())));
        }
        out
    }

    /// Takes out what must not be shown right now: erased and hidden
    /// messages, and in shared groups whatever a hidden (or deleted)
    /// person wrote, replies and mentions included (검수 F2, G6, F5, I4).
    pub(crate) fn drop_unshown(&self, q: &QuietState, msgs: &mut Vec<crate::Message>) {
        let unseen = self.unseen(q);
        let quiet_people = (q.hide_active && self.session_role() != Role::Hide && !q.hide.is_empty())
            || !q.erased_people.is_empty()
            || (!q.delete.is_empty() && !q.erased.is_empty());
        if unseen.is_empty() && !quiet_people {
            return;
        }
        msgs.retain(|m| !unseen.contains(&m.event_id) && (m.mine || !self.is_quiet_user(&m.sender, q)));
    }

    /// Event ids of this chat's messages marked for the delete password.
    pub async fn marked_messages(&self, room_id: &RoomId) -> Result<Vec<String>> {
        let head = format!("{room_id} ");
        Ok(self
            .quiet_state()
            .await?
            .marked
            .iter()
            .filter_map(|m| m.strip_prefix(&head).map(str::to_owned))
            .collect())
    }

    /// Delete password: marked messages go. Mine are deleted for everyone;
    /// other people's vanish from this device.
    async fn erase_marked(&self, q: &mut QuietState) {
        for key in std::mem::take(&mut q.marked) {
            let Some((_, eid)) = key.split_once(' ') else {
                continue;
            };
            if !q.gone.iter().any(|g| g == eid) {
                q.gone.push(eid.to_owned());
            }
            q.pending_redact.push(key);
        }
    }

    /// The server side of erasing (deleting my marked messages, telling
    /// the friend, leaving 1:1 chats), after the phone already forgot them.
    /// Each step is saved, so a stop halfway goes on next time.
    async fn finish_erases(&self, q: &mut QuietState) -> Result<()> {
        let me = self.t.user_id().map(|u| u.to_owned());
        while let Some(key) = q.pending_redact.first().cloned() {
            if let Some((rid, eid)) = key.split_once(' ')
                && let (Ok(room_id), Ok(event_id)) = (RoomId::parse(rid), crate::EventId::parse(eid))
                && let Some(room) = self.room(&room_id)
            {
                let mine = match room.event(&event_id).await {
                    Ok(ev) => Some(&ev.sender) == me.as_ref(),
                    Err(_) => false,
                };
                if mine {
                    let _ = room.redact(&event_id, None).await;
                }
            }
            q.pending_redact.remove(0);
            self.save_quiet(q).await?;
        }
        let backup_version = if q.pending.is_empty() { None } else { self.backup_version().await };
        while let Some((rid, direct, tell)) = q.pending.first().cloned() {
            let tell = match tell {
                1 => Tell::Yes,
                2 => Tell::Quietly,
                _ => Tell::No,
            };
            if let Ok(room_id) = RoomId::parse(&rid) {
                if direct && tell != Tell::No {
                    if let Some(r) = self.room(&room_id) {
                        // Only inside the encrypted chat.
                        if r.is_encrypted().await.unwrap_or(false) {
                            let _ = r
                                .send_raw(ERASE_TYPE, serde_json::json!({ "scope": "chat", "quiet": tell == Tell::Quietly }))
                                .await;
                        }
                    }
                }
                let _ = self.mute(&room_id, true).await;
                // Keys for this chat in the server key backup.
                if let Some(v) = &backup_version {
                    let _ = self.t.drop_room_backup(&room_id, v).await;
                }
                if direct && let Some(r) = self.room(&room_id) {
                    let _ = r.leave().await;
                    let _ = r.forget().await;
                }
            }
            q.pending.remove(0);
            self.save_quiet(q).await?;
        }
        Ok(())
    }

    pub fn session_role(&self) -> Role {
        self.role.lock().map(|r| *r).unwrap_or(Role::Normal)
    }

    /// Called right after the app lock opens, with the password's role.
    pub async fn start_session(&self, role: Role) -> Result<()> {
        if let Ok(mut r) = self.role.lock() {
            *r = role;
        }
        let mut q = self.quiet_state().await?;
        match role {
            Role::Normal => {}
            Role::Hide => {
                if !q.hide_active {
                    q.hide_active = true;
                    q.known = self.known_now().await;
                    q.share_due = true;
                    self.save_quiet(&q).await?;
                }
                for room in self.rooms_for(&q.hide).await {
                    let _ = self.mute(&room, true).await;
                }
            }
            Role::Delete => self.erase(&mut q).await?,
            // The app erases the chosen accounts itself; this one opens as usual.
            Role::Account => {}
        }
        Ok(())
    }

    /// The hide password was set again with only the normal password
    /// (outside a hide session): whatever was hidden is erased from this
    /// phone, quietly, so the new password opens nothing that was hidden
    /// (검수 A4). Nothing to do when hiding was never switched on (the
    /// lists are then still open to the normal password anyway).
    pub async fn reset_hidden(&self) -> Result<()> {
        if self.session_role() == Role::Hide {
            return Ok(());
        }
        let mut q = self.quiet_state().await?;
        if !q.hide_active {
            return Ok(());
        }
        for key in std::mem::take(&mut q.veiled) {
            if let Some((_, e)) = key.split_once(' ')
                && !q.gone.contains(&e.to_owned())
            {
                q.gone.push(e.to_owned());
            }
        }
        let rooms = self.rooms_for(&q.hide).await;
        for p in q.hide.iter().filter(|d| d.starts_with('@')) {
            if !q.erased_people.contains(p) {
                q.erased_people.push(p.clone());
            }
        }
        q.hide.clear();
        q.hide_active = false;
        q.known.clear();
        q.share_due = true;
        self.forget_rooms(&mut q, rooms, Tell::No).await?;
        let _ = self.finish_erases(&mut q).await;
        Ok(())
    }

    /// Shows hidden people again. Only inside a hide-password session.
    pub async fn release_hidden(&self) -> Result<()> {
        anyhow::ensure!(self.session_role() == Role::Hide, "only in a hide session");
        let mut q = self.quiet_state().await?;
        q.hide_active = false;
        q.known.clear();
        q.share_due = true;
        self.save_quiet(&q).await?;
        let rooms = self.rooms_for(&q.hide).await;
        let _ = self.notified_up_to_now(&rooms).await;
        for room in rooms {
            let _ = self.mute(&room, false).await;
        }
        Ok(())
    }

    /// Joined chats and their 1:1 partners right now.
    pub(crate) async fn known_now(&self) -> Vec<String> {
        let mut out = Vec::new();
        for room in self.joined_rooms() {
            out.push(room.room_id().to_string());
            if room.is_direct().await.unwrap_or(false) {
                out.extend(
                    room.direct_targets()
                        .iter()
                        .map(|u| u.to_string()),
                );
            }
        }
        out
    }

    /// Chats that the user ids / chat ids point to (1:1 chats for people).
    pub(crate) async fn rooms_for(&self, ids: &[String]) -> Vec<OwnedRoomId> {
        let mut out = Vec::new();
        for room in self.joined_rooms().into_iter().chain(
            self.invited_rooms().into_iter().filter_map(|id| self.room(&id)),
        ) {
            let rid = room.room_id().to_string();
            let partner = if room.is_direct().await.unwrap_or(false) {
                room.direct_targets()
                    .iter()
                    .map(|u| u.to_string())
                    .collect::<Vec<_>>()
            } else {
                vec![]
            };
            if ids.iter().any(|i| *i == rid || partner.contains(i)) {
                out.push(room.room_id().to_owned());
            }
        }
        out
    }

    async fn mute(&self, room: &RoomId, on: bool) -> Result<()> {
        self.t.set_room_muted(room, on).await?;
        Ok(())
    }

    /// True when this chat (or its 1:1 partner) must not be shown now.
    /// The chat (or its 1:1 partner) is on the hide or delete list, in
    /// any session: no read ticks or typing go to them, so they cannot
    /// tell when the chat is looked at (검수 I8).
    pub(crate) async fn on_quiet_lists(&self, room_id: &RoomId) -> bool {
        let Ok(q) = self.quiet_state().await else {
            return false;
        };
        if q.hide.is_empty() && q.delete.is_empty() {
            return false;
        }
        let rid = room_id.to_string();
        let listed = |x: &String| q.hide.contains(x) || q.delete.contains(x);
        if listed(&rid) {
            return true;
        }
        let Some(room) = self.room(room_id) else {
            return false;
        };
        room.direct_targets().iter().any(|u| listed(&u.to_string()))
    }

    pub(crate) async fn is_quiet(&self, room_id: &RoomId, q: &QuietState) -> bool {
        let rid = room_id.to_string();
        if q.erased.contains(&rid) {
            return true;
        }
        if !q.hide_active || self.session_role() == Role::Hide {
            return false;
        }
        if q.hide.contains(&rid) {
            return true;
        }
        let Some(room) = self.room(room_id) else {
            return false;
        };
        let partners: Vec<String> = room
            .direct_targets()
            .iter()
            .map(|u| u.to_string())
            .collect();
        if partners.iter().any(|u| q.hide.contains(u)) {
            return true;
        }
        // Strangers: a chat that is new since hiding started, with nobody known.
        !q.known.is_empty()
            && !q.known.contains(&rid)
            && !partners.iter().any(|u| q.known.contains(u))
    }

    pub(crate) fn is_quiet_user(&self, user_id: &str, q: &QuietState) -> bool {
        (q.hide_active && self.session_role() != Role::Hide && q.hide.contains(&user_id.to_owned()))
            || q.erased_people.iter().any(|p| p == user_id)
            || q.delete.contains(&user_id.to_owned()) && !q.erased.is_empty()
    }

    /// An invitation from someone unknown while hiding is on: kept waiting
    /// quietly (shown in a hide-password session).
    pub(crate) fn is_stranger(&self, user_id: &str, q: &QuietState) -> bool {
        q.hide_active
            && self.session_role() != Role::Hide
            && !q.known.is_empty()
            && !q.known.contains(&user_id.to_owned())
    }

    /// Erases the delete list from this device.
    /// A new phone of mine came in with the delete password: the same
    /// erasing as the delete password on this phone.
    pub(crate) async fn erase_chosen(&self, q: &mut QuietState) -> Result<()> {
        self.erase(q).await
    }

    async fn erase(&self, q: &mut QuietState) -> Result<()> {
        self.erase_marked(q).await;
        let rooms = self.rooms_for(&q.delete).await;
        for p in q.delete.iter().filter(|d| d.starts_with('@')) {
            if !q.erased_people.contains(p) {
                q.erased_people.push(p.clone());
            }
        }
        // 1:1 chats go on both sides, but quietly (the friend is not told).
        // Only the phone's side now: the delete password must open as fast
        // as the normal one; the server side follows (run_due_leaves).
        self.forget_rooms(q, rooms, Tell::Quietly).await
    }

    /// Erases chats from this device. 1:1 chats are left at once and, when
    /// `tell` is on, the friend's phone is asked to erase its copy too.
    /// Groups/channels are left later, quietly: first ~14 days (±2) from
    /// now, then ~2 days (±6 hours) apart, after any already planned.
    async fn erase_rooms(
        &self,
        q: &mut QuietState,
        rooms: Vec<OwnedRoomId>,
        tell: Tell,
    ) -> Result<()> {
        self.forget_rooms(q, rooms, tell).await?;
        self.finish_erases(q).await
    }

    /// The phone's side of erasing only (no network): marked erased, saved,
    /// local copies gone. `finish_erases` does the rest.
    async fn forget_rooms(&self, q: &mut QuietState, rooms: Vec<OwnedRoomId>, tell: Tell) -> Result<()> {
        let mut next = q
            .leave_at
            .values()
            .max()
            .map(|t| t + jitter(2 * DAY_MS, DAY_MS / 4))
            .unwrap_or(0)
            .max(now_ms() + jitter(14 * DAY_MS, 2 * DAY_MS));
        let mut fresh = vec![];
        for room_id in rooms {
            let rid = room_id.to_string();
            if q.erased.contains(&rid) {
                continue;
            }
            let direct = match self.room(&room_id) {
                Some(r) => r.is_direct().await.unwrap_or(false),
                None => false,
            };
            if !direct {
                q.leave_at.insert(rid.clone(), next);
                next += jitter(2 * DAY_MS, DAY_MS / 4);
            }
            let t = match tell {
                Tell::Yes => 1,
                Tell::Quietly => 2,
                Tell::No => 0,
            };
            q.pending.push((rid.clone(), direct, t));
            q.erased.push(rid);
            q.share_due = true;
            fresh.push(room_id);
        }
        // First on disk: from here on these chats never show again.
        self.save_quiet(q).await?;
        for room_id in fresh {
            let _ = self.t.clear_local_room(&room_id).await;
        }
        Ok(())
    }

    /// Too many wrong app-lock tries: erases every chat on this phone (1:1
    /// chats on both sides), the same way the delete password does:
    /// quietly, no notice to friends (Eric 2026-12-02, 검수 E5).
    pub async fn erase_everything(&self) -> Result<()> {
        let mut q = self.quiet_state().await?;
        let rooms: Vec<OwnedRoomId> = self
            .t
            .rooms(crate::transport::Membership::Joined)
            .into_iter()
            .chain(self.invited_rooms())
            .collect();
        self.erase_rooms(&mut q, rooms, Tell::Quietly).await
    }

    /// Deletes a 1:1 chat for both people.
    pub async fn delete_for_both(&self, room_id: &RoomId) -> Result<()> {
        let room = self.room_or_err(room_id)?;
        anyhow::ensure!(room.is_direct().await.unwrap_or(false), "1:1 chats only");
        let mut q = self.quiet_state().await?;
        self.erase_rooms(&mut q, vec![room_id.to_owned()], Tell::Yes)
            .await
    }

    /// The friend deleted our 1:1 chat for both: erase my copy too (only
    /// for requests that came end-to-end encrypted from the other person).
    pub(crate) async fn on_erase_requests(
        &self,
        rooms: &std::collections::BTreeMap<RoomId, Vec<crate::transport::Event>>,
    ) {
        let Some(me) = self.t.user_id().map(|u| u.to_string()) else {
            return;
        };
        let mut asked = vec![];
        for (room_id, evs) in rooms {
            for ev in evs {
                if !ev.encrypted {
                    continue;
                }
                let v = &ev.json;
                if v["type"].as_str() == Some(ERASE_TYPE)
                    && v["sender"].as_str().is_some_and(|s| s != me)
                {
                    let quiet = v["content"]["quiet"].as_bool() == Some(true);
                    asked.push((
                        room_id.clone(),
                        v["sender"].as_str().unwrap_or_default().to_owned(),
                        quiet,
                    ));
                    break;
                }
            }
        }
        if asked.is_empty() {
            return;
        }
        let Ok(mut q) = self.quiet_state().await else {
            return;
        };
        let mut direct = vec![];
        for (r, who, quiet) in asked {
            match self.room(&r) {
                Some(room) if room.is_direct().await.unwrap_or(false) => {}
                _ => continue,
            }
            if !quiet {
                q.erase_notices.push(who);
            }
            direct.push(r);
        }
        let _ = self.erase_rooms(&mut q, direct, Tell::No).await;
    }

    /// User ids of friends who deleted a 1:1 chat for both (shown once).
    pub async fn take_erase_notices(&self) -> Result<Vec<String>> {
        let mut q = self.quiet_state().await?;
        let out = std::mem::take(&mut q.erase_notices);
        if !out.is_empty() {
            self.save_quiet(&q).await?;
        }
        Ok(out)
    }

    async fn backup_version(&self) -> Option<String> {
        self.t.key_backup_id().await
    }

    /// Leaves at most one erased group whose time has come. Call on start
    /// and now and then. Returns the chat left, if any.
    pub async fn run_due_leaves(&self) -> Result<Option<String>> {
        let mut q = self.quiet_state().await?;
        // Erasing that a stop (or the delete password) left half done.
        self.finish_erases(&mut q).await?;
        if q.share_due && self.share_quiet(&q).await {
            q.share_due = false;
            self.save_quiet(&q).await?;
        }
        let now = now_ms();
        let Some((rid, _)) = q
            .leave_at
            .iter()
            .find(|(_, t)| **t <= now)
            .map(|(a, b)| (a.clone(), *b))
        else {
            return Ok(None);
        };
        let room_id = RoomId::parse(&rid)?;
        let room = self.room_or_err(&room_id)?;
        room.leave().await.map_err(to_err)?;
        let _ = room.forget().await;
        q.leave_at.remove(&rid);
        self.save_quiet(&q).await?;
        Ok(Some(rid))
    }

    /// Tells my other devices (PC) what is hidden and erased now, so they
    /// show the same. Only where my-data is end-to-end between my own
    /// devices (the new engine); never to a server that could read it.
    async fn share_quiet(&self, q: &QuietState) -> bool {
        if !self.t.my_data_private() {
            return true;
        }
        let v = serde_json::json!({
            "by": self.t.device_id().map(|d| d.to_string()),
            "at": now_ms(),
            "hide_on": q.hide_active,
            "hide": if q.hide_active { q.hide.clone() } else { vec![] },
            "erased": q.erased,
            "people": q.erased_people,
            "gone": q.gone,
        });
        self.t.set_my_data(SHARED, v).await.is_ok()
    }

    /// Chats a device linked right now must not get (검수 K3).
    pub(crate) async fn link_skip(&self) -> Vec<OwnedRoomId> {
        let Ok(q) = self.quiet_state().await else {
            return vec![];
        };
        let mut out: Vec<OwnedRoomId> = q.erased.iter().filter_map(|r| RoomId::parse(r).ok()).collect();
        if q.hide_active && self.session_role() != Role::Hide {
            out.extend(self.rooms_for(&q.hide).await);
        }
        out
    }

    /// On my other devices: follow what my phone hid or erased (검수 K1).
    /// Erased chats only go from this device's store; the phone does the
    /// leaving.
    pub(crate) async fn follow_quiet(&self) {
        if !self.t.my_data_private() {
            return;
        }
        let Ok(Some(v)) = self.t.my_data(SHARED).await else {
            return;
        };
        let me = self.t.device_id().map(|d| d.to_string());
        if v["by"].as_str().is_some_and(|b| Some(b) == me.as_deref()) {
            return;
        }
        let Ok(mut q) = self.quiet_state().await else {
            return;
        };
        let at = v["at"].as_u64().unwrap_or(0);
        if at <= q.shared_at {
            return;
        }
        let list = |k: &str| -> Vec<String> {
            v[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect()).unwrap_or_default()
        };
        q.shared_at = at;
        let hide_on = v["hide_on"].as_bool().unwrap_or(false);
        if hide_on && !q.hide_active {
            q.known = self.known_now().await;
        }
        if !hide_on {
            q.known.clear();
        }
        q.hide_active = hide_on;
        if hide_on {
            q.hide = list("hide");
        }
        let mut fresh = vec![];
        for rid in list("erased") {
            if !q.erased.contains(&rid) {
                q.erased.push(rid.clone());
                fresh.push(rid);
            }
        }
        for (k, dst) in [("people", &mut q.erased_people), ("gone", &mut q.gone)] {
            for x in list(k) {
                if !dst.contains(&x) {
                    dst.push(x);
                }
            }
        }
        if self.save_quiet(&q).await.is_err() {
            return;
        }
        for rid in fresh {
            if let Ok(r) = RoomId::parse(&rid) {
                let _ = self.t.clear_local_room(&r).await;
            }
        }
    }

    /// Test builds only: bring every planned leave forward to now.
    pub async fn leave_now_for_test(&self) -> Result<()> {
        let mut q = self.quiet_state().await?;
        for t in q.leave_at.values_mut() {
            *t = 0;
        }
        self.save_quiet(&q).await
    }
}
