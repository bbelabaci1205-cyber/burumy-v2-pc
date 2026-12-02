// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Checking another person ("보안 코드 확인" / 암호화 page): both phones show
//! the same 7 emoji; when both people say they match, each phone marks the
//! other person's keys as trusted. Requests travel inside the encrypted 1:1
//! chat. Nothing here is visible to the server.

use anyhow::Result;
use crate::transport::Transport as _;
use crate::UserId;

use crate::Engine;

/// One of a person's devices with its key fingerprint (advanced view).
#[derive(Clone, Debug)]
pub struct PeerDevice {
    pub device_id: String,
    pub name: String,
    /// ed25519 key, base64 (shown in groups of four).
    pub key: String,
    pub verified: bool,
}

impl Engine {
    /// Where a check stands: "incoming" (asked, not accepted yet),
    /// "waiting" (I asked, the other phone has not accepted), "starting",
    /// "emoji" (compare now), "confirmed" (I said they match; waiting for
    /// the other side), "done", "cancelled" or "gone".
    pub async fn verify_state(&self, other: &UserId, flow_id: &str) -> Result<String> {
        self.t.check_state(other, flow_id).await
    }

    /// "They don't match" or "stop": ends the check on both phones.
    pub async fn cancel_verification(&self, other: &UserId, flow_id: &str) -> Result<()> {
        self.t.cancel_check(other, flow_id).await
    }

    /// A person's devices with their key fingerprints.
    pub async fn peer_devices(&self, other: &UserId) -> Result<Vec<PeerDevice>> {
        Ok(self
            .t
            .peer_devices(other)
            .await?
            .into_iter()
            .map(|d| PeerDevice { device_id: d.id, name: d.name, key: d.key, verified: d.verified })
            .collect())
    }
}

impl Engine {
    /// "메시지 신고": tells our server's operators about a message. Messages
    /// are encrypted, so the words the person chose to report travel with
    /// the report (the sheet says the operator will read them).
    pub async fn report_message(
        &self,
        room_id: &crate::RoomId,
        event_id: &str,
        reason: &str,
        shown: &str,
    ) -> Result<()> {
        let room = self.room_or_err(room_id)?;
        let id = crate::EventId::parse(event_id)?;
        let shown: String = shown.chars().take(2000).collect();
        let text = if shown.is_empty() {
            reason.to_owned()
        } else {
            format!("{reason}\n---\n{shown}")
        };
        self.t.report(room.room_id(), &id, &text).await?;
        Ok(())
    }
}
