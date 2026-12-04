// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! "아이디로 못 찾게" (Eric 2026-12-03: QR / invite link only). When it is
//! on, our server hands out my phones' cards (to start a chat) only to
//! someone who shows my find code. The code comes from my profile key, so
//! everyone who shares a chat with me has it already (they can still add
//! me to a new chat); strangers get it only from my QR code or invite link.
//! The server keeps just its SHA-256, and says "no such person" otherwise.
use super::*;

const FIND_LABEL: &[u8] = b"burumy find v0";

fn known_key(user: &str) -> Vec<u8> {
    format!("find:{user}").into_bytes()
}

impl<D: DsApi> Device<D> {
    fn find_from_key(&self, user: &str, key: &[u8]) -> Option<String> {
        let mut b = FIND_LABEL.to_vec();
        b.push(0);
        b.extend_from_slice(user.as_bytes());
        b.push(0);
        b.extend_from_slice(key);
        self.sha(&b).ok().map(|h| hex(&h[..16]))
    }

    /// My find code (for my QR code and invite link), once I have a
    /// profile key.
    pub fn my_find_code(&self) -> Option<String> {
        self.profile_key_of(&self.user).and_then(|k| self.find_from_key(&self.user, &k))
    }

    /// The find code to show when asking for someone's cards.
    pub(crate) fn find_for(&self, user: &str) -> Option<String> {
        if let Some(code) = self.profile_key_of(user).and_then(|k| self.find_from_key(user, &k)) {
            return Some(code);
        }
        let raw = self.db.get(NS_APP, &known_key(user)).ok().flatten()?;
        String::from_utf8(raw).ok()
    }

    /// A find code that came with someone's QR code or invite link.
    pub fn remember_find(&self, user: &str, code: &str) -> Result<()> {
        if code.is_empty() || code.len() > 64 || !code.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(Error::Other("bad find code"));
        }
        self.db.apply(&[(NS_APP, known_key(user), Some(code.as_bytes().to_vec()))])?;
        Ok(())
    }

    /// Turns "아이디로 못 찾게" on or off on our server. On: people in my
    /// chats get my profile key now (so they keep being able to add me).
    pub async fn set_id_hidden(&mut self, on: bool) -> Result<()> {
        let find_hash = if on {
            self.my_profile_key().await?;
            for id in self.all_chats() {
                let Some(gh) = unhex(&id) else { continue };
                self.share_profile_key(&gh).await?;
            }
            let code = self.my_find_code().ok_or(Error::Other("no profile key"))?;
            Some(self.sha(code.as_bytes())?)
        } else {
            None
        };
        let ts = now();
        let sig = self
            .provider
            .crypto()
            .sign(SignatureScheme::ED25519, &hide_sig_text(&self.user, find_hash.as_deref(), ts), &self.uik.0)
            .map_err(mls)?;
        self.ds.dir_hide(DirHide { user: self.user.clone(), find_hash, ts, sig }).await?;
        Ok(())
    }
}
