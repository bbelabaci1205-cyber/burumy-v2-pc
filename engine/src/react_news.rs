// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! 반응 알림 (v1, gap sweep 2026-12-03): someone put a reaction on my
//! message. Seen while syncing, kept only in memory until the app takes it
//! (a short line at the top: "지우: ❤️ 내 메시지에"). Old reactions that
//! arrive when catching up, my own, and ones on others' messages give none.
use crate::transport::{Event, EventId, RoomId};
use crate::Engine;
use crate::transport::Transport as _;

/// Most news kept waiting for the app.
const MAX_WAITING: usize = 50;
/// Older than this when it arrives: catching up, no news.
const FRESH_MS: u64 = 10 * 60 * 1000;

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct ReactionNews {
    pub room_id: String,
    pub user_id: String,
    pub key: String,
    /// My message they reacted to.
    pub event_id: String,
    pub ts: u64,
}

impl Engine {
    pub(crate) async fn on_reactions(&self, rooms: &std::collections::BTreeMap<RoomId, Vec<Event>>) {
        let Some(me) = self.t.user_id() else { return };
        let now = crate::format::now_ms();
        let mut got = vec![];
        for (room, evs) in rooms {
            for ev in evs {
                if ev.kind != "m.reaction" || ev.redacted || ev.sender == me || ev.ts + FRESH_MS < now {
                    continue;
                }
                let rel = &ev.content["m.relates_to"];
                let (Some(key), Some(target)) = (rel["key"].as_str(), rel["event_id"].as_str()) else { continue };
                if key.is_empty() || key.chars().count() > 16 {
                    continue;
                }
                let Ok(mine) = self.t.event(room, &EventId::from_trusted(target)).await else { continue };
                if mine.sender != me {
                    continue;
                }
                got.push(ReactionNews { room_id: room.to_string(), user_id: ev.sender.to_string(), key: key.to_string(), event_id: target.to_string(), ts: ev.ts });
            }
        }
        if got.is_empty() {
            return;
        }
        let mut w = self.reaction_news.lock().unwrap();
        w.extend(got);
        let n = w.len();
        if n > MAX_WAITING {
            w.drain(..n - MAX_WAITING);
        }
    }

    /// Reactions to my messages since the last call (oldest first).
    pub fn take_reaction_news(&self) -> Vec<ReactionNews> {
        std::mem::take(&mut *self.reaction_news.lock().unwrap())
    }

    /// [Self::take_reaction_news] as JSON (app bridge).
    pub fn take_reaction_news_json(&self) -> String {
        serde_json::to_string(&self.take_reaction_news()).unwrap_or_else(|_| "[]".into())
    }
}
