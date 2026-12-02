// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Metadata hiding (step 11), part 1: mailbox rotation.
//!
//! My private mailbox is where everyone in my chats writes to me. If it never
//! changes, the server can link months of traffic to one phone. `rotate_mailbox`
//! makes a fresh random mailbox, tells every chat (inside MLS, so only
//! members learn it) and keeps reading the old one for a grace period so
//! nothing in flight is lost. The app calls it now and then (e.g. weekly, at a
//! random time).
use super::*;

/// How long an old mailbox is still read after rotation.
pub const OLD_MAILBOX_GRACE_SECS: u64 = 7 * 24 * 3600;

impl<D: DsApi> Device<D> {
    pub async fn rotate_mailbox(&mut self) -> Result<()> {
        let fresh = Self::new_mailbox(&self.ds, &self.provider).await?;
        let old = std::mem::replace(&mut self.private, fresh);
        self.old_private.push((old, now() + OLD_MAILBOX_GRACE_SECS));
        self.save()?;
        if !self.wake.is_empty() {
            self.apply_wake(&[1]).await?;
        }
        let me = self.identity();
        let q = self.private.r.clone();
        for id in self.all_chats() {
            let Some(gh) = unhex(&id) else { continue };
            self.commit(&gh, Op::CommitPending, vec![]).await?;
            if let Some(c) = self.chats.get_mut(&gh) {
                c.roster.insert(me.clone(), q.clone());
            }
            self.send_app(&gh, &AppMsg::Hello { queue: q.clone() }).await?;
        }
        // The recovery backup lists my mailboxes too.
        self.backup_if_needed().await
    }

    /// How many old mailboxes are still being read.
    pub fn old_mailboxes(&self) -> usize {
        self.old_private.len()
    }
}
