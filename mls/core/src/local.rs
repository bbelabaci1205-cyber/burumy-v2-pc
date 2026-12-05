// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Small helpers the v2 transport needs: one message by id, this phone's own
//! key-value store (never leaves the phone), wiping a chat's history, my
//! phones, recovery state.
use super::*;

const NS_LOCAL: &[u8] = b"local";

impl<D: DsApi> Device<D> {
    /// Is there someone with this exact id? (Counts as a phone-book
    /// lookup; there is no list of people to browse, by design.)
    pub async fn user_exists(&self, user: &str) -> Result<bool> {
        // A person who hid their ID shows only to someone with their code.
        match self.ds.uik_get(UikGet { user: user.to_string(), find: self.find_for(user) }).await {
            Ok(k) => Ok(k.open),
            Err(e) if e.code == 404 => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    /// A short-lived token proving who I am to our small services (call
    /// pass, trust list), like a Matrix OpenID token.
    pub async fn identity_token(&self) -> Result<String> {
        let ts = now();
        let sig = self.provider.crypto().sign(SignatureScheme::ED25519, &id_token_sig_text(&self.user, ts), &self.uik.0).map_err(mls)?;
        Ok(self.ds.id_token(IdToken { user: self.user.clone(), ts, sig }).await?.token)
    }

    /// Is my account paused, why, until when, and where my appeal is.
    pub async fn standing(&self) -> Result<StandingOk> {
        self.standing_call(None).await
    }

    /// Ask the operator to look at my pause again (10–1000 characters).
    pub async fn appeal(&self, text: &str) -> Result<StandingOk> {
        self.standing_call(Some(text.trim().to_string())).await
    }

    /// The operator's notice for every app (empty text = none).
    pub async fn notice(&self) -> Result<NoticeOk> {
        Ok(self.ds.notice(NoticeGet {}).await?)
    }

    async fn standing_call(&self, appeal: Option<String>) -> Result<StandingOk> {
        let ts = now();
        let sig = self.provider.crypto().sign(SignatureScheme::ED25519, &standing_sig_text(&self.user, appeal.as_deref(), ts), &self.uik.0).map_err(mls)?;
        Ok(self.ds.standing(Standing { user: self.user.clone(), appeal, ts, sig }).await?)
    }

    /// One saved message by id.
    pub fn message(&self, chat: &str, msg_id: &str) -> Result<Option<StoredMsg>> {
        let (gh, _) = self.chat(chat)?;
        let Some((n, raw)) = self.db.get_msg(&gh, msg_id)? else { return Ok(None) };
        let mut m: StoredMsg = serde_json::from_slice(&raw).map_err(mls)?;
        m.n = n;
        Ok(Some(m))
    }

    /// This phone only, encrypted in its database.
    /// This phone's whole database as sealed bytes (see `Db::export`).
    pub fn db_export(&self) -> Result<Vec<u8>> {
        Ok(self.db.export()?)
    }
    /// Grows with every database change (see `Db::change_count`).
    pub fn db_changes(&self) -> u64 {
        self.db.change_count()
    }

    pub fn local_get(&self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        Ok(self.db.get(NS_LOCAL, key)?)
    }
    pub fn local_set(&self, key: &[u8], value: &[u8]) -> Result<()> {
        Ok(self.db.apply(&[(NS_LOCAL, key.to_vec(), Some(value.to_vec()))])?)
    }
    pub fn local_remove(&self, key: &[u8]) -> Result<()> {
        Ok(self.db.apply(&[(NS_LOCAL, key.to_vec(), None)])?)
    }

    /// Wipe this phone's copy of a chat's messages (the chat stays).
    pub fn clear_history(&self, chat: &str) -> Result<()> {
        let (gh, _) = self.chat(chat)?;
        Ok(self.db.drop_msgs(&gh)?)
    }

    /// My phones' device names (from the "my phones" chat; just this one if
    /// there is none).
    pub fn my_devices(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .all_chats()
            .iter()
            .filter_map(|id| unhex(id))
            .find(|gh| self.is_my_chat(gh))
            .and_then(|gh| self.members(&hex(&gh)).ok())
            .unwrap_or_default()
            .into_iter()
            .filter(|m| user_of(m) == self.user)
            .filter_map(|m| m.split_once('/').map(|(_, d)| d.to_string()))
            .collect();
        if !v.contains(&self.device) {
            v.push(self.device.clone());
        }
        v.sort();
        v
    }

    /// The recovery code is on.
    pub fn has_recovery(&self) -> bool {
        self.recovery.is_some()
    }

    /// This phone's own signing key (public).
    pub fn device_key(&self) -> Vec<u8> {
        self.signer.to_public_vec()
    }

    /// Chats where `user` has phones, with those phones ("user/device").
    pub fn phones_of(&self, user: &str) -> Vec<(ChatId, Vec<String>)> {
        self.chats()
            .into_iter()
            .filter_map(|id| {
                let ps: Vec<String> = self.members(&id).ok()?.into_iter().filter(|m| user_of(m) == user).collect();
                (!ps.is_empty()).then_some((id, ps))
            })
            .collect()
    }
}
