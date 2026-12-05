// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! 운영자 계정 (admin page, 2026-12-04, Eric: "여러 경우를 대비해서").
//!
//! - Each operator has a name, a long random key (shown once, stored only
//!   as an Argon2id hash) and a phone authenticator secret (6-digit code).
//!   Made on the server shell: `burumy-reports admin-add <name> [owner|helper]`.
//! - 주인(owner) can do everything; 도우미(helper) handles reports, hides,
//!   and pauses up to 30 days. Anything bigger is a *request* an owner approves.
//! - Big actions need a second owner when two or more owners are on
//!   (one person alone can't, e.g., pause someone forever).
//! - Wrong log-ins: 5 per name -> 15 minutes locked; 30 in an hour across
//!   all names -> every log-in locked 15 minutes. Codes can't be used twice.
//! - Sessions: 12 hours at most, 30 minutes idle. Every look and every
//!   action is written down with who did it (operators are us: this is not
//!   user data, and app stores / a court may ask who saw what).
use rusqlite::{OptionalExtension, params};

use crate::{Ds, DsError, Lk, dberr, now_secs, totp};

pub const LOGIN_FAILS_PER_NAME: i64 = 5;
pub const LOGIN_FAILS_PER_HOUR_ALL: i64 = 30;
pub const LOCK_SECS: u64 = 15 * 60;
pub const SESSION_MAX_SECS: u64 = 12 * 3600;
pub const SESSION_IDLE_SECS: u64 = 30 * 60;
/// A request nobody approved is dropped after this.
pub const REQUEST_DAYS: u64 = 7;
/// Looks at the page are kept this long (actions: for good).
pub const VIEW_KEEP_SECS: u64 = 400 * 86400;

pub(crate) const OPS_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS op_admins (name TEXT PRIMARY KEY, role TEXT NOT NULL, key_hash BLOB NOT NULL, salt BLOB NOT NULL, totp BLOB NOT NULL, last_step INTEGER NOT NULL DEFAULT 0, added INTEGER NOT NULL, off INTEGER NOT NULL DEFAULT 0, last_login INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS op_sessions (token_hash BLOB PRIMARY KEY, name TEXT NOT NULL, at INTEGER NOT NULL, last INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS op_fails (name TEXT PRIMARY KEY, fails INTEGER NOT NULL, since INTEGER NOT NULL, until INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS op_views (n INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, who TEXT NOT NULL, what TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS op_pending (n INTEGER PRIMARY KEY AUTOINCREMENT, what TEXT NOT NULL, args TEXT NOT NULL, why TEXT NOT NULL, by TEXT NOT NULL, at INTEGER NOT NULL);
";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Role {
    Owner,
    Helper,
}
impl Role {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "owner" | "주인" => Some(Role::Owner),
            "helper" | "도우미" => Some(Role::Helper),
            _ => None,
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Helper => "helper",
        }
    }
    pub fn korean(&self) -> &'static str {
        match self {
            Role::Owner => "주인",
            Role::Helper => "도우미",
        }
    }
}

#[derive(Clone, Debug)]
pub struct OpAdmin {
    pub name: String,
    pub role: Role,
    pub added: u64,
    pub off: bool,
    pub last_login: u64,
}

/// A signed-in operator (from the session cookie).
#[derive(Clone, Debug)]
pub struct OpSession {
    pub name: String,
    pub role: Role,
    /// Goes in every form; a page from elsewhere can't know it.
    pub csrf: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum LoginErr {
    /// Name, key or code wrong (never says which).
    Wrong,
    /// Too many wrong tries: wait until then.
    Locked(u64),
}

/// What a new or reset operator needs (shown once on the server shell).
pub struct NewOp {
    pub key: String,
    pub totp_secret: Vec<u8>,
    pub link: String,
}

#[derive(Clone, Debug)]
pub struct Pending {
    pub n: i64,
    pub what: String,
    pub args: serde_json::Value,
    pub why: String,
    pub by: String,
    pub at: u64,
}

pub fn valid_name(n: &str) -> bool {
    (2..=32).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

impl Ds {
    fn op_key_hash(key: &str, salt: &[u8]) -> Vec<u8> {
        // Keys are long random strings; Argon2id (small memory so the
        // in-browser demo can run it too) still slows guessing after a leak.
        let p = argon2::Params::new(8 * 1024, 2, 1, Some(32)).expect("params");
        let a = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, p);
        let mut out = vec![0u8; 32];
        a.hash_password_into(key.trim().as_bytes(), salt, &mut out).expect("argon2");
        out
    }

    fn op_new_secrets(&self) -> (String, Vec<u8>, Vec<u8>, Vec<u8>) {
        let raw = self.crypto_random(20);
        let k = totp::base32(&raw);
        // Groups of four so it can be typed: ABCD-EFGH-…
        let key = k.as_bytes().chunks(4).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("-");
        let salt = self.crypto_random(16);
        let totp_secret = self.crypto_random(20);
        let hash = Self::op_key_hash(&key, &salt);
        (key, salt, hash, totp_secret)
    }

    /// Server shell: make an operator. Errors if the name is taken.
    pub fn op_admin_add(&self, name: &str, role: Role) -> Result<NewOp, DsError> {
        if !valid_name(name) {
            return Err(DsError::Bad("name: 2-32 of a-z 0-9 _ -"));
        }
        let (key, salt, hash, totp_secret) = self.op_new_secrets();
        let c = self.db.lk();
        let n = c
            .execute(
                "INSERT OR IGNORE INTO op_admins (name, role, key_hash, salt, totp, added) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![name, role.as_str(), hash, salt, totp_secret, now_secs() as i64],
            )
            .map_err(dberr)?;
        if n == 0 {
            return Err(DsError::Bad("name taken"));
        }
        Self::log_op_by(&c, "server shell", "admin add", &format!("{name} ({})", role.korean()))?;
        let link = totp::link("Burumy admin", name, &totp_secret);
        Ok(NewOp { key, totp_secret, link })
    }

    /// Server shell: new key and new phone code for a lost phone / leaked
    /// key; signs that operator out everywhere and clears its lock.
    pub fn op_admin_reset(&self, name: &str) -> Result<NewOp, DsError> {
        let (key, salt, hash, totp_secret) = self.op_new_secrets();
        let c = self.db.lk();
        let n = c
            .execute("UPDATE op_admins SET key_hash = ?2, salt = ?3, totp = ?4, last_step = 0 WHERE name = ?1", params![name, hash, salt, totp_secret])
            .map_err(dberr)?;
        if n == 0 {
            return Err(DsError::NotFound);
        }
        c.execute("DELETE FROM op_sessions WHERE name = ?1", params![name]).map_err(dberr)?;
        c.execute("DELETE FROM op_fails WHERE name = ?1", params![name]).map_err(dberr)?;
        Self::log_op_by(&c, "server shell", "admin reset", name)?;
        let link = totp::link("Burumy admin", name, &totp_secret);
        Ok(NewOp { key, totp_secret, link })
    }

    /// Turn an operator off (or back on). Off = can't sign in, sessions end.
    pub fn op_admin_set_off(&self, name: &str, off: bool, by: &str) -> Result<(), DsError> {
        let c = self.db.lk();
        let n = c.execute("UPDATE op_admins SET off = ?2 WHERE name = ?1", params![name, off as i64]).map_err(dberr)?;
        if n == 0 {
            return Err(DsError::NotFound);
        }
        if off {
            c.execute("DELETE FROM op_sessions WHERE name = ?1", params![name]).map_err(dberr)?;
        }
        Self::log_op_by(&c, by, if off { "admin off" } else { "admin on" }, name)
    }

    /// Change an operator's role (owner <-> helper).
    pub fn op_admin_set_role(&self, name: &str, role: Role, by: &str) -> Result<(), DsError> {
        let c = self.db.lk();
        let n = c.execute("UPDATE op_admins SET role = ?2 WHERE name = ?1", params![name, role.as_str()]).map_err(dberr)?;
        if n == 0 {
            return Err(DsError::NotFound);
        }
        // Their open pages carry the old role: sign them out.
        c.execute("DELETE FROM op_sessions WHERE name = ?1", params![name]).map_err(dberr)?;
        Self::log_op_by(&c, by, "admin role", &format!("{name} -> {}", role.korean()))
    }

    pub fn op_admins(&self) -> Result<Vec<OpAdmin>, DsError> {
        let c = self.db.lk();
        let mut q = c.prepare("SELECT name, role, added, off, last_login FROM op_admins ORDER BY name").map_err(dberr)?;
        let rows = q
            .query_map([], |x| {
                Ok(OpAdmin {
                    name: x.get(0)?,
                    role: Role::parse(&x.get::<_, String>(1)?).unwrap_or(Role::Helper),
                    added: x.get::<_, i64>(2)? as u64,
                    off: x.get::<_, i64>(3)? != 0,
                    last_login: x.get::<_, i64>(4)? as u64,
                })
            })
            .map_err(dberr)?;
        rows.collect::<Result<_, _>>().map_err(dberr)
    }

    /// Owners who are on (big actions need two of them when there are two).
    pub fn op_owners_on(&self) -> u32 {
        self.db
            .lk()
            .query_row("SELECT COUNT(*) FROM op_admins WHERE role = 'owner' AND off = 0", [], |x| x.get::<_, i64>(0))
            .map(|n| n as u32)
            .unwrap_or(0)
    }

    fn op_fail(c: &rusqlite::Connection, name: &str, now: u64) {
        for (who, max) in [(name, LOGIN_FAILS_PER_NAME), ("*", LOGIN_FAILS_PER_HOUR_ALL)] {
            let row: Option<(i64, i64)> =
                c.query_row("SELECT fails, since FROM op_fails WHERE name = ?1", params![who], |x| Ok((x.get(0)?, x.get(1)?))).optional().ok().flatten();
            // Counts start again after an hour without a lock.
            let (fails, since) = match row {
                Some((f, s)) if (s as u64) + 3600 > now => (f + 1, s),
                _ => (1, now as i64),
            };
            let until = if fails >= max { now + LOCK_SECS } else { 0 };
            let (fails, since) = if until > 0 { (0, now as i64) } else { (fails, since) };
            let _ = c.execute(
                "INSERT INTO op_fails (name, fails, since, until) VALUES (?1, ?2, ?3, ?4) ON CONFLICT (name) DO UPDATE SET fails = excluded.fails, since = excluded.since, until = MAX(op_fails.until, excluded.until)",
                params![who, fails, since, until as i64],
            );
        }
    }

    fn op_locked(c: &rusqlite::Connection, name: &str, now: u64) -> Option<u64> {
        [name, "*"]
            .iter()
            .filter_map(|w| c.query_row("SELECT until FROM op_fails WHERE name = ?1", params![w], |x| x.get::<_, i64>(0)).optional().ok().flatten())
            .map(|u| u as u64)
            .filter(|u| *u > now)
            .max()
    }

    /// Sign in with name + key + 6-digit code. Returns the session token
    /// (cookie value; only its hash is kept).
    pub fn op_login(&self, name: &str, key: &str, code: &str, now: u64) -> Result<String, LoginErr> {
        let name = name.trim().to_ascii_lowercase();
        type Row = (Vec<u8>, Vec<u8>, Vec<u8>, i64, i64);
        let row: Option<Row> = {
            let c = self.db.lk();
            if let Some(u) = Self::op_locked(&c, &name, now) {
                let _ = Self::view_in(&c, &name, "로그인 거절 (잠김)", now);
                return Err(LoginErr::Locked(u));
            }
            c.query_row("SELECT key_hash, salt, totp, last_step, off FROM op_admins WHERE name = ?1", params![name], |x| {
                Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?))
            })
            .optional()
            .ok()
            .flatten()
        };
        // Hash even for unknown names so timing doesn't tell names apart.
        let salt = row.as_ref().map(|r| r.1.clone()).unwrap_or_else(|| vec![0u8; 16]);
        let got = Self::op_key_hash(key, &salt);
        let c = self.db.lk();
        let ok = match &row {
            Some((hash, _, secret, last_step, off)) if *off == 0 && crate::ct_eq(hash, &got) => {
                totp::check(secret, code, now).filter(|s| *s as i64 > *last_step)
            }
            _ => None,
        };
        let Some(step) = ok else {
            Self::op_fail(&c, &name, now);
            let label = if valid_name(&name) { name.clone() } else { "(이상한 이름)".into() };
            let _ = Self::view_in(&c, &label, "로그인 실패", now);
            return Err(LoginErr::Wrong);
        };
        let token = hex(&self.crypto_random(32));
        let th = self.sha256(token.as_bytes());
        let _ = c.execute("UPDATE op_admins SET last_step = ?2, last_login = ?3 WHERE name = ?1", params![name, step as i64, now as i64]);
        let _ = c.execute("DELETE FROM op_fails WHERE name = ?1", params![name]);
        let _ = c.execute("DELETE FROM op_sessions WHERE last < ?1 OR at < ?2", params![(now - SESSION_IDLE_SECS.min(now)) as i64, (now - SESSION_MAX_SECS.min(now)) as i64]);
        c.execute("INSERT INTO op_sessions (token_hash, name, at, last) VALUES (?1, ?2, ?3, ?3)", params![th, name, now as i64]).map_err(|_| LoginErr::Wrong)?;
        let _ = Self::view_in(&c, &name, "로그인", now);
        Ok(token)
    }

    /// The operator behind a session cookie (and keeps it alive).
    pub fn op_session(&self, token: &str, now: u64) -> Option<OpSession> {
        if token.len() != 64 {
            return None;
        }
        let th = self.sha256(token.as_bytes());
        let c = self.db.lk();
        let (name, at, last): (String, i64, i64) =
            c.query_row("SELECT name, at, last FROM op_sessions WHERE token_hash = ?1", params![th], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?))).optional().ok()??;
        if now > at as u64 + SESSION_MAX_SECS || now > last as u64 + SESSION_IDLE_SECS {
            let _ = c.execute("DELETE FROM op_sessions WHERE token_hash = ?1", params![th]);
            return None;
        }
        let (role, off): (String, i64) = c.query_row("SELECT role, off FROM op_admins WHERE name = ?1", params![name], |x| Ok((x.get(0)?, x.get(1)?))).optional().ok()??;
        if off != 0 {
            return None;
        }
        let _ = c.execute("UPDATE op_sessions SET last = ?2 WHERE token_hash = ?1", params![th, now as i64]);
        let csrf = hex(&self.sha256(format!("burumy admin csrf\0{token}").as_bytes())[..16]);
        Some(OpSession { name, role: Role::parse(&role)?, csrf })
    }

    pub fn op_logout(&self, token: &str, who: &str) {
        let th = self.sha256(token.as_bytes());
        let c = self.db.lk();
        let _ = c.execute("DELETE FROM op_sessions WHERE token_hash = ?1", params![th]);
        let _ = Self::view_in(&c, who, "로그아웃", now_secs());
    }

    /// Sign one operator out everywhere (e.g. "다른 곳 모두 로그아웃").
    pub fn op_logout_all(&self, name: &str, by: &str) -> Result<(), DsError> {
        let c = self.db.lk();
        c.execute("DELETE FROM op_sessions WHERE name = ?1", params![name]).map_err(dberr)?;
        Self::log_op_by(&c, by, "admin sign-out everywhere", name)
    }

    fn view_in(c: &rusqlite::Connection, who: &str, what: &str, now: u64) -> Result<(), DsError> {
        c.execute("INSERT INTO op_views (at, who, what) VALUES (?1, ?2, ?3)", params![now as i64, who, what]).map_err(dberr)?;
        c.execute("DELETE FROM op_views WHERE at < ?1", params![now.saturating_sub(VIEW_KEEP_SECS) as i64]).map_err(dberr)?;
        Ok(())
    }

    /// Write down that an operator looked at something.
    pub fn op_view(&self, who: &str, what: &str) {
        let _ = Self::view_in(&self.db.lk(), who, what, now_secs());
    }

    /// Looks, newest first: (when, who, what).
    pub fn op_views(&self, limit: u32) -> Result<Vec<(u64, String, String)>, DsError> {
        let c = self.db.lk();
        let mut q = c.prepare("SELECT at, who, what FROM op_views ORDER BY n DESC LIMIT ?1").map_err(dberr)?;
        let rows = q.query_map(params![limit], |x| Ok((x.get::<_, i64>(0)? as u64, x.get(1)?, x.get(2)?))).map_err(dberr)?;
        rows.collect::<Result<_, _>>().map_err(dberr)
    }

    // ---- requests waiting for a second person ----

    pub fn op_request(&self, what: &str, args: &serde_json::Value, why: &str, by: &str) -> Result<i64, DsError> {
        let c = self.db.lk();
        // The same request twice is one request.
        let a = args.to_string();
        if let Some(n) = c.query_row("SELECT n FROM op_pending WHERE what = ?1 AND args = ?2", params![what, a], |x| x.get::<_, i64>(0)).optional().map_err(dberr)? {
            return Ok(n);
        }
        if c.query_row("SELECT COUNT(*) FROM op_pending", [], |x| x.get::<_, i64>(0)).map_err(dberr)? >= 500 {
            return Err(DsError::Full);
        }
        c.execute("INSERT INTO op_pending (what, args, why, by, at) VALUES (?1, ?2, ?3, ?4, ?5)", params![what, a, why, by, now_secs() as i64]).map_err(dberr)?;
        let n = c.last_insert_rowid();
        Self::log_op_by(&c, by, "request", &format!("#{n} {what} {a}"))?;
        Ok(n)
    }

    pub fn op_pending(&self) -> Result<Vec<Pending>, DsError> {
        let c = self.db.lk();
        c.execute("DELETE FROM op_pending WHERE at < ?1", params![now_secs().saturating_sub(REQUEST_DAYS * 86400) as i64]).map_err(dberr)?;
        let mut q = c.prepare("SELECT n, what, args, why, by, at FROM op_pending ORDER BY n").map_err(dberr)?;
        let rows = q
            .query_map([], |x| {
                Ok(Pending {
                    n: x.get(0)?,
                    what: x.get(1)?,
                    args: serde_json::from_str(&x.get::<_, String>(2)?).unwrap_or_default(),
                    why: x.get(3)?,
                    by: x.get(4)?,
                    at: x.get::<_, i64>(5)? as u64,
                })
            })
            .map_err(dberr)?;
        rows.collect::<Result<_, _>>().map_err(dberr)
    }

    /// Take a request off the list (approved: the caller then does it;
    /// or turned down / cancelled).
    pub fn op_pending_take(&self, n: i64, by: &str, how: &str) -> Result<Pending, DsError> {
        let p = self.op_pending()?.into_iter().find(|p| p.n == n).ok_or(DsError::NotFound)?;
        let c = self.db.lk();
        c.execute("DELETE FROM op_pending WHERE n = ?1", params![n]).map_err(dberr)?;
        Self::log_op_by(&c, by, how, &format!("#{n} {} (요청: {})", p.what, p.by))?;
        Ok(p)
    }

    pub(crate) fn crypto_random(&self, n: usize) -> Vec<u8> {
        use openmls_traits::random::OpenMlsRand;
        self.crypto.random_vec(n).expect("rng")
    }
}

// ---- hidden for everyone (operator) ----
// The message id goes on a public list every app reads and hides; the
// server can't touch the chat itself (end-to-end). Room and sender are kept
// for the operator only (to undo, and for app stores); the public list
// carries just the id.
/// (event, sender, note, when, who).
pub type HiddenRow = (String, String, String, u64, String);

pub(crate) const HIDE_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS op_hidden (event TEXT PRIMARY KEY, room TEXT NOT NULL, sender TEXT NOT NULL, note TEXT NOT NULL, at INTEGER NOT NULL, who TEXT NOT NULL);
";

impl Ds {
    pub fn op_hide(&self, event: &str, room: &str, sender: &str, note: &str, who: &str) -> Result<(), DsError> {
        if event.is_empty() || event.len() > 256 {
            return Err(DsError::Bad("event"));
        }
        let c = self.db.lk();
        c.execute(
            "INSERT OR IGNORE INTO op_hidden (event, room, sender, note, at, who) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![event, room, sender, note, now_secs() as i64, who],
        )
        .map_err(dberr)?;
        Self::log_op_by(&c, who, "hide", &format!("{event} ({note})"))
    }
    pub fn op_unhide(&self, event: &str, who: &str) -> Result<(), DsError> {
        let c = self.db.lk();
        c.execute("DELETE FROM op_hidden WHERE event = ?1", params![event]).map_err(dberr)?;
        Self::log_op_by(&c, who, "unhide", event)
    }
    /// Public: hidden message ids (every app hides these).
    pub fn hidden_events(&self) -> Result<Vec<String>, DsError> {
        let c = self.db.lk();
        let mut q = c.prepare("SELECT event FROM op_hidden ORDER BY at").map_err(dberr)?;
        let rows = q.query_map([], |x| x.get(0)).map_err(dberr)?;
        rows.collect::<Result<_, _>>().map_err(dberr)
    }
    /// Operator: (event, sender, note, when, who), newest first.
    pub fn op_hidden_list(&self, limit: u32) -> Result<Vec<HiddenRow>, DsError> {
        let c = self.db.lk();
        let mut q = c.prepare("SELECT event, sender, note, at, who FROM op_hidden ORDER BY at DESC LIMIT ?1").map_err(dberr)?;
        let rows = q.query_map(params![limit], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get::<_, i64>(3)? as u64, x.get(4)?))).map_err(dberr)?;
        rows.collect::<Result<_, _>>().map_err(dberr)
    }
}

// ---- 계정 상태 · 이의신청 ----
// A paused person asks "why, until when?" and may appeal once at a time.
// Kept: the appeal text and the answer, until 90 days after the decision
// (or the pause ends), then deleted (minimal data).
pub(crate) const APPEAL_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS appeals (user TEXT PRIMARY KEY, text TEXT NOT NULL, at INTEGER NOT NULL, state TEXT NOT NULL, answer TEXT NOT NULL DEFAULT '', decided INTEGER NOT NULL DEFAULT 0, who TEXT NOT NULL DEFAULT '');
";
pub const APPEAL_KEEP_SECS: u64 = 90 * 86400;

#[derive(Clone, Debug)]
pub struct AppealRow {
    pub user: String,
    pub text: String,
    pub at: u64,
    pub state: String,
    pub answer: String,
    pub decided: u64,
    pub who: String,
}

impl Ds {
    fn appeal_row(c: &rusqlite::Connection, user: &str) -> Option<AppealRow> {
        c.query_row("SELECT user, text, at, state, answer, decided, who FROM appeals WHERE user = ?1", params![user], |x| {
            Ok(AppealRow {
                user: x.get(0)?,
                text: x.get(1)?,
                at: x.get::<_, i64>(2)? as u64,
                state: x.get(3)?,
                answer: x.get(4)?,
                decided: x.get::<_, i64>(5)? as u64,
                who: x.get(6)?,
            })
        })
        .optional()
        .ok()
        .flatten()
    }

    /// Phone: my standing, optionally sending an appeal.
    pub fn standing(&self, r: burumy_mls_proto::Standing) -> Result<burumy_mls_proto::StandingOk, DsError> {
        use burumy_mls_proto::*;
        Self::fresh(r.ts)?;
        let uik = self.uik_of(&r.user).ok_or(DsError::NotFound)?;
        self.verify(&uik, &standing_sig_text(&r.user, r.appeal.as_deref(), r.ts), &r.sig)?;
        let now = now_secs();
        let paused = self.suspension(&r.user);
        {
            let c = self.db.lk();
            c.execute("DELETE FROM appeals WHERE decided > 0 AND decided < ?1", params![now.saturating_sub(APPEAL_KEEP_SECS) as i64]).map_err(dberr)?;
        }
        if let Some(text) = &r.appeal {
            let text = text.trim();
            let n = text.chars().count();
            if !(APPEAL_MIN_CHARS..=APPEAL_MAX_CHARS).contains(&n) || text.chars().any(|ch| ch.is_control() && ch != '\n') {
                return Err(DsError::Bad("appeal length"));
            }
            // Only a paused account appeals.
            if paused.is_none() {
                return Err(DsError::Forbidden);
            }
            let c = self.db.lk();
            match Self::appeal_row(&c, &r.user) {
                Some(a) if a.state == "open" => return Err(DsError::Conflict(0)),
                Some(a) if a.state == "rejected" && now < a.decided + APPEAL_AGAIN_SECS => return Err(DsError::TooMany),
                _ => {}
            }
            if c.query_row("SELECT COUNT(*) FROM appeals WHERE state = 'open'", [], |x| x.get::<_, i64>(0)).map_err(dberr)? >= 100_000 {
                return Err(DsError::Full);
            }
            c.execute(
                "INSERT INTO appeals (user, text, at, state) VALUES (?1, ?2, ?3, 'open') ON CONFLICT (user) DO UPDATE SET text = excluded.text, at = excluded.at, state = 'open', answer = '', decided = 0, who = ''",
                params![r.user, text, now as i64],
            )
            .map_err(dberr)?;
        }
        let c = self.db.lk();
        let a = Self::appeal_row(&c, &r.user);
        let (until, why) = paused.clone().unwrap_or((0, String::new()));
        let appeal_after = match &a {
            Some(a) if a.state == "rejected" => (a.decided + APPEAL_AGAIN_SECS).max(now) - now + now,
            _ => 0,
        };
        Ok(StandingOk {
            paused: paused.is_some(),
            until,
            why,
            appeal: a.as_ref().map(|a| a.state.clone()).unwrap_or_default(),
            answer: a.as_ref().map(|a| a.answer.clone()).unwrap_or_default(),
            appeal_after: if appeal_after <= now { 0 } else { appeal_after },
        })
    }

    /// Operator: appeals, open first then recent decisions.
    pub fn appeals(&self) -> Result<Vec<AppealRow>, DsError> {
        let c = self.db.lk();
        let mut q = c
            .prepare("SELECT user FROM appeals ORDER BY (state = 'open') DESC, CASE WHEN state = 'open' THEN at ELSE -decided END LIMIT 300")
            .map_err(dberr)?;
        let users: Vec<String> = q.query_map([], |x| x.get(0)).map_err(dberr)?.collect::<Result<_, _>>().map_err(dberr)?;
        Ok(users.iter().filter_map(|u| Self::appeal_row(&c, u)).collect())
    }

    /// Operator: answer an open appeal. `state` = accepted / rejected /
    /// shortened (the pause itself is changed by the caller).
    pub fn appeal_decide(&self, user: &str, state: &str, answer: &str, who: &str) -> Result<(), DsError> {
        if !matches!(state, "accepted" | "rejected" | "shortened") {
            return Err(DsError::Bad("state"));
        }
        let c = self.db.lk();
        let n = c
            .execute(
                "UPDATE appeals SET state = ?2, answer = ?3, decided = ?4, who = ?5 WHERE user = ?1 AND state = 'open'",
                params![user, state, answer, now_secs() as i64, who],
            )
            .map_err(dberr)?;
        if n == 0 {
            return Err(DsError::NotFound);
        }
        Self::log_op_by(&c, who, "appeal", &format!("{user} -> {state}"))
    }

    pub fn appeal_open(&self, user: &str) -> bool {
        Self::appeal_row(&self.db.lk(), user).is_some_and(|a| a.state == "open")
    }
}

// ---- 운영자: 채널·공개 그룹 내리기, 계정 지우기, 아이디 찾아보기 ----
// What the server can reach (end-to-end: never the chats themselves):
// - a public channel / group = its address (name, join card, search entry,
//   web page). Taking it down removes all of that, and blocks the name and
//   the address key from coming back. People already inside keep their
//   chat (on their phones, sealed); nobody new can find or join it.
// - a private group: the server doesn't know it exists (by design). Its
//   members can be paused; reported messages hidden.
// - an account: everything the server keeps for the ID goes (like the
//   person deleting it), the ID is held a year (or for good).
pub(crate) const ADDR_BAN_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS addr_banned (v TEXT PRIMARY KEY, until INTEGER NOT NULL, why TEXT NOT NULL, at INTEGER NOT NULL, who TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS id_banned (s TEXT PRIMARY KEY, user TEXT NOT NULL, why TEXT NOT NULL, at INTEGER NOT NULL, who TEXT NOT NULL);
";

/// A taken-down name: (name, until (0 = for good), why, when, who).
pub type BannedAddr = (String, u64, String, u64, String);

/// What the server knows about one address (operator view).
#[derive(Clone, Debug)]
pub struct AddrRow {
    pub name: String,
    pub title: String,
    pub about: String,
    pub channel: bool,
    pub members: u64,
    pub at: u64,
}

/// What the server knows about one ID (operator view; no chats, no contacts).
#[derive(Clone, Debug, Default)]
pub struct UserFacts {
    pub exists: bool,
    pub devices: u32,
    pub profile_day: u64,
    pub hidden_id: bool,
    pub closing_at: u64,
    pub held_until: u64,
    pub banned_for_good: bool,
    pub pause: Option<(u64, u64, String)>,
    pub appeal: String,
}

impl Ds {
    /// Operator: public channels / groups whose name, title or about has `q`.
    pub fn op_addrs(&self, q: &str, limit: u32) -> Result<Vec<AddrRow>, DsError> {
        let c = self.db.lk();
        let like = format!("%{}%", q.to_lowercase().replace(['%', '_'], ""));
        let mut st = c
            .prepare("SELECT name, info, members, at FROM addrs WHERE (?1 = '%%' OR lower(name) LIKE ?1 OR search LIKE ?1) ORDER BY members DESC LIMIT ?2")
            .map_err(dberr)?;
        let rows = st
            .query_map(params![like, limit], |x| {
                let info: Option<String> = x.get(1)?;
                let i: serde_json::Value = info.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
                Ok(AddrRow {
                    name: x.get(0)?,
                    title: i["name"].as_str().unwrap_or_default().to_string(),
                    about: i["about"].as_str().unwrap_or_default().to_string(),
                    channel: i["channel"] == true,
                    members: x.get::<_, i64>(2)? as u64,
                    at: x.get::<_, i64>(3)? as u64,
                })
            })
            .map_err(dberr)?;
        rows.collect::<Result<_, _>>().map_err(dberr)
    }

    /// Operator: take a public channel / group down. `days` = how long the
    /// name and key stay blocked (0 = for good).
    pub fn op_addr_takedown(&self, name: &str, days: u64, why: &str, who: &str) -> Result<(), DsError> {
        let c = self.db.lk();
        let owner: Option<Vec<u8>> = c.query_row("SELECT owner_pub FROM addrs WHERE name = ?1", params![name], |x| x.get(0)).optional().map_err(dberr)?;
        let Some(owner) = owner else { return Err(DsError::NotFound) };
        let now = now_secs();
        let until = if days == 0 { 0 } else { now + days * 86400 };
        for v in [name.to_lowercase(), crate::opkey::hex(&owner)] {
            c.execute(
                "INSERT INTO addr_banned (v, until, why, at, who) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT (v) DO UPDATE SET until = excluded.until, why = excluded.why",
                params![v, until as i64, why, now as i64, who],
            )
            .map_err(dberr)?;
        }
        for t in ["addrs", "web_on", "web_posts"] {
            c.execute(&format!("DELETE FROM {t} WHERE name = ?1"), params![name]).map_err(dberr)?;
        }
        Self::log_op_by(&c, who, "address takedown", &format!("{name} ({why}){}", if days == 0 { " for good".into() } else { format!(" {days}d") }))
    }

    /// Operator: names taken down (name or key hex, until, why, when, who).
    pub fn op_addr_banned(&self) -> Result<Vec<BannedAddr>, DsError> {
        let c = self.db.lk();
        c.execute("DELETE FROM addr_banned WHERE until != 0 AND until < ?1", params![now_secs() as i64]).map_err(dberr)?;
        let mut st = c.prepare("SELECT v, until, why, at, who FROM addr_banned WHERE length(v) != 64 ORDER BY at DESC LIMIT 200").map_err(dberr)?;
        let rows = st.query_map([], |x| Ok((x.get(0)?, x.get::<_, i64>(1)? as u64, x.get(2)?, x.get::<_, i64>(3)? as u64, x.get(4)?))).map_err(dberr)?;
        rows.collect::<Result<_, _>>().map_err(dberr)
    }

    /// Operator: let a taken-down name (and its key) be used again.
    pub fn op_addr_unban(&self, name: &str, who: &str) -> Result<(), DsError> {
        let c = self.db.lk();
        let at: Option<i64> = c.query_row("SELECT at FROM addr_banned WHERE v = ?1", params![name.to_lowercase()], |x| x.get(0)).optional().map_err(dberr)?;
        let Some(at) = at else { return Err(DsError::NotFound) };
        // The key row was written in the same moment.
        c.execute("DELETE FROM addr_banned WHERE v = ?1 OR (at = ?2 AND length(v) = 64)", params![name.to_lowercase(), at]).map_err(dberr)?;
        Self::log_op_by(&c, who, "address unban", name)
    }

    /// Operator: delete an account (everything the server keeps; chats on
    /// people's phones are theirs). The ID is held a year, or for good.
    pub fn op_delete_account(&self, user: &str, for_good: bool, why: &str, who: &str) -> Result<(), DsError> {
        if self.uik_of(user).is_none() {
            return Err(DsError::NotFound);
        }
        self.forget_user(user)?;
        let c = self.db.lk();
        c.execute("DELETE FROM suspended WHERE user = ?1", params![user]).map_err(dberr)?;
        c.execute("DELETE FROM appeals WHERE user = ?1", params![user]).map_err(dberr)?;
        if for_good {
            c.execute(
                "INSERT OR REPLACE INTO id_banned (s, user, why, at, who) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![crate::id_skeleton(user), user, why, now_secs() as i64, who],
            )
            .map_err(dberr)?;
            c.execute("UPDATE gone SET until = ?2 WHERE s = ?1", params![crate::id_skeleton(user), i64::MAX]).map_err(dberr)?;
        }
        Self::log_op_by(&c, who, "account delete", &format!("{user} ({why}){}", if for_good { " ID blocked for good" } else { "" }))
    }

    /// Operator: what the server knows about an ID.
    pub fn op_user_facts(&self, user: &str) -> UserFacts {
        let c = self.db.lk();
        let one = |sql: &str| c.query_row(sql, params![user], |x| x.get::<_, i64>(0)).optional().ok().flatten();
        let s = crate::id_skeleton(user);
        let held: Option<i64> = c.query_row("SELECT until FROM gone WHERE s = ?1", params![s], |x| x.get(0)).optional().ok().flatten();
        let banned = c.query_row("SELECT 1 FROM id_banned WHERE s = ?1", params![s], |_| Ok(())).optional().ok().flatten().is_some();
        let f = UserFacts {
            exists: one("SELECT 1 FROM users WHERE user = ?1").is_some(),
            devices: one("SELECT COUNT(*) FROM book WHERE user = ?1").unwrap_or(0) as u32,
            profile_day: one("SELECT ts FROM profiles WHERE user = ?1").unwrap_or(0) as u64,
            hidden_id: one("SELECT 1 FROM hidden WHERE user = ?1").is_some(),
            closing_at: one("SELECT at FROM closing WHERE user = ?1").unwrap_or(0) as u64,
            held_until: held.unwrap_or(0).max(0) as u64,
            banned_for_good: banned,
            pause: None,
            appeal: Self::appeal_row(&c, user).map(|a| a.state).unwrap_or_default(),
        };
        drop(c);
        UserFacts { pause: self.suspension_any(user), ..f }
    }

    pub fn id_banned_for_good(&self, user: &str) -> bool {
        self.db.lk().query_row("SELECT 1 FROM id_banned WHERE s = ?1", params![crate::id_skeleton(user)], |_| Ok(())).optional().ok().flatten().is_some()
    }
}
