// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Push wake-ups (step 7). The phone gives the server opaque wake bytes for
//! both its mailboxes; when an envelope arrives the server hands them to our
//! push gateway, which sends an empty wake-up. The phone then calls `sync`
//! and builds the notice itself (muted / hidden chats never show one).
//! Apple/Google learn only "this phone got something at this time".
//!
//! Sealed wakes (step 11): with the gateway's public key set
//! (`set_wake_key`), the wake bytes (which hold the Apple/Google push token)
//! are sealed to the gateway separately for each mailbox, padded. The
//! delivery server then stores only ciphertext that differs per mailbox, so
//! its database can't tie a mailbox to a phone's push token, nor link my
//! old and new mailboxes after a rotation. Only the wake opener (ds/src/bin
//! /wake_opener.rs, the gateway's side) can open it.
use super::*;

/// Most bytes of wake I can seal (before padding).
pub const MAX_WAKE_PLAIN: usize = 1024;
const WAKE_PAD: usize = 512;

impl<D: DsApi> Device<D> {
    /// Set (or clear with empty bytes) the wake-up for this phone.
    pub async fn set_wake(&mut self, wake: &[u8]) -> Result<()> {
        if wake.len() > MAX_WAKE_PLAIN {
            return Err(Error::Other("wake too big"));
        }
        self.wake = wake.to_vec();
        self.save()?;
        self.apply_wake(&[0, 1]).await
    }

    /// The push gateway's public key (from the app's build settings). From
    /// now on wake bytes are sealed to it. Empty = send them as they are.
    pub async fn set_wake_key(&mut self, key: &[u8]) -> Result<()> {
        // (libcrux panics on a wrong-size key, so check the size first.)
        if !key.is_empty() && (key.len() != XWING_PUB_LEN || self.provider.crypto().hpke_seal(SEAL, key, WAKE_INFO, &[], b"check").is_err()) {
            return Err(Error::Other("not a gateway key"));
        }
        if self.wake_key == key {
            return Ok(());
        }
        self.wake_key = key.to_vec();
        self.save()?;
        if !self.wake.is_empty() {
            self.apply_wake(&[0, 1]).await?;
        }
        Ok(())
    }

    /// What one mailbox gets: nothing, the bytes, or a fresh sealed copy.
    fn wake_for(&self) -> Result<Vec<u8>> {
        if self.wake.is_empty() || self.wake_key.is_empty() {
            return Ok(self.wake.clone());
        }
        let n = self.wake.len() as u32;
        let mut padded = n.to_be_bytes().to_vec();
        padded.extend_from_slice(&self.wake);
        padded.resize(padded.len().div_ceil(WAKE_PAD) * WAKE_PAD, 0);
        let ct = self.provider.crypto().hpke_seal(SEAL, &self.wake_key, WAKE_INFO, &[], &padded).map_err(mls)?;
        Ok(op_frame(WAKE_MAGIC, ct.kem_output.as_slice(), ct.ciphertext.as_slice()))
    }

    /// A fresh sealed copy of my wake (tests: copies must differ).
    #[cfg(feature = "test-hooks")]
    pub fn sealed_wake_for_test(&self) -> Result<Vec<u8>> {
        self.wake_for()
    }

    /// Give the wake bytes to these mailboxes (see `mailbox`).
    pub(crate) async fn apply_wake(&self, which: &[usize]) -> Result<()> {
        for &i in which {
            let mb = self.mailbox(i);
            // The first-contact mailbox is the one tied to my ID in the
            // phone book: it never carries a push token (Eric 12-03), so
            // no record joins "ID" and "Apple/Google account". Strangers'
            // first letters show when the app next syncs.
            let wake = if i == 0 { vec![] } else { self.wake_for()? };
            let ts = now();
            let sig = mb.auth.sign(&wake_sig_text(&mb.r.qid, &wake, ts)).map_err(mls)?;
            self.ds.set_wake(QueueWake { qid: mb.r.qid.clone(), wake, ts, sig }).await?;
        }
        Ok(())
    }
}
