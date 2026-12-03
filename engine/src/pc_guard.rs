// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! "PC에서 숨기기" per chat, and the phone's buttons for my PCs ("PC 지금
//! 잠그기", "PC 연결 끊기"). The work is in the MLS engine (core pcguard.rs);
//! here the app gets the switches and the orders.
use super::*;

impl Engine {
    /// Chats kept off my PCs.
    pub async fn pc_hidden(&self) -> Result<Vec<OwnedRoomId>> {
        self.t.pc_hidden().await
    }

    /// Keep a chat off my PCs (phones only). On: my PCs are taken out of
    /// it and wipe their copy; off: they come back in (new messages only).
    pub async fn set_pc_hidden(&self, room: &RoomId, on: bool) -> Result<()> {
        self.t.set_pc_hidden(&room.to_owned(), on).await
    }

    /// Lock every PC of mine now (an online PC within seconds, one that is
    /// off as soon as it connects).
    pub async fn lock_my_pcs(&self) -> Result<()> {
        self.t.lock_my_pcs().await
    }

    /// My PCs (device ids), to show the buttons only when there is one.
    pub async fn my_pcs(&self) -> Result<Vec<String>> {
        self.t.my_pcs().await
    }

    /// The phone's orders since the last call: (lock now, unlinked). The
    /// app locks, or signs out and wipes.
    pub fn take_pc_orders(&self) -> (bool, bool) {
        self.pc_orders
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default()
    }

    pub(crate) async fn on_pc_orders(&self, lock: bool, unlinked: bool) {
        if !lock && !unlinked {
            return;
        }
        if let Ok(mut g) = self.pc_orders.lock() {
            g.0 |= lock;
            g.1 |= unlinked;
        }
        if unlinked {
            // Nothing stays on a device my phone took out.
            let _ = self.t.logout().await;
        }
    }
}
