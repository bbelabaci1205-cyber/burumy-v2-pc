// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! 대화 백업 (우리 서버, 암호화) — Eric 2026-12-03: opt-in, off by default,
//! never iCloud or Google Drive.
//!
//! The recovery code and the password copies already bring back who I am
//! and which chats I'm in, but not old messages: when every phone of mine
//! is gone, the history went with them. With this on, one phone of mine
//! (the one that turned it on) keeps a sealed copy of each chat's messages
//! on our server:
//!
//! - A random history key, kept in the recovery backup and the password
//!   copies (both sealed on the phone) and in my "my phones" chat, so only
//!   the recovery code, my password or my own phones can open it.
//! - Each chat in pieces of up to HIST_PER_CHUNK messages, each piece at
//!   its own slot (from the key and the chat), padded to whole PAD blocks
//!   and sealed with a key for that chat. The server sees same-looking
//!   slots it can't tie to me or to each other, and never the words.
//! - Only pieces that changed are put up again, a few per sync; pieces of
//!   a chat I left are taken down.
//! - Never kept: disappearing messages (timer) and 한 번만 보기 media, and
//!   a message deleted for everyone goes from the copy at the next run.
//!
//! A new phone opened with the recovery code or my password reads the
//! pieces of each chat once the chat has taken it back, and puts the
//! messages before anything that arrived live. Chats a hide or delete
//! password leaves out are never read (the phone doesn't know them).
use std::collections::BTreeMap;

use super::*;

/// Where the setting lives in my "my phones" chat.
const HIST: &str = "burumy.hist";
/// Messages per piece (and bytes, whichever comes first).
const HIST_PER_CHUNK: usize = 400;
const HIST_CHUNK_BYTES: usize = 150 * 1024;
/// Newest messages kept per chat.
pub const HIST_MAX_PER_CHAT: u32 = 20_000;
/// Pieces put up per sync, so a first backup doesn't hold the app.
const HIST_PUTS_PER_SYNC: usize = 16;
/// How often a phone looks for changes.
pub const HIST_EVERY_SECS: u64 = 6 * 3600;
/// Pieces are padded to whole blocks of this (sizes say little).
const PAD: usize = 4096;
/// A chat that doesn't take the new phone back in this long is given up.
const RESTORE_WAIT_SECS: u64 = 30 * 24 * 3600;
/// Message fields that keep a message out of the copy (engine names:
/// TTL_FIELD, VIEW_ONCE_FIELD).
const NEVER_KEPT: [&str; 2] = ["im.securemessenger.ttl", "im.securemessenger.view_once"];

/// What this phone keeps about the history backup.
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct HistState {
    /// The key from a recovery backup or password copy (before my "my
    /// phones" chat has it).
    #[serde(with = "b64", default)]
    local: Vec<u8>,
    /// This phone puts the pieces up (it turned the backup on, or came
    /// back with the recovery code).
    #[serde(default)]
    mine: bool,
    /// Chat (hex) → hash of each piece put up.
    #[serde(default)]
    chunks: BTreeMap<String, Vec<Vec<u8>>>,
    /// Last full look, and when every piece was last put up (the server
    /// drops what nobody refreshed for BACKUP_KEEP_SECS).
    #[serde(default)]
    at: u64,
    #[serde(default)]
    full_at: u64,
    /// More pieces to put up (a run stopped at HIST_PUTS_PER_SYNC).
    #[serde(default)]
    more: bool,
    /// Chats to read back (hex, since), on a phone that came back.
    #[serde(default)]
    todo: Vec<(String, u64)>,
}

#[derive(Serialize, Deserialize)]
struct HistSet {
    #[serde(with = "b64")]
    key: Vec<u8>,
    /// The phone that puts the pieces up.
    phone: String,
}

/// The state of the backup, for the settings screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistInfo {
    pub on: bool,
    /// This phone puts the pieces up.
    pub here: bool,
    /// When this phone last finished a run (0 = never).
    pub at: u64,
    /// Chats copied and pieces on the server (this phone's count).
    pub chats: usize,
    pub pieces: usize,
}

fn never_kept(m: &StoredMsg) -> bool {
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&m.body) else { return false };
    NEVER_KEPT.iter().any(|f| match v.get(*f) {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::Number(n)) => n.as_u64().is_some_and(|n| n > 0),
        Some(serde_json::Value::Null) | None => false,
        Some(_) => true,
    })
}

impl<D: DsApi> Device<D> {
    fn hist_set(&self) -> Option<HistSet> {
        serde_json::from_slice(&self.my_data(HIST)?).ok()
    }

    /// The history key (empty = backup off).
    pub(crate) fn hist_key(&self) -> Vec<u8> {
        match self.hist_set() {
            Some(s) => s.key,
            None => self.hist.local.clone(),
        }
    }

    fn hist_here(&self) -> bool {
        match self.hist_set() {
            Some(s) => !s.key.is_empty() && s.phone == self.device,
            None => self.hist.mine && !self.hist.local.is_empty(),
        }
    }

    pub fn history_backup(&self) -> HistInfo {
        HistInfo {
            on: !self.hist_key().is_empty(),
            here: self.hist_here(),
            at: self.hist.at,
            chats: self.hist.chunks.len(),
            pieces: self.hist.chunks.values().map(|c| c.len()).sum(),
        }
    }

    /// Turn the backup on (this phone puts the pieces up) or off (every
    /// piece is taken down). On needs the recovery code or a password:
    /// nothing else could ever open it.
    pub async fn set_history_backup(&mut self, on: bool) -> Result<()> {
        if on {
            if self.recovery.is_none() && self.login_keys.is_empty() {
                return Err(Error::Other("turn on the recovery code or a password first"));
            }
            let mut key = self.hist_key();
            if key.is_empty() {
                key = self.provider.rand().random_vec(32).map_err(mls)?;
            }
            self.hist.local = key.clone();
            self.hist.mine = true;
            self.hist.at = 0;
            self.save()?;
            let set = HistSet { key, phone: self.device.clone() };
            self.set_my_data(HIST, &serde_json::to_vec(&set).map_err(mls)?).await?;
        } else {
            let key = self.hist_key();
            if !key.is_empty() {
                // Every piece I know of, then a look at each chat's slots
                // (another phone may have put them up).
                let mut gids: Vec<String> = self.hist.chunks.keys().cloned().collect();
                gids.extend(self.chats.keys().map(|g| hex(g)));
                gids.sort();
                gids.dedup();
                for gid in gids {
                    let Some(gh) = unhex(&gid) else { continue };
                    let mut i = 0u32;
                    while self.hist_delete(&key, &gh, i).await? {
                        i += 1;
                    }
                }
            }
            self.hist = HistState::default();
            self.save()?;
            let set = HistSet { key: vec![], phone: String::new() };
            self.set_my_data(HIST, &serde_json::to_vec(&set).map_err(mls)?).await?;
        }
        // The recovery backup and password copies carry the key (or not).
        self.backup_if_needed().await?;
        self.login_if_needed().await?;
        Ok(())
    }

    /// Run the backup now (the settings screen's "지금 백업"): every piece
    /// that changed, however many. Returns the pieces put up.
    pub async fn history_backup_now(&mut self) -> Result<usize> {
        let mut n = 0;
        loop {
            let (put, more) = self.hist_run(usize::MAX).await?;
            n += put;
            if !more {
                return Ok(n);
            }
        }
    }

    /// From sync: read back chats that took me back, then (on the phone
    /// that does it) put up what changed, now and then.
    pub(crate) async fn hist_if_needed(&mut self, ev: &mut Vec<Event>) -> Result<()> {
        if !self.hist.todo.is_empty() {
            self.hist_restore(ev).await?;
        }
        if self.hist_here() && (self.hist.more || now() >= self.hist.at.saturating_add(HIST_EVERY_SECS)) {
            self.hist_run(HIST_PUTS_PER_SYNC).await?;
        }
        Ok(())
    }

    fn hist_part(&self, key: &[u8], label: &[u8], gh: &[u8], i: Option<u32>) -> Result<Vec<u8>> {
        let mut l = label.to_vec();
        l.extend_from_slice(gh);
        if let Some(i) = i {
            l.extend_from_slice(&i.to_be_bytes());
        }
        self.rk_part(key, &l)
    }

    /// (slot, put token, sealing key) of piece `i` of a chat.
    fn hist_slot(&self, key: &[u8], gh: &[u8], i: u32) -> Result<(Vec<u8>, Vec<u8>, Vec<u8>)> {
        let slot = self.hist_part(key, b"burumy history slot v0", gh, Some(i))?;
        let token = self.hist_part(key, b"burumy history put v0", gh, Some(i))?;
        let seal = self.hist_part(key, b"burumy history key v0", gh, None)?;
        Ok((slot, token, seal))
    }

    /// Take piece `i` down. False: there was none.
    async fn hist_delete(&self, key: &[u8], gh: &[u8], i: u32) -> Result<bool> {
        let (slot, token, _) = self.hist_slot(key, gh, i)?;
        match self.ds.backup_delete(BackupDelete { slot, token }).await {
            Ok(()) => Ok(true),
            Err(DsErr { code: 404, .. }) => Ok(false),
            // Not ours to take down (a slot we can't have made): stop.
            Err(DsErr { code: 403, .. }) => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    /// The messages of a chat that go in the copy, cut into pieces.
    fn hist_pieces(&self, gh: &[u8]) -> Result<Vec<Vec<u8>>> {
        let mut pieces = vec![];
        let mut cur: Vec<serde_json::Value> = vec![];
        let mut bytes = 0;
        for (n, raw) in self.db.msgs(gh, 0, HIST_MAX_PER_CHAT)? {
            let Ok(mut m) = serde_json::from_slice::<StoredMsg>(&raw) else { continue };
            m.n = n;
            if never_kept(&m) {
                continue;
            }
            let v = serde_json::to_value(&m).map_err(mls)?;
            let len = v.to_string().len();
            if !cur.is_empty() && (cur.len() >= HIST_PER_CHUNK || bytes + len > HIST_CHUNK_BYTES) {
                pieces.push(serde_json::to_vec(&cur).map_err(mls)?);
                cur.clear();
                bytes = 0;
            }
            bytes += len;
            cur.push(v);
        }
        if !cur.is_empty() {
            pieces.push(serde_json::to_vec(&cur).map_err(mls)?);
        }
        Ok(pieces)
    }

    /// Put up what changed, at most `limit` pieces. (put, more left).
    async fn hist_run(&mut self, limit: usize) -> Result<(usize, bool)> {
        let key = self.hist_key();
        if key.is_empty() || !self.hist_here() {
            return Ok((0, false));
        }
        // Every piece again now and then, so the server keeps them.
        if now() >= self.hist.full_at.saturating_add(BACKUP_REFRESH_SECS) {
            self.hist.chunks.clear();
            self.hist.full_at = now();
        }
        let waiting: Vec<String> = self.hist.todo.iter().map(|(g, _)| g.clone()).collect();
        let mut gids: Vec<Vec<u8>> = self.chats.keys().filter(|g| !self.is_my_chat(g) && !waiting.contains(&hex(g))).cloned().collect();
        gids.sort();
        let mut put = 0;
        for gh in &gids {
            let gid = hex(gh);
            let pieces = self.hist_pieces(gh)?;
            let mut hashes = self.hist.chunks.get(&gid).cloned().unwrap_or_default();
            for (i, p) in pieces.iter().enumerate() {
                let mut hin = p.clone();
                hin.extend_from_slice(&(i as u32).to_be_bytes());
                let h = self.sha(&hin)?;
                if hashes.get(i) == Some(&h) {
                    continue;
                }
                if put >= limit {
                    self.hist.chunks.insert(gid, hashes);
                    self.hist.more = true;
                    self.save()?;
                    return Ok((put, true));
                }
                let (slot, token, seal) = self.hist_slot(&key, gh, i as u32)?;
                let mut padded = (p.len() as u32).to_be_bytes().to_vec();
                padded.extend_from_slice(p);
                padded.resize(padded.len().div_ceil(PAD) * PAD, 0);
                let nonce = self.provider.rand().random_vec(12).map_err(mls)?;
                let mut blob = nonce.clone();
                blob.extend(
                    self.provider
                        .crypto()
                        .aead_encrypt(openmls_traits::types::AeadType::ChaCha20Poly1305, &seal, &padded, &nonce, &slot)
                        .map_err(mls)?,
                );
                self.ds.backup_put(BackupPut { slot, token, blob }).await?;
                put += 1;
                if hashes.len() > i {
                    hashes[i] = h;
                } else {
                    hashes.push(h);
                }
            }
            // Fewer pieces than before: the rest come down.
            for i in pieces.len()..hashes.len() {
                self.hist_delete(&key, gh, i as u32).await?;
            }
            hashes.truncate(pieces.len());
            if hashes.is_empty() {
                self.hist.chunks.remove(&gid);
            } else {
                self.hist.chunks.insert(gid, hashes);
            }
            self.save()?;
        }
        // Chats I'm no longer in: their pieces come down.
        let gone: Vec<String> = self.hist.chunks.keys().filter(|g| unhex(g).is_none_or(|gh| !self.chats.contains_key(&gh))).cloned().collect();
        for gid in gone {
            let n = self.hist.chunks.get(&gid).map_or(0, |c| c.len());
            if let Some(gh) = unhex(&gid) {
                for i in 0..n {
                    self.hist_delete(&key, &gh, i as u32).await?;
                }
            }
            self.hist.chunks.remove(&gid);
        }
        self.hist.more = false;
        self.hist.at = now();
        self.save()?;
        Ok((put, false))
    }

    /// A phone that came back (recovery code or password): remember the
    /// key and which chats to read back.
    pub(crate) fn hist_came_back(&mut self, key: &[u8], chats: &[String], mine: bool) {
        if key.is_empty() {
            return;
        }
        self.hist.local = key.to_vec();
        self.hist.mine = mine;
        self.hist.todo = chats.iter().map(|g| (g.clone(), now())).collect();
    }

    /// Read back the chats that took me back.
    async fn hist_restore(&mut self, ev: &mut Vec<Event>) -> Result<()> {
        let key = self.hist_key();
        let t = now();
        let mut todo: std::collections::VecDeque<(String, u64)> = std::mem::take(&mut self.hist.todo).into();
        let mut left = vec![];
        while let Some((gid, since)) = todo.pop_front() {
            let Some(gh) = unhex(&gid) else { continue };
            if key.is_empty() || t.saturating_sub(since) > RESTORE_WAIT_SECS {
                continue;
            }
            if !self.chats.contains_key(&gh) {
                left.push((gid, since));
                continue;
            }
            let mut all: Vec<StoredMsg> = vec![];
            let mut i = 0u32;
            loop {
                let (slot, _, seal) = self.hist_slot(&key, &gh, i)?;
                let got = match self.ds.backup_get(BackupGet { slot: slot.clone() }).await {
                    Ok(g) => g,
                    Err(DsErr { code: 404, .. }) => break,
                    Err(e) => {
                        // Try again next sync.
                        left.push((gid.clone(), since));
                        left.extend(todo);
                        self.hist.todo = left;
                        self.save()?;
                        return Err(e.into());
                    }
                };
                let Some(list) = (|| {
                    let b = &got.blob;
                    let padded = self
                        .provider
                        .crypto()
                        .aead_decrypt(openmls_traits::types::AeadType::ChaCha20Poly1305, &seal, b.get(12..)?, b.get(..12)?, &slot)
                        .ok()?;
                    let n = u32::from_be_bytes(padded.get(..4)?.try_into().ok()?) as usize;
                    serde_json::from_slice::<Vec<StoredMsg>>(padded.get(4..4 + n)?).ok()
                })() else {
                    break;
                };
                all.extend(list);
                i += 1;
            }
            if all.is_empty() {
                continue;
            }
            let pairs: Vec<(String, Vec<u8>)> = all.iter().filter_map(|m| serde_json::to_vec(m).ok().map(|v| (m.id.clone(), v))).collect();
            self.db.add_old_msgs(&gh, &pairs)?;
            self.state_from_history(&gh, &all);
            ev.push(Event::HistoryArrived { chat: gid, count: all.len() });
        }
        self.hist.todo = left;
        self.save()
    }
}
