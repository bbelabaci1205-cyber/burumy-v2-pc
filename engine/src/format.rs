// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Message data format: the JSON shapes inside each message (text, photo,
//! voice, location, reply, edit, reaction …).
//!
//! These shapes came from Matrix and every stored message already uses
//! them, so they stay with any transport. They are read and written with
//! the `ruma` serde types (Apache-2.0): plain data, no network. The network
//! lives in [`crate::transport`]; only `transport/matrix` talks to Matrix.
//!
//! Engine code uses these through `crate::format::…`, never `ruma::`
//! directly (scripts/check_transport.sh checks it).

pub use ruma::events::{
    self, AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent,
    room::message::{MessageType, RoomMessageEventContent},
};
pub use ruma::events::MessageLikeEventContent;
pub use ruma::serde::Raw;
pub use ruma::UInt;

use crate::transport::{EventId, RoomId, UserId};

/// Our ids as the format's own id types (for building replies, edits …).
pub fn event_id(e: &EventId) -> anyhow::Result<ruma::OwnedEventId> {
    ruma::EventId::parse(e.as_str()).map_err(|e| anyhow::anyhow!("{e}"))
}
pub fn user_id(u: &UserId) -> anyhow::Result<ruma::OwnedUserId> {
    ruma::UserId::parse(u.as_str()).map_err(|e| anyhow::anyhow!("{e}"))
}
pub fn room_id(r: &RoomId) -> anyhow::Result<ruma::OwnedRoomId> {
    ruma::RoomId::parse(r.as_str()).map_err(|e| anyhow::anyhow!("{e}"))
}
/// Format-level ids (inside message content) back to ours.
pub use ruma::{OwnedEventId as FmtEventId, OwnedUserId as FmtUserId};
/// Milliseconds since 1970 right now, as the format writes it.
pub fn now_ms() -> u64 {
    ruma::MilliSecondsSinceUnixEpoch::now().get().into()
}

/// The id rules every Burumy id has always followed ('!' room, '@' user,
/// '$' event).
pub(crate) fn check_id(first: char, s: &str) -> Result<(), String> {
    let r = match first {
        '!' => ruma::RoomId::parse(s).map(|_| ()),
        '@' => ruma::UserId::parse(s).map(|_| ()),
        '$' => ruma::EventId::parse(s).map(|_| ()),
        _ => return Err("unknown id kind".into()),
    };
    r.map_err(|e| e.to_string())
}
