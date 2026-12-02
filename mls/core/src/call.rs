// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Call keys (step 10). The key for a call's media encryption (LiveKit E2EE
//! frame keys) is derived from the chat's MLS secrets: every phone in the chat
//! gets the same key without sending it anywhere, and nobody else (server,
//! LiveKit, removed members) can. When people are added or removed the chat
//! moves to a new epoch and the key changes; phones in a call switch to the
//! key of the epoch the call announces.
use super::*;

const CALL_LABEL: &str = "burumy call v0";

impl<D: DsApi> Device<D> {
    /// (epoch, 32-byte key) for this call in this chat, now.
    pub fn call_key(&self, chat: &str, call_id: &str) -> Result<(u64, Vec<u8>)> {
        let (_, c) = self.chat(chat)?;
        if call_id.is_empty() || call_id.len() > 128 {
            return Err(Error::Other("bad call id"));
        }
        let k = c.mls.export_secret(self.provider.crypto(), CALL_LABEL, call_id.as_bytes(), 32).map_err(mls)?;
        Ok((c.mls.epoch().as_u64(), k))
    }
}
