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
        // Every chat learns the new mailbox (inside MLS). Chats still
        // waiting for my yes are left out (that would say "yes").
        self.rotate_todo = self.all_chats().into_iter().filter(|c| !self.invites.iter().any(|(i, _, _)| i == c)).collect();
        self.save()?;
        if !self.wake.is_empty() {
            self.apply_wake(&[1]).await?;
        }
        self.rotate_step().await
    }

    /// Tell the chats still on the list where to write now. A chat that
    /// fails (offline, a change race) stays on the list for the next sync,
    /// and the old mailboxes are read until the list is empty.
    pub(crate) async fn rotate_step(&mut self) -> Result<()> {
        let me = self.identity();
        let q = self.private.r.clone();
        while let Some(id) = self.rotate_todo.first().cloned() {
            let Some(gh) = unhex(&id).filter(|g| self.chats.contains_key(g)) else {
                self.rotate_todo.remove(0);
                continue;
            };
            self.commit(&gh, Op::CommitPending, vec![]).await?;
            if let Some(c) = self.chats.get_mut(&gh) {
                c.roster.insert(me.clone(), q.clone());
            }
            self.send_app(&gh, &AppMsg::Hello { queue: q.clone() }).await?;
            self.rotate_todo.remove(0);
            self.save()?;
        }
        // Old mailboxes stay readable a full grace period after the last
        // chat was told.
        let until = now() + OLD_MAILBOX_GRACE_SECS;
        if let Some((_, u)) = self.old_private.last_mut()
            && *u < until
        {
            *u = until;
        }
        // The recovery backup lists my mailboxes too.
        self.backup_if_needed().await
    }

    /// Change my mailbox by myself every few days (12-03: the app never
    /// called `rotate_mailbox`). `days` = 0 turns it off. The time of each
    /// change is random within [days, 2 x days], so changes of different
    /// people don't line up.
    pub fn set_auto_rotate(&mut self, days: u64) {
        self.rotate_days = days;
    }

    /// Called on each sync: carry on a change, or start one when due.
    pub(crate) async fn rotate_if_due(&mut self) -> Result<()> {
        if !self.rotate_todo.is_empty() {
            return self.rotate_step().await;
        }
        if self.rotate_days == 0 {
            return Ok(());
        }
        let t = now();
        let span = self.rotate_days * 24 * 3600;
        let r = u64::from_be_bytes(self.provider.rand().random_array::<8>().map_err(mls)?) % span.max(1);
        if self.next_rotate == 0 {
            self.next_rotate = t + span + r;
            return self.save();
        }
        if t < self.next_rotate {
            return Ok(());
        }
        self.next_rotate = t + span + r;
        self.rotate_mailbox().await
    }

    /// Delete my account for good (12-03): leave every chat (others see me
    /// go), take my recovery backup and log-in copies off the server, close
    /// my mailboxes, then the server forgets my ID, phones, cards and
    /// profile. This phone must be thrown away after (its data stays only
    /// until the app deletes it).
    pub async fn delete_account(&mut self) -> Result<()> {
        for id in self.all_chats() {
            let _ = self.leave(&id).await;
        }
        if !self.flush().await {
            return Err(Error::Other("offline: try again when online"));
        }
        if let Some(rk) = self.recovery.take() {
            let slot = self.provider.crypto().hmac(HashType::Sha2_256, &rk, b"burumy backup slot v0").map_err(mls)?.as_slice().to_vec();
            let token = self.provider.crypto().hmac(HashType::Sha2_256, &rk, b"burumy backup put v0").map_err(mls)?.as_slice().to_vec();
            match self.ds.backup_delete(BackupDelete { slot, token }).await {
                Ok(()) | Err(DsErr { code: 404, .. }) => {}
                Err(e) => return Err(e.into()),
            }
        }
        self.login_keys.clear();
        self.save()?;
        let ts = now();
        let sig = self
            .provider
            .crypto()
            .sign(SignatureScheme::ED25519, &account_delete_sig_text(&self.user, ts), &self.uik.0)
            .map_err(mls)?;
        self.ds.account_delete(AccountDelete { user: self.user.clone(), ts, sig }).await?;
        // My private mailboxes (the server can't tie them to me, but they
        // needn't wait for the 30-day clean-up).
        let mut boxes = vec![self.private.r.qid.clone()];
        boxes.extend(self.old_private.iter().map(|(m, _)| m.r.qid.clone()));
        for i in 0..boxes.len() {
            let _ = self.close_mailbox(i + 1).await;
        }
        Ok(())
    }

    /// Close my mailbox number `which` (1 = private, 2.. = old) on the server.
    pub(crate) async fn close_mailbox(&self, which: usize) -> Result<()> {
        let mb = self.mailbox(which);
        let ts = now();
        let sig = mb.auth.sign(&queue_delete_sig_text(&mb.r.qid, ts)).map_err(mls)?;
        match self.ds.queue_delete(QueueDelete { qid: mb.r.qid.clone(), ts, sig }).await {
            Ok(()) | Err(DsErr { code: 404, .. }) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    /// How many old mailboxes are still being read.
    pub fn old_mailboxes(&self) -> usize {
        self.old_private.len()
    }
}
