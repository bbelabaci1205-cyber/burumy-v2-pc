// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Log-in with ID and password on a new device (new engine; Eric
//! 2026-12-02). The sealing is in burumy_mls::login; here the engine keeps
//! it in step with the three-password lock:
//!
//! - each password gives on a new device what it gives on this phone:
//!   normal = without the hidden chats once hiding is on, hide = with
//!   them, delete = without the chats it erases (and it erases them here);
//! - chats erased from this phone never go to a new device;
//! - a new phone that came in shows a warning on my other phones.
use crate::quiet::QuietState;
use crate::transport::Transport as _;
use crate::{Engine, OwnedRoomId};
use anyhow::Result;

impl Engine {
    /// Keep (Some) or drop (None) the sealed log-in copy for one kind of
    /// password: 0 normal (the log-in password), 1 hide, 2 delete. The
    /// hide and delete passwords are the lock's own (set them here too).
    pub async fn set_login_password(&self, kind: u8, password: Option<&str>) -> Result<()> {
        if let Some(p) = password
            && !crate::lock::password_ok(p)
        {
            anyhow::bail!("password rule");
        }
        self.t.set_login_password(kind, password).await?;
        self.login_skips().await;
        Ok(())
    }

    /// Is this my log-in password? None when this device can't tell
    /// (password log-in not kept up from here).
    pub async fn login_password_is(&self, password: &str) -> Option<bool> {
        self.t.login_password_is(password).await
    }

    /// New phones of mine that came in with my ID and password since the
    /// last call (the app shows a warning).
    pub fn take_new_phones(&self) -> Vec<String> {
        self.new_phones.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default()
    }

    pub(crate) async fn on_phones_joined(&self, list: &[(String, u8)]) {
        if list.is_empty() {
            return;
        }
        if let Ok(mut v) = self.new_phones.lock() {
            v.extend(list.iter().map(|(d, _)| d.clone()));
        }
        let Ok(mut q) = self.quiet_state().await else {
            return;
        };
        for (_, kind) in list {
            match kind {
                // As if the hide password opened this phone: hiding goes on.
                1 => {
                    if !q.hide_active {
                        q.hide_active = true;
                        q.known = self.known_now().await;
                        q.share_due = true;
                        let _ = self.save_quiet(&q).await;
                    }
                }
                // As if the delete password opened it: the chosen chats go.
                2 => {
                    let _ = self.erase_chosen(&mut q).await;
                }
                _ => {}
            }
        }
        self.login_skips().await;
    }

    /// What each kind of password must not give a new device, from the
    /// hide and delete lists (kept up on every sync; put up only when it
    /// changed).
    pub(crate) async fn login_skips(&self) {
        let Ok(q) = self.quiet_state().await else {
            return;
        };
        let (normal, hide, delete) = self.login_skip_lists(&q).await;
        for (kind, skip) in [(0u8, normal), (1, hide), (2, delete)] {
            let _ = self.t.set_login_skip(kind, &skip).await;
        }
    }

    async fn login_skip_lists(&self, q: &QuietState) -> (Vec<OwnedRoomId>, Vec<OwnedRoomId>, Vec<OwnedRoomId>) {
        let erased: Vec<OwnedRoomId> = q.erased.iter().filter_map(|r| crate::RoomId::parse(r).ok()).collect();
        let hidden = if q.hide_active { self.rooms_for(&q.hide).await } else { vec![] };
        let chosen = self.rooms_for(&q.delete).await;
        let mut normal = erased.clone();
        normal.extend(hidden.iter().cloned());
        let hide = erased.clone();
        let mut delete = normal.clone();
        delete.extend(chosen);
        (normal, hide, delete)
    }
}
