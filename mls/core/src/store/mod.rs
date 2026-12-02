// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! The phone's own database: one SQLite file, every value encrypted.
//!
//! - Key: Argon2id(passphrase, salt) -> master; separate keys for sealing and
//!   for row names. The passphrase comes from the phone's keychain (the app
//!   already keeps one for the Matrix store).
//! - Rows: name = HMAC(row key, space || key), so even row names say nothing;
//!   value = nonce || ChaCha20-Poly1305(value, aad = row name), so a row can't
//!   be moved to another name.
//! - Messages (history) live in their own table, ordered per chat; the chat
//!   column is an HMAC too.
use openmls_traits::{
    OpenMlsProvider,
    crypto::OpenMlsCrypto,
    random::OpenMlsRand,
    types::{AeadType, HashType},
};
use rusqlite::{Connection, OptionalExtension, params};
use std::{path::Path, sync::Mutex};

pub mod mls_store;
pub mod safe_crypto;
pub mod tracked;

pub use mls_store::MlsStore;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("wrong passphrase or damaged file")]
    WrongKey,
    #[error("{0}")]
    Other(&'static str),
}

/// What the MLS library needs: crypto + our tracked key/value store.
pub struct BurumyProvider {
    pub crypto: safe_crypto::SafeCrypto,
    pub storage: MlsStore,
}

impl OpenMlsProvider for BurumyProvider {
    type CryptoProvider = safe_crypto::SafeCrypto;
    type RandProvider = safe_crypto::SafeCrypto;
    type StorageProvider = MlsStore;
    fn storage(&self) -> &MlsStore {
        &self.storage
    }
    fn crypto(&self) -> &safe_crypto::SafeCrypto {
        &self.crypto
    }
    fn rand(&self) -> &safe_crypto::SafeCrypto {
        &self.crypto
    }
}

/// Spaces in the key/value table.
pub const NS_MLS: &[u8] = b"mls";
pub const NS_APP: &[u8] = b"app";

/// (key, value) rows of the MLS library's store.
pub type Rows = Vec<(Vec<u8>, Vec<u8>)>;
/// (space, key, Some(value) or None = delete).
pub type Write<'a> = (&'a [u8], Vec<u8>, Option<Vec<u8>>);

pub struct Db {
    conn: Mutex<Connection>,
    enc: Vec<u8>,
    mac: Vec<u8>,
    crypto: safe_crypto::SafeCrypto,
}

const CHECK: &[u8] = b"burumy store v0 ok";

impl Db {
    /// Open (or make) the database file.
    pub fn open(path: &Path, passphrase: &str) -> Result<Self, StoreError> {
        Self::with(Connection::open(path)?, passphrase)
    }
    /// A database that lives only in memory (tests).
    pub fn in_memory(passphrase: &str) -> Result<Self, StoreError> {
        Self::with(Connection::open_in_memory()?, passphrase)
    }

    /// The whole database as bytes (every row stays sealed with the
    /// passphrase key). For the browser, which keeps it in its own storage.
    pub fn export(&self) -> Result<Vec<u8>, StoreError> {
        let c = self.conn.lock().unwrap();
        Ok(c.serialize("main")?.to_vec())
    }
    /// Grows with every change: lets the browser save only when needed.
    pub fn change_count(&self) -> u64 {
        self.conn.lock().unwrap().total_changes()
    }
    /// A database (in memory) from `export` bytes. Wrong passphrase:
    /// `StoreError::WrongKey`.
    pub fn import(bytes: &[u8], passphrase: &str) -> Result<Self, StoreError> {
        let mut conn = Connection::open_in_memory()?;
        conn.deserialize_read_exact("main", bytes, bytes.len(), false)?;
        Self::with(conn, passphrase)
    }

    fn with(conn: Connection, passphrase: &str) -> Result<Self, StoreError> {
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
             CREATE TABLE IF NOT EXISTS meta (name TEXT PRIMARY KEY, v BLOB NOT NULL);
             CREATE TABLE IF NOT EXISTS kv (k BLOB PRIMARY KEY, v BLOB NOT NULL);
             CREATE TABLE IF NOT EXISTS msgs (chat BLOB NOT NULL, n INTEGER NOT NULL, mid BLOB NOT NULL, v BLOB NOT NULL, PRIMARY KEY (chat, n));
             CREATE UNIQUE INDEX IF NOT EXISTS msgs_mid ON msgs (chat, mid);",
        )?;
        let crypto = safe_crypto::SafeCrypto::new().map_err(|_| StoreError::Other("crypto"))?;
        let salt: Option<Vec<u8>> = conn.query_row("SELECT v FROM meta WHERE name='salt'", [], |r| r.get(0)).optional()?;
        let fresh = salt.is_none();
        let salt = match salt {
            Some(s) => s,
            None => {
                let s = crypto.random_vec(16).map_err(|_| StoreError::Other("rng"))?;
                conn.execute("INSERT INTO meta (name, v) VALUES ('salt', ?1)", params![s])?;
                s
            }
        };
        let master = stretch(passphrase.as_bytes(), &salt)?;
        let hm = |l: &[u8]| -> Result<Vec<u8>, StoreError> {
            Ok(crypto.hmac(HashType::Sha2_256, &master, l).map_err(|_| StoreError::Other("hmac"))?.as_slice().to_vec())
        };
        let db = Self { enc: hm(b"burumy store enc")?, mac: hm(b"burumy store mac")?, conn: Mutex::new(conn), crypto };
        if fresh {
            let c = db.seal(b"check", CHECK)?;
            db.conn.lock().unwrap().execute("INSERT INTO meta (name, v) VALUES ('check', ?1)", params![c])?;
        } else {
            let c: Vec<u8> = db.conn.lock().unwrap().query_row("SELECT v FROM meta WHERE name='check'", [], |r| r.get(0))?;
            if db.open_sealed(b"check", &c)? != CHECK {
                return Err(StoreError::WrongKey);
            }
        }
        Ok(db)
    }

    fn name(&self, ns: &[u8], key: &[u8]) -> Result<Vec<u8>, StoreError> {
        let mut m = (ns.len() as u32).to_be_bytes().to_vec();
        m.extend_from_slice(ns);
        m.extend_from_slice(key);
        Ok(self.crypto.hmac(HashType::Sha2_256, &self.mac, &m).map_err(|_| StoreError::Other("hmac"))?.as_slice().to_vec())
    }
    fn seal(&self, aad: &[u8], v: &[u8]) -> Result<Vec<u8>, StoreError> {
        let nonce = self.crypto.random_vec(12).map_err(|_| StoreError::Other("rng"))?;
        let ct = self.crypto.aead_encrypt(AeadType::ChaCha20Poly1305, &self.enc, v, &nonce, aad).map_err(|_| StoreError::Other("seal"))?;
        let mut out = nonce;
        out.extend(ct);
        Ok(out)
    }
    fn open_sealed(&self, aad: &[u8], b: &[u8]) -> Result<Vec<u8>, StoreError> {
        if b.len() < 12 {
            return Err(StoreError::WrongKey);
        }
        self.crypto.aead_decrypt(AeadType::ChaCha20Poly1305, &self.enc, &b[12..], &b[..12], aad).map_err(|_| StoreError::WrongKey)
    }

    /// Every MLS row, for loading at start. MLS keys are stored in the value
    /// too (the row name is a one-way HMAC).
    pub fn load_mls(&self) -> Result<Rows, StoreError> {
        let c = self.conn.lock().unwrap();
        let mut st = c.prepare("SELECT k, v FROM kv")?;
        let rows: Vec<(Vec<u8>, Vec<u8>)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        let mut out = vec![];
        for (k, v) in rows {
            let p = self.open_sealed(&k, &v)?;
            // value = u32 ns len || ns || u32 key len || key || data
            if let Some((ns, key, data)) = split_row(&p)
                && ns == NS_MLS
            {
                out.push((key.to_vec(), data.to_vec()));
            }
        }
        Ok(out)
    }

    /// Write many rows in one transaction (None = delete).
    pub fn apply(&self, rows: &[Write<'_>]) -> Result<(), StoreError> {
        let mut prepared = vec![];
        for (ns, key, val) in rows {
            let name = self.name(ns, key)?;
            let sealed = match val {
                Some(v) => Some(self.seal(&name, &join_row(ns, key, v))?),
                None => None,
            };
            prepared.push((name, sealed));
        }
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction()?;
        for (name, sealed) in prepared {
            match sealed {
                Some(s) => tx.execute("INSERT OR REPLACE INTO kv (k, v) VALUES (?1, ?2)", params![name, s])?,
                None => tx.execute("DELETE FROM kv WHERE k = ?1", params![name])?,
            };
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get(&self, ns: &[u8], key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        let name = self.name(ns, key)?;
        let v: Option<Vec<u8>> =
            self.conn.lock().unwrap().query_row("SELECT v FROM kv WHERE k = ?1", params![name], |r| r.get(0)).optional()?;
        match v {
            None => Ok(None),
            Some(v) => {
                let p = self.open_sealed(&name, &v)?;
                Ok(split_row(&p).map(|(_, _, d)| d.to_vec()))
            }
        }
    }

    /// Add a message to a chat's history; returns its local number. A
    /// message id already there is not added again (returns None).
    pub fn add_msg(&self, chat: &[u8], id: &str, v: &[u8]) -> Result<Option<i64>, StoreError> {
        let tag = self.name(b"chat", chat)?;
        let mid = self.name(b"mid", id.as_bytes())?;
        let c = self.conn.lock().unwrap();
        let have: Option<i64> =
            c.query_row("SELECT n FROM msgs WHERE chat = ?1 AND mid = ?2", params![tag, mid], |r| r.get(0)).optional()?;
        if have.is_some() {
            return Ok(None);
        }
        let n: i64 = c.query_row("SELECT COALESCE(MAX(n), 0) + 1 FROM msgs WHERE chat = ?1", params![tag], |r| r.get(0))?;
        let n = n.max(1);
        let mut aad = tag.clone();
        aad.extend_from_slice(&n.to_be_bytes());
        let s = self.seal(&aad, v)?;
        c.execute("INSERT INTO msgs (chat, n, mid, v) VALUES (?1, ?2, ?3, ?4)", params![tag, n, mid, s])?;
        Ok(Some(n))
    }

    /// One message by id: (local number, value).
    pub fn get_msg(&self, chat: &[u8], id: &str) -> Result<Option<(i64, Vec<u8>)>, StoreError> {
        let tag = self.name(b"chat", chat)?;
        let mid = self.name(b"mid", id.as_bytes())?;
        let row: Option<(i64, Vec<u8>)> = self
            .conn
            .lock()
            .unwrap()
            .query_row("SELECT n, v FROM msgs WHERE chat = ?1 AND mid = ?2", params![tag, mid], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        match row {
            None => Ok(None),
            Some((n, v)) => {
                let mut aad = tag.clone();
                aad.extend_from_slice(&n.to_be_bytes());
                Ok(Some((n, self.open_sealed(&aad, &v)?)))
            }
        }
    }

    /// Replace a stored message (deleted for everyone, edited …).
    pub fn put_msg(&self, chat: &[u8], id: &str, v: &[u8]) -> Result<bool, StoreError> {
        let Some((n, _)) = self.get_msg(chat, id)? else { return Ok(false) };
        let tag = self.name(b"chat", chat)?;
        let mut aad = tag.clone();
        aad.extend_from_slice(&n.to_be_bytes());
        let s = self.seal(&aad, v)?;
        self.conn.lock().unwrap().execute("UPDATE msgs SET v = ?3 WHERE chat = ?1 AND n = ?2", params![tag, n, s])?;
        Ok(true)
    }
    /// Add older messages (from my other phone) before everything already
    /// here, keeping their order. Message ids already present are skipped.
    pub fn add_old_msgs(&self, chat: &[u8], list: &[(String, Vec<u8>)]) -> Result<(), StoreError> {
        let tag = self.name(b"chat", chat)?;
        let mut fresh = vec![];
        for (id, v) in list {
            if self.get_msg(chat, id)?.is_none() {
                fresh.push((self.name(b"mid", id.as_bytes())?, v));
            }
        }
        let mut c = self.conn.lock().unwrap();
        let min: i64 = c.query_row("SELECT COALESCE(MIN(n), 1) FROM msgs WHERE chat = ?1", params![tag], |r| r.get(0))?;
        let tx = c.transaction()?;
        // Old messages get numbers below everything (never 0: 0 = "newest").
        let top = if min >= 1 { 0 } else { min };
        let start = top - fresh.len() as i64;
        for (i, (mid, v)) in fresh.into_iter().enumerate() {
            let n = start + i as i64;
            let mut aad = tag.clone();
            aad.extend_from_slice(&n.to_be_bytes());
            let s = self.seal(&aad, v)?;
            tx.execute("INSERT INTO msgs (chat, n, mid, v) VALUES (?1, ?2, ?3, ?4)", params![tag, n, mid, s])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Newest `limit` messages before local number `before` (0 = newest), oldest first.
    pub fn msgs(&self, chat: &[u8], before: i64, limit: u32) -> Result<Vec<(i64, Vec<u8>)>, StoreError> {
        let tag = self.name(b"chat", chat)?;
        let c = self.conn.lock().unwrap();
        let before = if before == 0 { i64::MAX } else { before };
        let mut st = c.prepare("SELECT n, v FROM msgs WHERE chat = ?1 AND n < ?2 ORDER BY n DESC LIMIT ?3")?;
        let rows: Vec<(i64, Vec<u8>)> = st.query_map(params![tag, before, limit], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        let mut out = vec![];
        for (n, v) in rows.into_iter().rev() {
            let mut aad = tag.clone();
            aad.extend_from_slice(&n.to_be_bytes());
            out.push((n, self.open_sealed(&aad, &v)?));
        }
        Ok(out)
    }
    /// Forget a chat's history (left / removed / deleted).
    pub fn drop_msgs(&self, chat: &[u8]) -> Result<(), StoreError> {
        let tag = self.name(b"chat", chat)?;
        self.conn.lock().unwrap().execute("DELETE FROM msgs WHERE chat = ?1", params![tag])?;
        Ok(())
    }
}

fn join_row(ns: &[u8], key: &[u8], v: &[u8]) -> Vec<u8> {
    let mut o = (ns.len() as u32).to_be_bytes().to_vec();
    o.extend_from_slice(ns);
    o.extend_from_slice(&(key.len() as u32).to_be_bytes());
    o.extend_from_slice(key);
    o.extend_from_slice(v);
    o
}
fn split_row(p: &[u8]) -> Option<(&[u8], &[u8], &[u8])> {
    let a = u32::from_be_bytes(p.get(..4)?.try_into().ok()?) as usize;
    let ns = p.get(4..4 + a)?;
    let r = p.get(4 + a..)?;
    let b = u32::from_be_bytes(r.get(..4)?.try_into().ok()?) as usize;
    Some((ns, r.get(4..4 + b)?, r.get(4 + b..)?))
}

/// Argon2id, OWASP phone-friendly setting (19 MiB, 2 passes).
fn stretch(pass: &[u8], salt: &[u8]) -> Result<Vec<u8>, StoreError> {
    let params = argon2::Params::new(19 * 1024, 2, 1, Some(32)).map_err(|_| StoreError::Other("argon2"))?;
    let a = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut out = vec![0u8; 32];
    a.hash_password_into(pass, salt, &mut out).map_err(|_| StoreError::Other("argon2"))?;
    Ok(out)
}
