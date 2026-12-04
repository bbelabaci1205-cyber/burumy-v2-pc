// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Encrypted profiles (step 8): name, photo, bio.
//!
//! Each person has a random profile key (the same on all their phones, kept
//! in the hidden "my phones" chat). The profile is sealed with it
//! (ChaCha20-Poly1305, padded to 1 KB steps) and stored on the server under
//! the user id, written only with the person's identity key. The key goes to
//! every chat the person is in as room state `burumy.profile_key` (state key
//! = the user), so only people who share a chat with them can read it. The
//! server sees: a user id has some sealed blob of some size (to 1 KB).
use openmls_traits::types::AeadType;

use super::*;

pub(crate) const PROFILE_KEY: &str = "burumy.profile_key";
const MY_PROFILE_KEY: &str = "burumy.profile_key";
const PAD_PROFILE: usize = 1024;

fn profile_aad(user: &str) -> Vec<u8> {
    let mut v = b"burumy profile v0".to_vec();
    v.extend_from_slice(user.as_bytes());
    v
}

impl<D: DsApi> Device<D> {
    /// My profile key, made on first use.
    pub(crate) async fn my_profile_key(&mut self) -> Result<Vec<u8>> {
        if let Some(k) = self.my_data(MY_PROFILE_KEY).filter(|k| k.len() == 32) {
            return Ok(k);
        }
        let k = self.provider.rand().random_vec(32).map_err(mls)?;
        self.set_my_data(MY_PROFILE_KEY, &k).await?;
        Ok(k)
    }

    /// My profile key if I have one (for the password log-in copy).
    pub(crate) fn profile_key_now(&self) -> Option<Vec<u8>> {
        self.my_data(MY_PROFILE_KEY).filter(|k| k.len() == 32)
    }

    /// A phone logged in by password with no other phone around: take the
    /// profile key from the copy, so my name and photo stay readable (and
    /// friends keep the key they already have).
    pub(crate) async fn restore_profile_key(&mut self, k: &[u8]) -> Result<()> {
        if k.len() != 32 || self.profile_key_now().is_some() {
            return Ok(());
        }
        self.set_my_data(MY_PROFILE_KEY, k).await
    }

    /// Put my profile key in a chat (when I join it, or when the key is new).
    pub(crate) async fn share_profile_key(&mut self, gh: &[u8]) -> Result<()> {
        let Some(k) = self.my_data(MY_PROFILE_KEY).filter(|k| k.len() == 32) else { return Ok(()) };
        if self.is_my_chat(gh) {
            return Ok(());
        }
        let c = self.chats.get(gh).ok_or(Error::NoChat)?;
        let have = c.room.state.get(&format!("{PROFILE_KEY}\0{}", self.user)).is_some_and(|m| m.body == k);
        if have {
            return Ok(());
        }
        let me = self.user.clone();
        self.commit(gh, Op::CommitPending, vec![]).await?;
        self.send_event(gh, PROFILE_KEY, Some(&me), &k).await?;
        Ok(())
    }

    /// Set my profile (json the app chooses: {"name":…, "avatar": MediaRef …}).
    pub async fn set_profile(&mut self, profile: &[u8]) -> Result<()> {
        if profile.len() + 4 > MAX_PROFILE - 16 - 12 {
            return Err(Error::Other("profile too big"));
        }
        let key = self.my_profile_key().await?;
        let mut plain = (profile.len() as u32).to_be_bytes().to_vec();
        plain.extend_from_slice(profile);
        plain.resize(plain.len().div_ceil(PAD_PROFILE) * PAD_PROFILE, 0);
        let nonce = self.provider.rand().random_vec(12).map_err(mls)?;
        let ct = self
            .provider
            .crypto()
            .aead_encrypt(AeadType::ChaCha20Poly1305, &key, &plain, &nonce, &profile_aad(&self.user))
            .map_err(mls)?;
        let mut blob = nonce;
        blob.extend_from_slice(&ct);
        // The server keeps only a newer write (by second): a second change
        // within the same second (name, then photo) goes one second later.
        let mut ts = now();
        loop {
            let sig = self.provider.crypto().sign(SignatureScheme::ED25519, &profile_sig_text(&self.user, &blob, ts), &self.uik.0).map_err(mls)?;
            match self.ds.profile_put(ProfilePut { user: self.user.clone(), blob: blob.clone(), ts, sig }).await {
                Err(e) if e.code == 409 && ts < now() + 5 => ts += 1,
                r => break r?,
            }
        }
        for id in self.all_chats() {
            let Some(gh) = unhex(&id) else { continue };
            self.share_profile_key(&gh).await?;
        }
        Ok(())
    }

    /// Someone's profile key: mine, or theirs from a chat we share.
    pub(crate) fn profile_key_of(&self, user: &str) -> Option<Vec<u8>> {
        let key = if user == self.user {
            self.my_data(MY_PROFILE_KEY)
        } else {
            self.chats
                .values()
                .filter_map(|c| c.room.state.get(&format!("{PROFILE_KEY}\0{user}")))
                .filter(|m| user_of(&m.from) == user && !m.redacted)
                .max_by(|a, b| (a.ts, &a.id).cmp(&(b.ts, &b.id)))
                .map(|m| m.body.clone())
        };
        key.filter(|k| k.len() == 32)
    }

    /// Someone's profile, if I share a chat with them (None: no key or none set).
    pub async fn profile(&self, user: &str) -> Result<Option<Vec<u8>>> {
        let Some(key) = self.profile_key_of(user) else { return Ok(None) };
        let blob = match self.ds.profile_get(ProfileGet { user: user.to_string() }).await {
            Ok(b) => b.blob,
            Err(DsErr { code: 404, .. }) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        if blob.len() < 12 + 16 {
            return Ok(None);
        }
        let Ok(plain) = self.provider.crypto().aead_decrypt(AeadType::ChaCha20Poly1305, &key, &blob[12..], &blob[..12], &profile_aad(user)) else {
            // Old key (they made a new one): wait for the new key to arrive.
            return Ok(None);
        };
        let Some(len) = plain.get(..4) else { return Ok(None) };
        let n = u32::from_be_bytes(len.try_into().map_err(mls)?) as usize;
        Ok(plain.get(4..4 + n).map(|p| p.to_vec()))
    }
}
