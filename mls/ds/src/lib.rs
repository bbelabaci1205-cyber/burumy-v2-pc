// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Burumy delivery server, v0 (SQLite file; `Ds::new()` keeps it in memory).
//!
//! Three jobs, and what each one knows:
//! 1. Mailboxes: random numbers, no owner name. Takes sealed envelopes with a
//!    stamp (token); never learns who sent one or which chat it belongs to.
//! 2. Phone book: user id -> one-time "add me" cards + a first-contact
//!    mailbox. Needed so people can find each other; that is all it links.
//! 3. Change counter: per random chat handle, the epoch number and a hash.
//!    Makes sure only one change per epoch wins. Never sees the change.
use std::{
    sync::Mutex,
};

use rusqlite::{Connection, OptionalExtension, params};

use burumy_mls_proto::*;
use openmls_libcrux_crypto::CryptoProvider;
use openmls_traits::{
    crypto::OpenMlsCrypto,
    random::OpenMlsRand,
    types::{HashType, SignatureScheme},
};

#[cfg(feature = "server")]
pub mod admin;
#[cfg(feature = "server")]
pub mod http;
/// v2's reserved-ID rules, the same file as the v2 name service (Eric
/// 2026-12-02: "v2 규칙 그대로"): 5+ letters, 16 lists of held names.
#[path = "../../../server/trust/src/names.rs"]
pub mod names;
pub mod opdemo;
pub mod opkey;
pub mod oppage;
mod opmore;
mod optrust;
pub mod opstats;
pub mod ops;
pub mod totp;
#[cfg(feature = "server")]
pub mod ohttp_gw;
#[cfg(feature = "server")]
pub mod relay;
#[cfg(feature = "server")]
pub mod wake;

/// Most envelopes one mailbox holds before it refuses more (v0 limit).
pub const MAX_QUEUE_LEN: usize = 10_000;
/// Most bytes one mailbox holds (step 13: a stranger who knows a first-
/// contact mailbox can't make the server keep gigabytes for it; chat
/// letters are small, files go to the media store).
pub const MAX_QUEUE_BYTES: i64 = 64 * 1024 * 1024;
/// First-contact mailboxes (in the phone book: anyone can drop letters
/// there) are much smaller, so a stranger can't make a phone download
/// 64 MB of junk (실전 시험 2026-12-02). Real use: welcome letters, each
/// at most ~200 KB (bigger ones go through the file store).
pub const MAX_INTRO_BYTES: i64 = 8 * 1024 * 1024;
pub const MAX_INTRO_LEN: usize = 500;
/// Most cards one phone can leave in the phone book.
pub const MAX_KEY_PACKAGES: usize = 100;
/// Most phones one person can have in the phone book (step 13: keeps
/// "add this person" and its answer a sane size).
pub const MAX_DEVICES: i64 = 50;
/// One fetch answer stops growing past this many bytes (at least one item
/// always comes). Phones ask again until nothing is left, so a mailbox or
/// feed full of big letters never makes one huge answer.
pub const MAX_PAGE_BYTES: usize = 4 * 1024 * 1024;

/// A lock that keeps working after a panic elsewhere. With plain
/// `lock().unwrap()`, one request that panicked while holding the database
/// would make every later request panic too (the whole server down). SQLite
/// rolls back the unfinished change itself.
trait Lk<T> {
    fn lk(&self) -> std::sync::MutexGuard<'_, T>;
}
impl<T> Lk<T> for Mutex<T> {
    fn lk(&self) -> std::sync::MutexGuard<'_, T> {
        self.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Rows of (seq, blob) cut at MAX_PAGE_BYTES.
fn page(rows: impl Iterator<Item = rusqlite::Result<Envelope>>) -> Result<Vec<Envelope>, DsError> {
    let mut out = vec![];
    let mut bytes = 0;
    for r in rows {
        let e = r.map_err(dberr)?;
        bytes += e.blob.len();
        out.push(e);
        if bytes >= MAX_PAGE_BYTES {
            break;
        }
    }
    Ok(out)
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum DsError {
    #[error("bad request: {0}")]
    Bad(&'static str),
    #[error("not allowed")]
    Forbidden,
    #[error("not found")]
    NotFound,
    /// Someone else's change already took this epoch.
    #[error("epoch moved on to {0}")]
    Conflict(u64),
    #[error("full")]
    Full,
    /// Too many lookups of this person in a short time.
    #[error("too many requests")]
    TooMany,
    /// Log-in by password locked after too many wrong tries.
    #[error("locked")]
    Locked,
}

/// Phone-book lookups of one person allowed per window (every lookup
/// uses up one of their phones' join cards, and lists their phones).
pub const CLAIMS_PER_USER: u32 = 30;
/// An upload not finished within this long is dropped (its space was
/// never counted; this just tidies the reservation).
pub const UNFINISHED_UPLOAD_SECS: u64 = 24 * 3600;
/// Photos, videos, files: kept 1 year (Eric 12-03, matches '1 year free
/// storage' at launch). Letters: 30 days. Channel posts: until deleted.
pub const MEDIA_KEEP_SECS: u64 = 365 * 24 * 3600;
pub const CLAIM_WINDOW_SECS: u64 = 600;

pub struct Ds {
    crypto: CryptoProvider,
    db: Mutex<Connection>,
    /// Media space promised so far may not pass this (bytes).
    media_limit: u64,
    /// Wake-ups waiting to go to the push gateway (main.rs sends them).
    wakes_out: Mutex<Vec<Vec<u8>>>,
    /// When each mailbox last woke its phone (memory only, Eric 12-03: a
    /// warrant must not find "when a stranger last wrote to this ID").
    wake_last: Mutex<std::collections::HashMap<Vec<u8>, u64>>,
    /// Newest profile write per user (memory only; the database keeps
    /// only the day, Eric 12-03).
    profile_last: Mutex<std::collections::HashMap<String, u64>>,
    /// Wrong password tries per ID in a row (memory only, Eric 12-03: no
    /// record of failed log-ins for a warrant to find; a restart starts
    /// the count again, which only an operator can cause).
    login_fails: Mutex<std::collections::HashMap<String, u32>>,
    /// Lookups per person in the current window (memory only, no requester
    /// kept): stops draining someone's join cards and watching their phones.
    claims: Mutex<std::collections::HashMap<String, (u64, u32)>>,
    claims_max: u32,
    /// Identity tokens for small services: token -> (user, until). Memory
    /// only (a restart just means asking again).
    id_tokens: Mutex<std::collections::HashMap<String, (String, u64)>>,
    /// Names held back besides our own words (BURUMY_DS_RESERVED: a file,
    /// one name per line, e.g. brands until their owner comes).
    reserved: Vec<String>,
    /// New accounts this hour: (hour, all, per network address). Memory
    /// only; the address is the one the TLS proxy saw, never stored.
    signups: Mutex<(u64, u32, std::collections::HashMap<String, u32>)>,
    /// The in-page test world: any name, no sign-up limits.
    test_world: std::sync::atomic::AtomicBool,
    /// v2's ID rules (5+ letters, held lists). On unless
    /// BURUMY_DS_ID_RULES=off (the older tests here use short IDs like
    /// "bob"; mls/.cargo/config.toml turns it off for `cargo test`).
    id_rules: std::sync::atomic::AtomicBool,
    /// New accounts per hour in all (BURUMY_DS_SIGNUPS_PER_HOUR, default
    /// SIGNUPS_PER_HOUR). 실전 시험 2026-12-02: 12 network addresses use up
    /// 60 and stop every real newcomer for the rest of the hour; set it to
    /// what launch traffic needs.
    signups_per_hour: u32,
    /// Views counted this hour per (network address, post). Memory only,
    /// like `signups`: one address can't push a post's count up by more
    /// than VIEWS_PER_ADDRESS (실전 시험 2026-12-02: 1000 calls = +1000).
    views: Mutex<(u64, std::collections::HashMap<(String, Vec<u8>, u64), u32>)>,
    /// Server secret for password hardening (`login_oprf`). Real server: a
    /// key file OUTSIDE the database (BURUMY_DS_LOGIN_KEY_FILE), so a copy
    /// of the database alone can't be used to test passwords. Tests and
    /// the in-page world keep it in the database (`secrets`).
    oprf_seed: Mutex<Vec<u8>>,
    /// Call-ticket key seed (`call_tickets`). Kept in the database: a copy
    /// could only make tickets, never tie a ticket to a person.
    call_seed: Vec<u8>,
    /// Tickets given today per person: (day, user -> count). Memory only.
    call_given: Mutex<(u64, std::collections::HashMap<String, u32>)>,
    /// Channel day passes given per (user, day): (today, map). Memory only.
    pass_given: Mutex<(u64, std::collections::HashMap<(String, u64), u32>)>,
    /// Invite passes given today per person: (today, user -> count).
    /// Memory only.
    invite_given: Mutex<(u64, std::collections::HashMap<String, u32>)>,
    /// 하루 초대 200명: claims need an invite pass or the person's own ask.
    /// On unless BURUMY_DS_INVITE_RULES=off (mls/.cargo/config.toml, for
    /// the older tests) or the in-page test world.
    invite_rules: std::sync::atomic::AtomicBool,
    /// Comments written per pass today: (today, pass -> count). Memory only.
    pass_comments: Mutex<(u64, std::collections::HashMap<Vec<u8>, u32>)>,
    /// Real server: refuse push tokens that are not sealed to the wake
    /// opener (an app built without BURUMY_WAKE_PUB would otherwise leave
    /// the same token on every mailbox of a phone, linking them).
    refuse_plain_wakes: std::sync::atomic::AtomicBool,
}

/// Views of one post one network address can add per hour (a family or a
/// office behind one address still counts; a script can't inflate).
pub const VIEWS_PER_ADDRESS: u32 = 8;
const PASS_VIEW: i64 = 0;
const PASS_REACT: i64 = 1;
/// Most (address, post) pairs remembered per hour; past it, new views from
/// unseen pairs are not counted until the hour turns.
const VIEWS_REMEMBERED: usize = 500_000;

/// New accounts per hour from one network address, and in all.
pub const SIGNUPS_PER_ADDRESS: u32 = 5;
pub const SIGNUPS_PER_HOUR: u32 = 60;
/// Identity tokens one person may hold at once (newest kept).
pub const ID_TOKENS_PER_USER: usize = 5;

/// The v2 lists (server/trust/reserved/README.md); an earlier list wins.
const LISTS: &[(&str, &str)] = &[
    ("system", include_str!("../../../server/trust/reserved/00-system.txt")),
    ("government", include_str!("../../../server/trust/reserved/10-government.txt")),
    ("countries", include_str!("../../../server/trust/reserved/11-countries.txt")),
    ("cities", include_str!("../../../server/trust/reserved/12-cities.txt")),
    ("global-companies", include_str!("../../../server/trust/reserved/20-global-companies.txt")),
    ("korea-companies", include_str!("../../../server/trust/reserved/21-korea-companies.txt")),
    ("websites-apps", include_str!("../../../server/trust/reserved/22-websites-apps.txt")),
    ("media", include_str!("../../../server/trust/reserved/24-media.txt")),
    ("finance-crypto", include_str!("../../../server/trust/reserved/25-finance-crypto.txt")),
    ("celebrities-global", include_str!("../../../server/trust/reserved/30-celebrities-global.txt")),
    ("celebrities-korea", include_str!("../../../server/trust/reserved/31-celebrities-korea.txt")),
    ("creators-channels", include_str!("../../../server/trust/reserved/32-creators-channels.txt")),
    ("sports", include_str!("../../../server/trust/reserved/40-sports.txt")),
    ("games-esports", include_str!("../../../server/trust/reserved/41-games.txt")),
    ("premium-words", include_str!("../../../server/trust/reserved/50-premium-words.txt")),
    ("hangul", include_str!("../../../server/trust/reserved/51-hangul.txt")),
];

/// The lists plus BURUMY_DS_RESERVED (held for their owner), read once.
fn held() -> &'static names::Reserved {
    static L: std::sync::OnceLock<names::Reserved> = std::sync::OnceLock::new();
    L.get_or_init(|| {
        let mut r = names::Reserved::parse(LISTS);
        for n in reserved_list() {
            r.add(&n, names::Claim::Owner, "operator", true);
        }
        r
    })
}

/// The v2 verdict for an ID: our words, held lists, 4 letters or fewer,
/// short number IDs and one repeated letter.
pub fn id_verdict(id: &str) -> names::Verdict {
    names::check(id, None, held(), &[])
}

/// BURUMY_DS_RESERVED: a file with one held-back name per line.
fn reserved_list() -> Vec<String> {
    std::env::var("BURUMY_DS_RESERVED")
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|t| t.lines().map(|l| l.trim().to_ascii_lowercase().replace(['.', '_', '-'], "")).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default()
}

/// What an ID looks like to a person in a hurry (실전 시험 2026-12-02):
/// "minji.kim", "minjikim", "minji_kim", "m1nji.kim" and "rninji.kirn"
/// all read as the same person. Only one ID per look is handed out.
pub fn id_skeleton(id: &str) -> String {
    let s: String = id
        .to_ascii_lowercase()
        .chars()
        .filter(|c| !matches!(c, '.' | '_' | '-'))
        .map(|c| match c {
            '0' => 'o',
            '1' | 'i' | '|' => 'l',
            '3' => 'e',
            '4' => 'a',
            '5' => 's',
            '8' => 'b',
            c => c,
        })
        .collect();
    s.replace("rn", "m").replace("vv", "w")
}

/// Our own words also when written with digits (adm1n, supp0rt, 0fficial,
/// bururny).
fn reserved_lookalike(id: &str, extra: &[String]) -> bool {
    let bare: String = id.to_ascii_lowercase().chars().filter(|c| !matches!(c, '.' | '_' | '-')).collect();
    let digits = |one: char| -> String {
        bare.chars()
            .map(|c| match c {
                '0' => 'o',
                '1' => one,
                '3' => 'e',
                '4' => 'a',
                '5' => 's',
                '8' => 'b',
                c => c,
            })
            .collect::<String>()
            .replace("rn", "m")
            .replace("vv", "w")
    };
    [digits('i'), digits('l')].iter().any(|v| burumy_mls_proto::name_reserved(v, extra))
}

pub fn now_secs() -> u64 {
    web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Default for Ds {
    fn default() -> Self {
        Self::new()
    }
}

const SCHEMA: &str = "
PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA secure_delete=ON;
CREATE TABLE IF NOT EXISTS queues (qid BLOB PRIMARY KEY, auth_pub BLOB NOT NULL, token_hash BLOB NOT NULL, next_seq INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS items (qid BLOB NOT NULL, seq INTEGER NOT NULL, blob BLOB NOT NULL, at INTEGER NOT NULL, PRIMARY KEY (qid, seq));
CREATE TABLE IF NOT EXISTS users (user TEXT PRIMARY KEY, uik BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS book (user TEXT NOT NULL, device TEXT NOT NULL, sign_pub BLOB NOT NULL, intro TEXT NOT NULL, PRIMARY KEY (user, device));
CREATE TABLE IF NOT EXISTS cards (n INTEGER PRIMARY KEY AUTOINCREMENT, user TEXT NOT NULL, device TEXT NOT NULL, kp BLOB NOT NULL);
CREATE INDEX IF NOT EXISTS cards_ud ON cards (user, device, n);
CREATE TABLE IF NOT EXISTS backups (slot BLOB PRIMARY KEY, token_hash BLOB NOT NULL, blob BLOB NOT NULL, at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS logins (user TEXT NOT NULL, verifier BLOB NOT NULL, blob BLOB NOT NULL, PRIMARY KEY (user, verifier));
CREATE TABLE IF NOT EXISTS login_tries (user TEXT PRIMARY KEY, fails INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS seqs (gh BLOB PRIMARY KEY, epoch INTEGER NOT NULL, key_hash BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS reports (n INTEGER PRIMARY KEY AUTOINCREMENT, blob BLOB NOT NULL, at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS addrs (name TEXT PRIMARY KEY, owner_pub BLOB NOT NULL, card BLOB NOT NULL, info TEXT, search TEXT, members INTEGER NOT NULL DEFAULT 0, at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS web_on (name TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS web_posts (name TEXT NOT NULL, id TEXT NOT NULL, text TEXT NOT NULL, ts INTEGER NOT NULL, photo BLOB, PRIMARY KEY (name, id));
CREATE TABLE IF NOT EXISTS wakes (qid BLOB PRIMARY KEY, wake BLOB NOT NULL, last INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS profiles (user TEXT PRIMARY KEY, blob BLOB NOT NULL, ts INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS feeds (id BLOB PRIMARY KEY, write_pub BLOB NOT NULL, next_seq INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS feed_items (id BLOB NOT NULL, seq INTEGER NOT NULL, blob BLOB NOT NULL, at INTEGER NOT NULL, views INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (id, seq));
CREATE TABLE IF NOT EXISTS feed_comments (id BLOB NOT NULL, seq INTEGER NOT NULL, n INTEGER NOT NULL, slot BLOB NOT NULL, blob BLOB NOT NULL, PRIMARY KEY (id, seq, n));
CREATE TABLE IF NOT EXISTS feed_reacts (id BLOB NOT NULL, seq INTEGER NOT NULL, slot BLOB NOT NULL, blob BLOB NOT NULL, n INTEGER NOT NULL, PRIMARY KEY (id, seq, slot));
CREATE TABLE IF NOT EXISTS blobs (id BLOB PRIMARY KEY, token_hash BLOB NOT NULL, chunks INTEGER NOT NULL, at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS chunks (id BLOB NOT NULL, idx INTEGER NOT NULL, data BLOB NOT NULL, PRIMARY KEY (id, idx));
CREATE TABLE IF NOT EXISTS skels (s TEXT PRIMARY KEY, user TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS intro_qids (qid BLOB PRIMARY KEY);
CREATE TABLE IF NOT EXISTS gone (s TEXT PRIMARY KEY, until INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS closing (user TEXT PRIMARY KEY, at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS secrets (name TEXT PRIMARY KEY, v BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS spent (t BLOB PRIMARY KEY, at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS hidden (user TEXT PRIMARY KEY, find BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS inv_spent (t BLOB PRIMARY KEY, day INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS suspended (user TEXT PRIMARY KEY, until INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS op_log (n INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, what TEXT NOT NULL, target TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS pass_uses (p BLOB NOT NULL, what INTEGER NOT NULL, id BLOB NOT NULL, seq INTEGER NOT NULL, day INTEGER NOT NULL, x BLOB NOT NULL DEFAULT x'', PRIMARY KEY (p, what, id, seq));
";

/// Random for the ticket proofs from the server's own crypto (works in
/// the browser test world too, no OS random crate needed).
struct DsRng<'a>(&'a CryptoProvider);
impl rand_core_06::RngCore for DsRng<'_> {
    fn next_u32(&mut self) -> u32 {
        let mut b = [0u8; 4];
        self.fill_bytes(&mut b);
        u32::from_le_bytes(b)
    }
    fn next_u64(&mut self) -> u64 {
        let mut b = [0u8; 8];
        self.fill_bytes(&mut b);
        u64::from_le_bytes(b)
    }
    fn fill_bytes(&mut self, d: &mut [u8]) {
        let v = self.0.random_vec(d.len()).expect("rng");
        d.copy_from_slice(&v);
    }
    fn try_fill_bytes(&mut self, d: &mut [u8]) -> Result<(), rand_core_06::Error> {
        self.fill_bytes(d);
        Ok(())
    }
}
impl rand_core_06::CryptoRng for DsRng<'_> {}

fn dberr(_: rusqlite::Error) -> DsError {
    DsError::Bad("storage")
}

impl Ds {
    /// Server that keeps nothing after it stops (tests).
    pub fn new() -> Self {
        Self::with(Connection::open_in_memory().expect("sqlite"))
    }
    /// Server that keeps its data in a SQLite file.
    pub fn open(path: &std::path::Path) -> rusqlite::Result<Self> {
        let ds = Self::with(Connection::open(path)?);
        // The password-hardening secret lives in its own file, never in
        // the database (BURUMY_DS_LOGIN_KEY_FILE; default <db>.login-key,
        // made on first start with mode 600; keep it off database backups).
        let kf = std::env::var("BURUMY_DS_LOGIN_KEY_FILE").map(std::path::PathBuf::from).unwrap_or_else(|_| {
            let mut p = path.as_os_str().to_owned();
            p.push(".login-key");
            p.into()
        });
        let seed = match std::fs::read(&kf) {
            Ok(k) if k.len() == 32 => k,
            Ok(_) => panic!("login key file {} is not 32 bytes", kf.display()),
            Err(_) => {
                let k = ds.crypto.random_vec(32).expect("rng");
                write_secret_file(&kf, &k).expect("write login key file");
                k
            }
        };
        *ds.oprf_seed.lk() = seed;
        ds.db.lk().execute("DELETE FROM secrets WHERE name = 'oprf'", []).ok();
        Ok(ds)
    }
    /// Refuse unsealed push tokens (main.rs turns this on).
    pub fn refuse_plain_wakes(&self, on: bool) {
        self.refuse_plain_wakes.store(on, std::sync::atomic::Ordering::Relaxed);
    }
    /// The whole server as bytes (the in-browser test server keeps itself
    /// in the page's storage). Memory-only counters are not included.
    pub fn export(&self) -> Result<Vec<u8>, DsError> {
        Ok(self.db.lk().serialize("main").map_err(dberr)?.to_vec())
    }
    /// Grows with every change: save only when needed.
    pub fn change_count(&self) -> u64 {
        self.db.lk().total_changes()
    }
    /// How many sealed backups (recovery and history pieces) are kept.
    pub fn backup_rows(&self) -> Result<u64, DsError> {
        self.db.lk().query_row("SELECT COUNT(*) FROM backups", [], |r| r.get::<_, i64>(0)).map(|n| n as u64).map_err(dberr)
    }
    /// A server (in memory) from `export` bytes.
    pub fn import(bytes: &[u8]) -> rusqlite::Result<Self> {
        let mut c = Connection::open_in_memory()?;
        c.deserialize_read_exact("main", bytes, bytes.len(), false)?;
        Ok(Self::with(c))
    }
    fn with(c: Connection) -> Self {
        c.execute_batch(SCHEMA).expect("schema");
        c.execute_batch(ops::OPS_SCHEMA).expect("schema");
        c.execute_batch(ops::HIDE_SCHEMA).expect("schema");
        c.execute_batch(ops::APPEAL_SCHEMA).expect("schema");
        c.execute_batch(ops::ADDR_BAN_SCHEMA).expect("schema");
        c.execute_batch(opstats::STATS_SCHEMA).expect("schema");
        // Who did it (admin page with named operators, 2026-12-04) and why
        // an account was paused (fails harmlessly when present).
        let _ = c.execute("ALTER TABLE op_log ADD COLUMN who TEXT NOT NULL DEFAULT ''", []);
        let _ = c.execute("ALTER TABLE suspended ADD COLUMN why TEXT NOT NULL DEFAULT ''", []);
        // A pause booked ahead (starts later; 0 = at once).
        let _ = c.execute("ALTER TABLE suspended ADD COLUMN start INTEGER NOT NULL DEFAULT 0", []);
        // Databases from before view counts (fails harmlessly when present).
        let _ = c.execute("ALTER TABLE feed_items ADD COLUMN views INTEGER NOT NULL DEFAULT 0", []);
        // Older databases: drop what the server no longer keeps (Eric 12-03).
        let _ = c.execute_batch(
            "DELETE FROM login_tries WHERE fails >= 0; UPDATE wakes SET last = 0 WHERE last <> 0;
             UPDATE profiles SET ts = ts / 86400 * 86400 WHERE ts % 86400 <> 0;
             UPDATE items SET at = at / 3600 * 3600 WHERE at % 3600 <> 0 AND qid IN (SELECT qid FROM intro_qids);",
        );
        // Look-alike guard for accounts made before it existed.
        let users: Vec<String> = c
            .prepare("SELECT user FROM users WHERE user NOT IN (SELECT user FROM skels)")
            .and_then(|mut st| st.query_map([], |x| x.get(0))?.collect())
            .unwrap_or_default();
        for u in users {
            let _ = c.execute("INSERT OR IGNORE INTO skels (s, user) VALUES (?1, ?2)", params![id_skeleton(&u), u]);
        }
        let crypto = CryptoProvider::new().expect("crypto");
        let seed: Vec<u8> = match c.query_row("SELECT v FROM secrets WHERE name = 'oprf'", [], |x| x.get(0)).optional().ok().flatten() {
            Some(k) => k,
            None => {
                let k = crypto.random_vec(32).expect("rng");
                let _ = c.execute("INSERT INTO secrets (name, v) VALUES ('oprf', ?1)", params![k]);
                k
            }
        };
        let call_seed: Vec<u8> = match c.query_row("SELECT v FROM secrets WHERE name = 'call'", [], |x| x.get(0)).optional().ok().flatten() {
            Some(k) => k,
            None => {
                let k = crypto.random_vec(32).expect("rng");
                let _ = c.execute("INSERT INTO secrets (name, v) VALUES ('call', ?1)", params![k]);
                k
            }
        };
        Self { crypto, db: Mutex::new(c), media_limit: 100 << 30,
            oprf_seed: Mutex::new(seed),
            call_seed,
            call_given: Mutex::new(Default::default()),
            pass_given: Mutex::new(Default::default()),
            pass_comments: Mutex::new(Default::default()),
            invite_given: Mutex::new(Default::default()),
            invite_rules: std::sync::atomic::AtomicBool::new(std::env::var("BURUMY_DS_INVITE_RULES").map(|v| v != "off").unwrap_or(true)),
            refuse_plain_wakes: Default::default(),
            wakes_out: Mutex::new(vec![]),
            wake_last: Mutex::new(Default::default()),
            profile_last: Mutex::new(Default::default()),
            login_fails: Mutex::new(Default::default()),
            claims: Mutex::new(Default::default()),
            claims_max: CLAIMS_PER_USER,
            id_tokens: Mutex::new(Default::default()),
            reserved: reserved_list(),
            signups: Mutex::new(Default::default()),
            views: Mutex::new(Default::default()),
            test_world: Default::default(),
            id_rules: std::sync::atomic::AtomicBool::new(std::env::var("BURUMY_DS_ID_RULES").map(|v| v != "off").unwrap_or(true)),
            signups_per_hour: std::env::var("BURUMY_DS_SIGNUPS_PER_HOUR").ok().and_then(|v| v.parse().ok()).unwrap_or(SIGNUPS_PER_HOUR),
        }
    }
    /// The in-page test world (friends with names like "burumy", dozens
    /// of sign-ups at once): no name rules, no sign-up limits.
    pub fn test_world(&self) {
        self.test_world.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    /// Turns the invite-pass rule on or off (tests).
    pub fn invite_rules(&self, on: bool) {
        self.invite_rules.store(on, std::sync::atomic::Ordering::Relaxed);
    }
    /// Turns v2's ID rules on or off (tests).
    pub fn id_rules(&self, on: bool) {
        self.id_rules.store(on, std::sync::atomic::Ordering::Relaxed);
    }
    fn v2_held(&self, user: &str) -> bool {
        self.id_rules.load(std::sync::atomic::Ordering::Relaxed) && id_verdict(user) != names::Verdict::Ok
    }
    fn is_test_world(&self) -> bool {
        self.test_world.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// A new account: its ID follows the rules, isn't held back, and the
    /// hour's sign-ups (from this address, and in all) aren't used up.
    fn new_account(&self, user: &str, from: Option<&str>) -> Result<(), DsError> {
        self.new_account_in(&self.db.lk(), user, from)
    }
    /// Same, with the database already held (sign-up keeps it locked).
    fn new_account_in(&self, c: &Connection, user: &str, from: Option<&str>) -> Result<(), DsError> {
        if self.is_test_world() {
            return Ok(());
        }
        if !burumy_mls_proto::user_id_ok(user) {
            return Err(DsError::Bad("id: use a-z, 0-9, . _ - (2-32)"));
        }
        if burumy_mls_proto::name_reserved(user, &self.reserved) || reserved_lookalike(user, &self.reserved) || self.v2_held(user) {
            // 403 (the app says "this ID is held back").
            return Err(DsError::Forbidden);
        }
        // Operator settings (admin page) win over the start-up values.
        use opstats::{count_bump_in, setting_in};
        if setting_in(c, "signups_open").as_deref() == Some("off") {
            count_bump_in(c, "signup_refused");
            return Err(DsError::TooMany);
        }
        let num = |k: &str| setting_in(c, k).and_then(|v| v.parse::<u32>().ok());
        let per_hour = num("signups_per_hour").unwrap_or(self.signups_per_hour);
        let per_addr = num("signups_per_address").unwrap_or(SIGNUPS_PER_ADDRESS);
        let hour = now_secs() / 3600;
        let mut g = self.signups.lk();
        if g.0 != hour {
            *g = (hour, 0, Default::default());
        }
        let by = from.map(|a| g.2.get(a).copied().unwrap_or(0)).unwrap_or(0);
        if g.1 >= per_hour || by >= per_addr {
            drop(g);
            count_bump_in(c, "signup_refused");
            return Err(DsError::TooMany);
        }
        g.1 += 1;
        if let Some(a) = from {
            *g.2.entry(a.to_string()).or_default() += 1;
        }
        drop(g);
        count_bump_in(c, "signup");
        Ok(())
    }
    pub(crate) fn signups_per_hour_default(&self) -> u32 {
        self.signups_per_hour
    }
    /// Change the media space limit (default 100 GB).
    pub fn with_media_limit(mut self, bytes: u64) -> Self {
        self.media_limit = bytes;
        self
    }
    /// Change the lookups-per-person limit (default `CLAIMS_PER_USER`).
    pub fn with_claim_limit(mut self, n: u32) -> Self {
        self.claims_max = n;
        self
    }

    fn count_claim(&self, user: &str) -> Result<(), DsError> {
        let now = now_secs();
        let mut m = self.claims.lk();
        if m.len() > 100_000 {
            m.retain(|_, (start, _)| now < *start + CLAIM_WINDOW_SECS);
        }
        let e = m.entry(user.to_string()).or_insert((now, 0));
        if now >= e.0 + CLAIM_WINDOW_SECS {
            *e = (now, 0);
        }
        if e.1 >= self.claims_max {
            return Err(DsError::TooMany);
        }
        e.1 += 1;
        Ok(())
    }

    fn sha256(&self, b: &[u8]) -> Vec<u8> {
        self.crypto.hash(HashType::Sha2_256, b).expect("sha256")
    }
    fn verify(&self, pk: &[u8], data: &[u8], sig: &[u8]) -> Result<(), DsError> {
        // libcrux panics on wrong sizes (and a panic while the database
        // lock is held would stop the whole server): check first.
        if pk.len() != 32 || sig.len() != 64 {
            return Err(DsError::Forbidden);
        }
        self.crypto
            .verify_signature(SignatureScheme::ED25519, data, pk, sig)
            .map_err(|_| DsError::Forbidden)
    }
    fn fresh(ts: u64) -> Result<(), DsError> {
        if now_secs().abs_diff(ts) > MAX_SKEW_SECS { Err(DsError::Forbidden) } else { Ok(()) }
    }
    fn queue_keys(c: &Connection, qid: &[u8]) -> Result<(Vec<u8>, Vec<u8>), DsError> {
        c.query_row("SELECT auth_pub, token_hash FROM queues WHERE qid = ?1", params![qid], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .map_err(dberr)?
            .ok_or(DsError::NotFound)
    }

    pub fn create_queue(&self, r: CreateQueue) -> Result<CreateQueueOk, DsError> {
        if r.auth_pub.len() != 32 || r.token_hash.len() != 32 {
            return Err(DsError::Bad("key sizes"));
        }
        let qid = self.crypto.random_vec(16).map_err(|_| DsError::Bad("rng"))?;
        self.db
            .lk()
            .execute("INSERT INTO queues (qid, auth_pub, token_hash, next_seq) VALUES (?1, ?2, ?3, 1)", params![qid, r.auth_pub, r.token_hash])
            .map_err(dberr)?;
        Ok(CreateQueueOk { qid })
    }

    pub fn send(&self, r: Send) -> Result<(), DsError> {
        if r.blob.is_empty() || r.blob.len() > MAX_BLOB {
            return Err(DsError::Bad("size"));
        }
        let th = self.sha256(&r.token);
        let mut c = self.db.lk();
        let (_, token_hash) = Self::queue_keys(&c, &r.qid)?;
        if !ct_eq(&token_hash, &th) {
            return Err(DsError::Forbidden);
        }
        let (n, bytes): (i64, i64) = c
            .query_row("SELECT COUNT(*), COALESCE(SUM(LENGTH(blob)), 0) FROM items WHERE qid = ?1", params![r.qid], |x| Ok((x.get(0)?, x.get(1)?)))
            .map_err(dberr)?;
        let intro: bool = c.query_row("SELECT 1 FROM intro_qids WHERE qid = ?1", params![r.qid], |_| Ok(())).optional().map_err(dberr)?.is_some();
        let (max_n, max_b) = if intro { (MAX_INTRO_LEN, MAX_INTRO_BYTES) } else { (MAX_QUEUE_LEN, MAX_QUEUE_BYTES) };
        if n as usize >= max_n || bytes + r.blob.len() as i64 > max_b {
            return Err(DsError::Full);
        }
        let tx = c.transaction().map_err(dberr)?;
        let seq: i64 = tx.query_row("SELECT next_seq FROM queues WHERE qid = ?1", params![r.qid], |x| x.get(0)).map_err(dberr)?;
        tx.execute("UPDATE queues SET next_seq = next_seq + 1 WHERE qid = ?1", params![r.qid]).map_err(dberr)?;
        // First-contact letters (the one mailbox tied to an ID) keep only
        // the hour they came (Eric 12-03); other mailboxes are not tied to
        // anyone and keep the second (phones check message clocks with it).
        let at = if intro { now_secs() / 3600 * 3600 } else { now_secs() };
        tx.execute("INSERT INTO items (qid, seq, blob, at) VALUES (?1, ?2, ?3, ?4)", params![r.qid, seq, r.blob, at as i64])
            .map_err(dberr)?;
        // Wake the phone, at most once per WAKE_GAP_SECS (it fetches
        // everything waiting anyway). The last time lives in memory only.
        let t = now_secs();
        let due = self.wake_last.lk().get(&r.qid).is_none_or(|l| *l + WAKE_GAP_SECS <= t);
        let wake: Option<Vec<u8>> = if due {
            tx.query_row("SELECT wake FROM wakes WHERE qid = ?1", params![r.qid], |x| x.get(0)).optional().map_err(dberr)?
        } else {
            None
        };
        if wake.is_some() {
            self.wake_last.lk().insert(r.qid.clone(), t);
        }
        tx.commit().map_err(dberr)?;
        if let Some(w) = wake {
            self.wakes_out.lk().push(w);
        }
        Ok(())
    }

    /// Set or clear (empty) the wake-up for my mailbox.
    pub fn set_wake(&self, r: QueueWake) -> Result<(), DsError> {
        Self::fresh(r.ts)?;
        if r.wake.len() > MAX_WAKE {
            return Err(DsError::Bad("size"));
        }
        if !r.wake.is_empty() && !r.wake.starts_with(WAKE_MAGIC) && self.refuse_plain_wakes.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(DsError::Bad("wake: seal it to the wake opener"));
        }
        let c = self.db.lk();
        let (auth_pub, _) = Self::queue_keys(&c, &r.qid)?;
        self.verify(&auth_pub, &wake_sig_text(&r.qid, &r.wake, r.ts), &r.sig)?;
        if r.wake.is_empty() {
            c.execute("DELETE FROM wakes WHERE qid = ?1", params![r.qid]).map_err(dberr)?;
        } else {
            c.execute(
                "INSERT INTO wakes (qid, wake, last) VALUES (?1, ?2, 0) ON CONFLICT (qid) DO UPDATE SET wake = excluded.wake",
                params![r.qid, r.wake],
            )
            .map_err(dberr)?;
        }
        Ok(())
    }

    /// Store my sealed profile (only the identity key of `user` may).
    pub fn profile_put(&self, r: ProfilePut) -> Result<(), DsError> {
        Self::fresh(r.ts)?;
        self.not_suspended(&r.user)?;
        if r.blob.is_empty() || r.blob.len() > MAX_PROFILE {
            return Err(DsError::Bad("size"));
        }
        let c = self.db.lk();
        let uik: Vec<u8> = c
            .query_row("SELECT uik FROM users WHERE user = ?1", params![r.user], |x| x.get(0))
            .optional()
            .map_err(dberr)?
            .ok_or(DsError::NotFound)?;
        self.verify(&uik, &profile_sig_text(&r.user, &r.blob, r.ts), &r.sig)?;
        // Older writes can't replace newer ones (replayed requests): the
        // exact time is checked in memory, the database keeps only the day
        // (Eric 12-03: no "last changed at" per ID). Requests are only good
        // for MAX_SKEW_SECS, so a restart opens no real gap.
        {
            let mut last = self.profile_last.lk();
            if last.get(&r.user).is_some_and(|l| r.ts <= *l) {
                return Err(DsError::Conflict(0));
            }
            last.insert(r.user.clone(), r.ts);
        }
        let day = (r.ts / 86400 * 86400) as i64;
        let n = c
            .execute(
                "INSERT INTO profiles (user, blob, ts) VALUES (?1, ?2, ?3)
                 ON CONFLICT (user) DO UPDATE SET blob = excluded.blob, ts = excluded.ts WHERE excluded.ts >= profiles.ts",
                params![r.user, r.blob, day],
            )
            .map_err(dberr)?;
        if n == 0 {
            return Err(DsError::Conflict(0));
        }
        Ok(())
    }

    pub fn profile_get(&self, r: ProfileGet) -> Result<ProfileGetOk, DsError> {
        let c = self.db.lk();
        let blob: Vec<u8> = c
            .query_row("SELECT blob FROM profiles WHERE user = ?1", params![r.user], |x| x.get(0))
            .optional()
            .map_err(dberr)?
            .ok_or(DsError::NotFound)?;
        Ok(ProfileGetOk { blob })
    }

    // ---- channel feeds ----

    pub fn feed_create(&self, r: FeedCreate) -> Result<(), DsError> {
        if r.id.len() != 32 || r.write_pub.len() != 32 {
            return Err(DsError::Bad("sizes"));
        }
        let n = self
            .db
            .lk()
            .execute("INSERT OR IGNORE INTO feeds (id, write_pub, next_seq) VALUES (?1, ?2, 1)", params![r.id, r.write_pub])
            .map_err(dberr)?;
        if n == 0 {
            return Err(DsError::Conflict(0));
        }
        Ok(())
    }

    pub fn feed_post(&self, r: FeedPost) -> Result<u64, DsError> {
        Self::fresh(r.ts)?;
        if r.blob.is_empty() || r.blob.len() > MAX_BLOB {
            return Err(DsError::Bad("size"));
        }
        let mut c = self.db.lk();
        let (wp, seq): (Vec<u8>, i64) = c
            .query_row("SELECT write_pub, next_seq FROM feeds WHERE id = ?1", params![r.id], |x| Ok((x.get(0)?, x.get(1)?)))
            .optional()
            .map_err(dberr)?
            .ok_or(DsError::NotFound)?;
        self.verify(&wp, &feed_post_sig_text(&r.id, &r.blob, r.ts), &r.sig)?;
        let tx = c.transaction().map_err(dberr)?;
        tx.execute("UPDATE feeds SET next_seq = next_seq + 1 WHERE id = ?1", params![r.id]).map_err(dberr)?;
        // Kept with its signature so readers can check it themselves.
        let mut item = r.ts.to_be_bytes().to_vec();
        item.extend_from_slice(&r.sig);
        item.extend_from_slice(&r.blob);
        tx.execute("INSERT INTO feed_items (id, seq, blob, at) VALUES (?1, ?2, ?3, ?4)", params![r.id, seq, item, now_secs() as i64])
            .map_err(dberr)?;
        tx.commit().map_err(dberr)?;
        Ok(seq as u64)
    }

    pub fn feed_read(&self, r: FeedRead) -> Result<FetchOk, DsError> {
        let c = self.db.lk();
        let mut st = c.prepare("SELECT seq, blob FROM feed_items WHERE id = ?1 AND seq > ?2 ORDER BY seq LIMIT 200").map_err(dberr)?;
        let items = page(st.query_map(params![r.id, r.after as i64], |x| Ok(Envelope { seq: x.get::<_, i64>(0)? as u64, blob: x.get(1)?, at: 0 })).map_err(dberr)?)?;
        Ok(FetchOk { items })
    }

    /// One more view of a post. Nothing about the viewer is kept.
    /// A view as the TLS proxy saw it (`from` = network address). Over the
    /// per-address limit the call still answers "ok", it just isn't counted.
    pub fn feed_view_from(&self, r: FeedView, from: Option<&str>) -> Result<(), DsError> {
        // A day pass: one view per pass per post (500명 검수 CH1).
        if let Some(p) = self.check_pass(r.pass.as_ref())? {
            if !self.use_pass(&p, PASS_VIEW, &r.id, r.seq)? {
                return Ok(());
            }
            return self.count_view(r);
        }
        // No pass and no address (through the relay): not counted, else one
        // person could add 1000 views.
        let Some(a) = from else { return Ok(()) };
        {
            let hour = now_secs() / 3600;
            let mut g = self.views.lk();
            if g.0 != hour {
                *g = (hour, Default::default());
            }
            let key = (a.to_string(), r.id.clone(), r.seq);
            let n = g.1.get(&key).copied().unwrap_or(0);
            if n >= VIEWS_PER_ADDRESS || (n == 0 && g.1.len() >= VIEWS_REMEMBERED) {
                return Ok(());
            }
            g.1.insert(key, n + 1);
        }
        self.count_view(r)
    }

    /// A view with no address known (tests, the in-page world): pass rule.
    pub fn feed_view(&self, r: FeedView) -> Result<(), DsError> {
        self.feed_view_from(r, None)
    }

    fn count_view(&self, r: FeedView) -> Result<(), DsError> {
        let n = self
            .db
            .lk()
            .execute("UPDATE feed_items SET views = views + 1 WHERE id = ?1 AND seq = ?2", params![r.id, r.seq as i64])
            .map_err(dberr)?;
        if n == 0 {
            return Err(DsError::NotFound);
        }
        Ok(())
    }

    /// Set, change or take back a reaction. The slot is the hash of the
    /// reacting phone's per-post handle, so only that person can change it.
    fn put_react(&self, r: &FeedReact, slot: &[u8]) -> Result<(), DsError> {
        self.db
            .lk()
            .execute(
                "INSERT INTO feed_reacts (id, seq, slot, blob, n) VALUES (?1, ?2, ?3, ?4, \
                 (SELECT COALESCE(MAX(n), 0) + 1 FROM feed_reacts WHERE id = ?1 AND seq = ?2)) \
                 ON CONFLICT (id, seq, slot) DO UPDATE SET blob = excluded.blob, n = excluded.n",
                params![r.id, r.seq as i64, slot, r.blob],
            )
            .map_err(dberr)?;
        Ok(())
    }

    /// Check a day pass: Some(pass handle) when it is real and of today or
    /// yesterday; None when there is none; refused when it is fake.
    fn check_pass(&self, p: Option<&ChanPass>) -> Result<Option<Vec<u8>>, DsError> {
        let Some(p) = p else { return Ok(None) };
        let today = now_secs() / 86400;
        if p.ticket.len() != 32 || p.output.len() != 64 || !(p.day == today || p.day + 1 == today) {
            return Err(DsError::Forbidden);
        }
        let want = self.pass_server()?.evaluate(&chan_pass_input(p.day, &p.ticket)).map_err(|_| DsError::Forbidden)?;
        if !ct_eq(want.as_slice(), &p.output) {
            return Err(DsError::Forbidden);
        }
        let mut v = p.day.to_be_bytes().to_vec();
        v.extend_from_slice(&p.ticket);
        Ok(Some(self.sha256(&v)))
    }

    /// First use of this pass for (what, post)? Old days are cleared.
    fn use_pass(&self, p: &[u8], what: i64, id: &[u8], seq: u64) -> Result<bool, DsError> {
        Ok(self.use_pass_x(p, what, id, seq, &[])?.0)
    }

    /// (first use, earlier use was with the same `x`).
    fn use_pass_x(&self, p: &[u8], what: i64, id: &[u8], seq: u64, x: &[u8]) -> Result<(bool, bool), DsError> {
        let today = (now_secs() / 86400) as i64;
        let c = self.db.lk();
        c.execute("DELETE FROM pass_uses WHERE day < ?1", params![today - 1]).map_err(dberr)?;
        let n = c
            .execute(
                "INSERT OR IGNORE INTO pass_uses (p, what, id, seq, day, x) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![p, what, id, seq as i64, today, x],
            )
            .map_err(dberr)?;
        if n == 1 {
            return Ok((true, true));
        }
        let old: Vec<u8> = c
            .query_row("SELECT x FROM pass_uses WHERE p = ?1 AND what = ?2 AND id = ?3 AND seq = ?4", params![p, what, id, seq as i64], |r| r.get(0))
            .map_err(dberr)?;
        Ok((false, ct_eq(&old, x)))
    }

    fn pass_server(&self) -> Result<voprf::VoprfServer<voprf::Ristretto255>, DsError> {
        voprf::VoprfServer::<voprf::Ristretto255>::new_from_seed(&self.call_seed, b"burumy channel passes v1").map_err(|_| DsError::Bad("key"))
    }

    /// Blind-sign day passes for a signed-in user (PASSES_PER_DAY per day).
    pub fn feed_passes(&self, r: FeedPasses) -> Result<FeedPassesOk, DsError> {
        use voprf::{BlindedElement, Group, Ristretto255};
        Self::fresh(r.ts)?;
        self.not_suspended(&r.user)?;
        let today = now_secs() / 86400;
        if r.blinded.is_empty() || r.blinded.len() > PASSES_PER_ASK || r.blinded.iter().any(|b| b.len() != 32) || !(r.day == today || r.day == today + 1) {
            return Err(DsError::Bad("sizes"));
        }
        {
            let c = self.db.lk();
            let uik: Vec<u8> = c
                .query_row("SELECT uik FROM users WHERE user = ?1", params![r.user], |x| x.get(0))
                .optional()
                .map_err(dberr)?
                .ok_or(DsError::NotFound)?;
            self.verify(&uik, &feed_passes_sig_text(&r.user, r.day, &r.blinded, r.ts), &r.sig)?;
        }
        let blinded: Vec<BlindedElement<Ristretto255>> =
            r.blinded.iter().map(|b| BlindedElement::deserialize(b).map_err(|_| DsError::Bad("point"))).collect::<Result<_, _>>()?;
        {
            let mut g = self.pass_given.lk();
            if g.0 != today {
                *g = (today, Default::default());
            }
            let n = g.1.entry((r.user.clone(), r.day)).or_insert(0);
            if *n + blinded.len() as u32 > PASSES_PER_DAY {
                return Err(DsError::TooMany);
            }
            *n += blinded.len() as u32;
        }
        let server = self.pass_server()?;
        let prepared: Vec<_> = server.batch_blind_evaluate_prepare(blinded.iter()).collect();
        let res = server
            .batch_blind_evaluate_finish::<_, _, Vec<_>>(&mut DsRng(&self.crypto), blinded.iter(), &prepared)
            .map_err(|_| DsError::Bad("evaluate"))?;
        Ok(FeedPassesOk {
            public: Ristretto255::serialize_elem(server.get_public_key()).to_vec(),
            evaluated: res.messages.map(|m| m.serialize().to_vec()).collect(),
            proof: res.proof.serialize().to_vec(),
        })
    }

    pub fn feed_react(&self, r: FeedReact) -> Result<(), DsError> {
        if r.handle.len() != 32 || !(r.blob.is_empty() || r.blob.len() == REACT_BLOB) {
            return Err(DsError::Bad("sizes"));
        }
        let slot = self.sha256(&r.handle);
        let c = self.db.lk();
        let exists: Option<i64> = c
            .query_row("SELECT 1 FROM feed_items WHERE id = ?1 AND seq = ?2", params![r.id, r.seq as i64], |x| x.get(0))
            .optional()
            .map_err(dberr)?;
        if exists.is_none() {
            return Err(DsError::NotFound);
        }
        if r.blob.is_empty() {
            c.execute("DELETE FROM feed_reacts WHERE id = ?1 AND seq = ?2 AND slot = ?3", params![r.id, r.seq as i64, slot]).map_err(dberr)?;
        } else {
            // A new reaction needs a day pass, one per pass per post
            // (500명 검수 CH2); changing my own one (same handle) doesn't.
            let had: Option<i64> = c
                .query_row("SELECT 1 FROM feed_reacts WHERE id = ?1 AND seq = ?2 AND slot = ?3", params![r.id, r.seq as i64, slot], |x| x.get(0))
                .optional()
                .map_err(dberr)?;
            if had.is_none() {
                drop(c);
                let p = self.check_pass(r.pass.as_ref())?.ok_or(DsError::Forbidden)?;
                // The same pass may put back its own reaction (same slot)
                // after taking it back, but not add another one.
                if !self.use_pass_x(&p, PASS_REACT, &r.id, r.seq, &slot)?.1 {
                    return Err(DsError::TooMany);
                }
                return self.put_react(&r, &slot);
            }
            // n orders reactions newest first (a change counts as new).
            c.execute(
                "INSERT INTO feed_reacts (id, seq, slot, blob, n) VALUES (?1, ?2, ?3, ?4, \
                 (SELECT COALESCE(MAX(n), 0) + 1 FROM feed_reacts WHERE id = ?1 AND seq = ?2)) \
                 ON CONFLICT (id, seq, slot) DO UPDATE SET blob = excluded.blob, n = excluded.n",
                params![r.id, r.seq as i64, slot, r.blob],
            )
            .map_err(dberr)?;
        }
        Ok(())
    }

    /// A person's public identity key. Not limited per person (it is public
    /// and stays the same): counting lookups let a stranger stop everyone
    /// from adding that person (v3 검수 S1). Fast guessing of ids is limited
    /// per network address in the TLS proxy.
    pub fn uik_get(&self, r: UikGet) -> Result<UikGetOk, DsError> {
        let _ = self.close_due();
        let uik = {
            let c = self.db.lk();
            c.query_row("SELECT uik FROM users WHERE user = ?1", params![r.user], |x| x.get(0))
                .optional()
                .map_err(dberr)?
                .ok_or(DsError::NotFound)?
        };
        let open = self.findable(&r.user, r.find.as_deref())?;
        Ok(UikGetOk { uik, open })
    }

    /// "아이디로 못 찾게" (Eric 2026-12-03): only someone with the person's
    /// find code (their QR / invite link, or a chat shared with them) can
    /// start a chat with them by ID.
    fn findable(&self, user: &str, find: Option<&str>) -> Result<bool, DsError> {
        // Paused by the operator: nobody new can find or add them.
        if self.is_suspended(user)? {
            return Ok(false);
        }
        let c = self.db.lk();
        let want: Option<Vec<u8>> =
            c.query_row("SELECT find FROM hidden WHERE user = ?1", params![user], |x| x.get(0)).optional().map_err(dberr)?;
        Ok(match want {
            None => true,
            Some(w) => find.is_some_and(|f| f.len() <= 100 && ct_eq(&self.sha256(f.as_bytes()), &w)),
        })
    }

    /// Turns hiding on (with the SHA-256 of the find code) or off.
    pub fn dir_hide(&self, r: DirHide) -> Result<(), DsError> {
        Self::fresh(r.ts)?;
        if r.find_hash.as_ref().is_some_and(|h| h.len() != 32) {
            return Err(DsError::Bad("find"));
        }
        let c = self.db.lk();
        let uik: Vec<u8> = c
            .query_row("SELECT uik FROM users WHERE user = ?1", params![r.user], |x| x.get(0))
            .optional()
            .map_err(dberr)?
            .ok_or(DsError::NotFound)?;
        self.verify(&uik, &hide_sig_text(&r.user, r.find_hash.as_deref(), r.ts), &r.sig)?;
        match &r.find_hash {
            Some(h) => c
                .execute("INSERT INTO hidden (user, find) VALUES (?1, ?2) ON CONFLICT (user) DO UPDATE SET find = excluded.find", params![r.user, h])
                .map_err(dberr)?,
            None => c.execute("DELETE FROM hidden WHERE user = ?1", params![r.user]).map_err(dberr)?,
        };
        Ok(())
    }

    // ---- public addresses ----

    pub fn addr_put(&self, r: AddrPut) -> Result<(), DsError> {
        Self::fresh(r.ts)?;
        if !self.is_test_world() && burumy_mls_proto::name_reserved(&r.name, &self.reserved) {
            return Err(DsError::Bad("address: reserved"));
        }
        if !addr_name_ok(&r.name) || r.owner_pub.len() != 32 || r.card.is_empty() || r.card.len() > MAX_ADDR_CARD {
            return Err(DsError::Bad("address"));
        }
        if let Some(i) = &r.info
            && (i.name.len() > 256 || i.about.len() > 1024 || i.photo.len() > MAX_ADDR_PHOTO)
        {
            return Err(DsError::Bad("address info"));
        }
        let c = self.db.lk();
        // Taken down by the operator: the name and the address key stay blocked.
        if c.query_row(
            "SELECT 1 FROM addr_banned WHERE (v = ?1 OR v = ?2) AND (until = 0 OR until > ?3)",
            params![r.name.to_lowercase(), opkey::hex(&r.owner_pub), now_secs() as i64],
            |_| Ok(()),
        )
        .optional()
        .map_err(dberr)?
        .is_some()
        {
            return Err(DsError::Forbidden);
        }
        let owner: Option<Vec<u8>> =
            c.query_row("SELECT owner_pub FROM addrs WHERE name = ?1", params![r.name], |x| x.get(0)).optional().map_err(dberr)?;
        // Taken: only the holder's key may change it (also to a new key).
        self.verify(owner.as_deref().unwrap_or(&r.owner_pub), &addr_put_sig_text(&r), &r.sig)?;
        let info = r.info.as_ref().map(|i| serde_json::to_string(i).unwrap_or_default());
        let members = r.info.as_ref().map_or(0, |i| i.members.min(i64::MAX as u64) as i64);
        // What search matches on: only text a person sees.
        let search = r.info.as_ref().map(|i| format!("{}\n{}\n{}", r.name, i.name, i.about).to_lowercase());
        c.execute(
            "INSERT INTO addrs (name, owner_pub, card, info, search, members, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (name) DO UPDATE SET owner_pub = excluded.owner_pub, card = excluded.card, info = excluded.info,
             search = excluded.search, members = excluded.members, at = excluded.at",
            params![r.name, r.owner_pub, r.card, info, search, members, now_secs() as i64],
        )
        .map_err(dberr)?;
        Ok(())
    }

    pub fn addr_get(&self, r: AddrGet) -> Result<AddrGetOk, DsError> {
        let c = self.db.lk();
        let (card, info, owner_pub): (Vec<u8>, Option<String>, Vec<u8>) = c
            .query_row("SELECT card, info, owner_pub FROM addrs WHERE name = ?1", params![r.name], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))
            .optional()
            .map_err(dberr)?
            .ok_or(DsError::NotFound)?;
        Ok(AddrGetOk { card, info: info.and_then(|i| serde_json::from_str(&i).ok()), owner_pub })
    }

    pub fn addr_del(&self, r: AddrDel) -> Result<(), DsError> {
        Self::fresh(r.ts)?;
        let c = self.db.lk();
        let owner: Vec<u8> =
            c.query_row("SELECT owner_pub FROM addrs WHERE name = ?1", params![r.name], |x| x.get(0)).optional().map_err(dberr)?.ok_or(DsError::NotFound)?;
        self.verify(&owner, &addr_del_sig_text(&r.name, r.ts), &r.sig)?;
        c.execute("DELETE FROM addrs WHERE name = ?1", params![r.name]).map_err(dberr)?;
        c.execute("DELETE FROM web_on WHERE name = ?1", params![r.name]).map_err(dberr)?;
        c.execute("DELETE FROM web_posts WHERE name = ?1", params![r.name]).map_err(dberr)?;
        Ok(())
    }

    /// A public channel's web page (see `AddrWebPut`): only a LISTED
    /// address (public on purpose), changed by its address key.
    pub fn addr_web_put(&self, r: AddrWebPut) -> Result<(), DsError> {
        Self::fresh(r.ts)?;
        if let Some(p) = &r.post
            && (p.id.is_empty() || p.id.len() > 255 || p.text.len() > MAX_WEB_TEXT || p.photo.len() > MAX_WEB_PHOTO)
        {
            return Err(DsError::Bad("web post"));
        }
        if r.drop.len() > MAX_WEB_POSTS || r.drop.iter().any(|d| d.len() > 255) {
            return Err(DsError::Bad("web drop"));
        }
        let c = self.db.lk();
        let (owner, listed): (Vec<u8>, bool) = c
            .query_row("SELECT owner_pub, info IS NOT NULL FROM addrs WHERE name = ?1", params![r.name], |x| Ok((x.get(0)?, x.get(1)?)))
            .optional()
            .map_err(dberr)?
            .ok_or(DsError::NotFound)?;
        self.verify(&owner, &addr_web_sig_text(&r), &r.sig)?;
        if !r.on || !listed {
            // Off (or no longer public): every post goes.
            c.execute("DELETE FROM web_on WHERE name = ?1", params![r.name]).map_err(dberr)?;
            c.execute("DELETE FROM web_posts WHERE name = ?1", params![r.name]).map_err(dberr)?;
            return if r.on { Err(DsError::Bad("web page: address not public")) } else { Ok(()) };
        }
        c.execute("INSERT OR IGNORE INTO web_on (name) VALUES (?1)", params![r.name]).map_err(dberr)?;
        for d in &r.drop {
            c.execute("DELETE FROM web_posts WHERE name = ?1 AND id = ?2", params![r.name, d]).map_err(dberr)?;
        }
        if let Some(p) = &r.post {
            let photo = (!p.photo.is_empty()).then_some(&p.photo);
            c.execute(
                "INSERT INTO web_posts (name, id, text, ts, photo) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (name, id) DO UPDATE SET text = excluded.text, ts = excluded.ts, photo = excluded.photo",
                params![r.name, p.id, p.text, p.ts.min(i64::MAX as u64) as i64, photo],
            )
            .map_err(dberr)?;
            // Keep the newest MAX_WEB_POSTS.
            c.execute(
                "DELETE FROM web_posts WHERE name = ?1 AND id NOT IN (SELECT id FROM web_posts WHERE name = ?1 ORDER BY ts DESC LIMIT ?2)",
                params![r.name, MAX_WEB_POSTS as i64],
            )
            .map_err(dberr)?;
        }
        Ok(())
    }

    pub fn addr_web_get(&self, r: AddrWebGet) -> Result<AddrWebGetOk, DsError> {
        let c = self.db.lk();
        let on: bool = c.query_row("SELECT 1 FROM web_on WHERE name = ?1", params![r.name], |_| Ok(())).optional().map_err(dberr)?.is_some();
        if !on {
            return Ok(AddrWebGetOk { on: false, posts: vec![] });
        }
        let mut st = c
            .prepare("SELECT id, text, ts, photo IS NOT NULL FROM web_posts WHERE name = ?1 ORDER BY ts DESC LIMIT ?2")
            .map_err(dberr)?;
        let posts = st
            .query_map(params![r.name, MAX_WEB_POSTS as i64], |x| {
                Ok(WebPostRow { id: x.get(0)?, text: x.get(1)?, ts: x.get::<_, i64>(2)?.max(0) as u64, has_photo: x.get(3)? })
            })
            .map_err(dberr)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(dberr)?;
        Ok(AddrWebGetOk { on, posts })
    }

    pub fn addr_web_photo(&self, r: AddrWebPhoto) -> Result<AddrWebPhotoOk, DsError> {
        let c = self.db.lk();
        let photo: Option<Vec<u8>> = c
            .query_row("SELECT photo FROM web_posts WHERE name = ?1 AND id = ?2", params![r.name, r.id], |x| x.get(0))
            .optional()
            .map_err(dberr)?
            .flatten();
        photo.map(|photo| AddrWebPhotoOk { photo }).ok_or(DsError::NotFound)
    }

    /// 공개 글 검색: newest matching web page posts of listed addresses.
    pub fn addr_web_search(&self, r: AddrWebSearch) -> Result<AddrWebSearchOk, DsError> {
        let term = r.term.trim().to_lowercase();
        if term.chars().count() < 2 || term.len() > 64 {
            return Ok(AddrWebSearchOk { hits: vec![] });
        }
        let pat = format!("%{}%", term.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let c = self.db.lk();
        let mut q = c
            .prepare(
                "SELECT p.name, a.info, p.id, p.text, p.ts FROM web_posts p
                 JOIN web_on w ON w.name = p.name JOIN addrs a ON a.name = p.name
                 WHERE a.info IS NOT NULL AND lower(p.text) LIKE ?1 ESCAPE '\\'
                 ORDER BY p.ts DESC LIMIT ?2",
            )
            .map_err(dberr)?;
        let rows = q
            .query_map(params![pat, MAX_WEB_HITS as i64], |x| {
                Ok((x.get::<_, String>(0)?, x.get::<_, String>(1)?, x.get::<_, String>(2)?, x.get::<_, String>(3)?, x.get::<_, i64>(4)?))
            })
            .map_err(dberr)?;
        let mut hits = vec![];
        for row in rows {
            let (name, info, id, text, ts) = row.map_err(dberr)?;
            let Ok(info) = serde_json::from_str::<AddrInfo>(&info) else { continue };
            hits.push(WebHit { name, info, id, text, ts: ts.max(0) as u64 });
        }
        Ok(AddrWebSearchOk { hits })
    }

    pub fn addr_web_list(&self, _r: AddrWebList) -> Result<AddrWebListOk, DsError> {
        let c = self.db.lk();
        let mut st = c.prepare("SELECT name FROM web_on ORDER BY name LIMIT 5000").map_err(dberr)?;
        let names = st.query_map([], |x| x.get(0)).map_err(dberr)?.collect::<Result<Vec<String>, _>>().map_err(dberr)?;
        Ok(AddrWebListOk { names })
    }

    /// May this ID be taken (asked while typing, before any account)? The
    /// same answer in the in-page test world, so the preview shows it.
    pub fn name_check(&self, r: NameCheck) -> Result<NameCheckOk, DsError> {
        let id = r.id.trim().trim_start_matches('@').to_ascii_lowercase();
        if id.len() > 64 {
            return Err(DsError::Bad("id: too long"));
        }
        if burumy_mls_proto::name_reserved(&id, &self.reserved) || reserved_lookalike(&id, &self.reserved) {
            return Ok(NameCheckOk { why: "reserved".into(), claim: "system".into() });
        }
        let v = id_verdict(&id);
        if v != names::Verdict::Ok {
            return Ok(NameCheckOk { why: v.code().into(), claim: v.claim().into() });
        }
        // Someone already has it, or an ID that reads the same (실전 시험
        // 2026-12-02: the screen said "free", then sign-up failed at the
        // last step with "this ID is held back"). Who has an ID is already
        // public through /v0/dir/uik, so this tells nothing new.
        let c = self.db.lk();
        let taken: bool = c
            .query_row("SELECT 1 FROM users WHERE user = ?1", params![id], |_| Ok(()))
            .optional()
            .map_err(dberr)?
            .is_some();
        if taken {
            return Ok(NameCheckOk { why: "taken".into(), claim: String::new() });
        }
        if !self.is_test_world() {
            let twin: Option<String> =
                c.query_row("SELECT user FROM skels WHERE s = ?1", params![id_skeleton(&id)], |x| x.get(0)).optional().map_err(dberr)?;
            if twin.is_some() || Self::held_after_delete(&c, &id)? {
                return Ok(NameCheckOk { why: "taken".into(), claim: String::new() });
            }
        }
        Ok(NameCheckOk { why: String::new(), claim: String::new() })
    }

    /// Listed groups/channels whose address, name or description has the
    /// words; biggest first.
    pub fn addr_search(&self, r: AddrSearch) -> Result<AddrSearchOk, DsError> {
        let term = r.term.trim().to_lowercase();
        if term.chars().count() < 2 || term.len() > 64 {
            return Ok(AddrSearchOk { items: vec![] });
        }
        let pat = format!("%{}%", term.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let c = self.db.lk();
        let mut q = c
            .prepare(
                "SELECT name, info, card FROM addrs WHERE search LIKE ?1 ESCAPE '\\'
                 ORDER BY members DESC, name LIMIT ?2",
            )
            .map_err(dberr)?;
        let rows = q
            .query_map(params![pat, r.limit.clamp(1, 50)], |x| Ok((x.get::<_, String>(0)?, x.get::<_, String>(1)?, x.get::<_, Vec<u8>>(2)?)))
            .map_err(dberr)?;
        let mut items = vec![];
        for row in rows {
            let (name, info, card) = row.map_err(dberr)?;
            let Ok(info) = serde_json::from_str::<AddrInfo>(&info) else { continue };
            items.push(AddrHit { name, info, card });
        }
        Ok(AddrSearchOk { items })
    }

    /// The guard's list of listed addresses (see [AddrList]).
    pub fn addr_list(&self, r: AddrList) -> Result<AddrListOk, DsError> {
        let want = std::env::var("BURUMY_GUARD_KEY").unwrap_or_default();
        if want.len() < 24 {
            return Err(DsError::NotFound);
        }
        if !ct_eq(r.key.as_bytes(), want.as_bytes()) {
            return Err(DsError::Forbidden);
        }
        let c = self.db.lk();
        let mut q = c
            .prepare("SELECT name, info, card FROM addrs WHERE info IS NOT NULL AND name > ?1 ORDER BY name LIMIT ?2")
            .map_err(dberr)?;
        let rows = q
            .query_map(params![r.after, r.limit.clamp(1, 500)], |x| Ok((x.get::<_, String>(0)?, x.get::<_, String>(1)?, x.get::<_, Vec<u8>>(2)?)))
            .map_err(dberr)?;
        let mut items = vec![];
        for row in rows {
            let (name, info, card) = row.map_err(dberr)?;
            let Ok(info) = serde_json::from_str::<AddrInfo>(&info) else { continue };
            items.push(AddrHit { name, info, card });
        }
        Ok(AddrListOk { items })
    }

    // ---- identity tokens ----

    /// A short-lived token proving "this is `user`" (signed with their
    /// identity key) to our small services.
    pub fn id_token(&self, r: IdToken) -> Result<IdTokenOk, DsError> {
        Self::fresh(r.ts)?;
        self.not_suspended(&r.user)?;
        let uik = self.uik_of(&r.user).ok_or(DsError::NotFound)?;
        self.verify(&uik, &id_token_sig_text(&r.user, r.ts), &r.sig)?;
        let raw = self.crypto.random_vec(32).map_err(|_| DsError::Bad("random"))?;
        let token: String = raw.iter().map(|b| format!("{b:02x}")).collect();
        let now = now_secs();
        let mut m = self.id_tokens.lk();
        m.retain(|_, (_, until)| *until > now);
        // One person keeps only their newest few (asking a lot can't fill
        // the table for everyone).
        let mut mine: Vec<(String, u64)> = m.iter().filter(|(_, (u, _))| *u == r.user).map(|(t, (_, until))| (t.clone(), *until)).collect();
        if mine.len() >= ID_TOKENS_PER_USER {
            mine.sort_by_key(|(_, until)| *until);
            for (t, _) in &mine[..=mine.len() - ID_TOKENS_PER_USER] {
                m.remove(t);
            }
        }
        if m.len() >= 200_000 {
            return Err(DsError::Full);
        }
        m.insert(token.clone(), (r.user, now + ID_TOKEN_SECS));
        Ok(IdTokenOk { token, expires_in: ID_TOKEN_SECS })
    }

    /// This server's public name (user ids look like @user:<name>):
    /// BURUMY_DS_NAME, default "localhost".
    pub fn name(&self) -> String {
        std::env::var("BURUMY_DS_NAME").unwrap_or_else(|_| "localhost".into())
    }

    /// Who a token belongs to (None: unknown or expired).
    pub fn id_user(&self, token: &str) -> Option<String> {
        let m = self.id_tokens.lk();
        m.get(token).filter(|(_, until)| *until > now_secs()).map(|(u, _)| u.clone())
    }

    // ---- reports ----

    /// Keep one sealed report for the operator (only its size is checked).
    pub fn report_put(&self, r: ReportPut) -> Result<(), DsError> {
        if r.blob.len() > MAX_REPORT || !r.blob.starts_with(REPORT_MAGIC) {
            return Err(DsError::Bad("report"));
        }
        let c = self.db.lk();
        let n: i64 = c.query_row("SELECT COUNT(*) FROM reports", [], |x| x.get(0)).map_err(dberr)?;
        if n >= MAX_REPORTS_WAITING {
            return Err(DsError::Full);
        }
        c.execute("INSERT INTO reports (blob, at) VALUES (?1, ?2)", params![r.blob, now_secs() as i64]).map_err(dberr)?;
        drop(c);
        self.count_bump("report");
        Ok(())
    }

    /// Operator: waiting reports (number, sealed bytes, when).
    pub fn reports(&self) -> Result<Vec<(i64, Vec<u8>, u64)>, DsError> {
        let c = self.db.lk();
        let mut q = c.prepare("SELECT n, blob, at FROM reports ORDER BY n").map_err(dberr)?;
        let rows = q.query_map([], |x| Ok((x.get(0)?, x.get(1)?, x.get::<_, i64>(2)? as u64))).map_err(dberr)?;
        rows.collect::<Result<_, _>>().map_err(dberr)
    }

    /// Operator: a report is dealt with.
    pub fn report_done(&self, n: i64) -> Result<(), DsError> {
        self.report_done_by(n, "")
    }
    pub fn report_done_by(&self, n: i64, who: &str) -> Result<(), DsError> {
        let c = self.db.lk();
        c.execute("DELETE FROM reports WHERE n = ?1", params![n]).map_err(dberr)?;
        Self::log_op_by(&c, who, "report done", &n.to_string())
    }

    // ---- operator: pause an account (admin page) ----
    // End-to-end encryption means the operator can't touch chats people
    // already have. A paused account can't be found or added by anyone new,
    // can't invite, sign in on a new phone, change its profile, get channel
    // passes or ID tokens for our small services, until `until` (0 = for good).

    fn is_suspended(&self, user: &str) -> Result<bool, DsError> {
        let row: Option<(i64, i64)> =
            self.db.lk().query_row("SELECT until, start FROM suspended WHERE user = ?1", params![user], |x| Ok((x.get(0)?, x.get(1)?))).optional().map_err(dberr)?;
        let now = now_secs();
        Ok(row.is_some_and(|(u, st)| st as u64 <= now && (u == 0 || u as u64 > now)))
    }

    fn not_suspended(&self, user: &str) -> Result<(), DsError> {
        if self.is_suspended(user)? { Err(DsError::Forbidden) } else { Ok(()) }
    }

    /// Operator: pause `user` until `until` (seconds; 0 = for good).
    pub fn suspend(&self, user: &str, until: u64) -> Result<(), DsError> {
        self.suspend_by(user, until, "", "")
    }
    /// The same, with the reason (the paused person sees it when they
    /// appeal) and who did it.
    pub fn suspend_by(&self, user: &str, until: u64, why: &str, who: &str) -> Result<(), DsError> {
        self.suspend_from(user, 0, until, why, who)
    }
    /// A pause from `start` (0 = now; booked ahead) until `until` (0 = for good).
    pub fn suspend_from(&self, user: &str, start: u64, until: u64, why: &str, who: &str) -> Result<(), DsError> {
        let c = self.db.lk();
        c.execute(
            "INSERT INTO suspended (user, until, why, start) VALUES (?1, ?2, ?3, ?4) ON CONFLICT (user) DO UPDATE SET until = excluded.until, why = excluded.why, start = excluded.start",
            params![user, until as i64, why, start as i64],
        )
        .map_err(dberr)?;
        let from = if start == 0 { String::new() } else { format!(" from {start}") };
        Self::log_op_by(&c, who, "suspend", &format!("{user}{from} until {until} ({why})"))
    }

    /// Operator: un-pause.
    pub fn unsuspend(&self, user: &str) -> Result<(), DsError> {
        self.unsuspend_by(user, "")
    }
    pub fn unsuspend_by(&self, user: &str, who: &str) -> Result<(), DsError> {
        let c = self.db.lk();
        c.execute("DELETE FROM suspended WHERE user = ?1", params![user]).map_err(dberr)?;
        Self::log_op_by(&c, who, "unsuspend", user)
    }

    /// Operator: paused accounts (user, until); ended ones are cleared.
    pub fn suspended(&self) -> Result<Vec<(String, u64)>, DsError> {
        Ok(self.suspended_full()?.into_iter().map(|(u, t, _)| (u, t)).collect())
    }
    /// (user, until, why) of pauses in force now.
    pub fn suspended_full(&self) -> Result<Vec<(String, u64, String)>, DsError> {
        let now = now_secs();
        Ok(self.suspended_all()?.into_iter().filter(|(_, st, _, _)| *st <= now).map(|(u, _, t, w)| (u, t, w)).collect())
    }
    /// (user, start, until, why), booked ones too; ended ones are cleared.
    pub fn suspended_all(&self) -> Result<Vec<(String, u64, u64, String)>, DsError> {
        let c = self.db.lk();
        c.execute("DELETE FROM suspended WHERE until != 0 AND until <= ?1", params![now_secs() as i64]).map_err(dberr)?;
        let mut q = c.prepare("SELECT user, start, until, why FROM suspended ORDER BY start, user").map_err(dberr)?;
        let rows = q.query_map([], |x| Ok((x.get(0)?, x.get::<_, i64>(1)? as u64, x.get::<_, i64>(2)? as u64, x.get(3)?))).map_err(dberr)?;
        rows.collect::<Result<_, _>>().map_err(dberr)
    }
    /// One pause in force now: (until, why).
    pub fn suspension(&self, user: &str) -> Option<(u64, String)> {
        self.suspension_any(user).filter(|(st, _, _)| *st <= now_secs()).map(|(_, u, w)| (u, w))
    }
    /// One pause, booked or in force: (start, until, why).
    pub fn suspension_any(&self, user: &str) -> Option<(u64, u64, String)> {
        let (until, why, start): (i64, String, i64) = self
            .db
            .lk()
            .query_row("SELECT until, why, start FROM suspended WHERE user = ?1", params![user], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))
            .optional()
            .ok()??;
        (until == 0 || until as u64 > now_secs()).then_some((start as u64, until as u64, why))
    }

    /// What the operator did (for app stores and a court order: what was
    /// done, when and by which operator; no chat content).
    fn log_op(c: &Connection, what: &str, target: &str) -> Result<(), DsError> {
        Self::log_op_by(c, "", what, target)
    }
    pub(crate) fn log_op_by(c: &Connection, who: &str, what: &str, target: &str) -> Result<(), DsError> {
        c.execute("INSERT INTO op_log (at, what, target, who) VALUES (?1, ?2, ?3, ?4)", params![now_secs() as i64, what, target, who]).map_err(dberr)?;
        Ok(())
    }

    /// Operator: note something done elsewhere (e.g. hidden through the
    /// trust service).
    pub fn note_op(&self, what: &str, target: &str) -> Result<(), DsError> {
        Self::log_op(&self.db.lk(), what, target)
    }
    pub fn note_op_by(&self, who: &str, what: &str, target: &str) -> Result<(), DsError> {
        Self::log_op_by(&self.db.lk(), who, what, target)
    }

    /// Operator: the log, newest first.
    pub fn op_log(&self, limit: u32) -> Result<Vec<(u64, String, String)>, DsError> {
        Ok(self.op_log_full(limit)?.into_iter().map(|(a, _, w, t)| (a, w, t)).collect())
    }
    /// (when, who, what, target), newest first.
    pub fn op_log_full(&self, limit: u32) -> Result<Vec<(u64, String, String, String)>, DsError> {
        let c = self.db.lk();
        let mut q = c.prepare("SELECT at, who, what, target FROM op_log ORDER BY n DESC LIMIT ?1").map_err(dberr)?;
        let rows = q.query_map(params![limit], |x| Ok((x.get::<_, i64>(0)? as u64, x.get(1)?, x.get(2)?, x.get(3)?))).map_err(dberr)?;
        rows.collect::<Result<_, _>>().map_err(dberr)
    }

    /// Identity key of a user, without counting a lookup (operator tools).
    pub fn uik_of(&self, user: &str) -> Option<Vec<u8>> {
        self.db.lk().query_row("SELECT uik FROM users WHERE user = ?1", params![user], |x| x.get(0)).ok()
    }

    pub fn feed_comment(&self, r: FeedComment) -> Result<FeedCommentOk, DsError> {
        if r.handle.len() != 32 || r.blob.is_empty() || r.blob.len() > MAX_COMMENT_BLOB {
            return Err(DsError::Bad("sizes"));
        }
        // A comment needs a day pass; PASS_COMMENTS_PER_DAY per pass
        // (500명 검수 CH3: 1000 junk comments from one person).
        let p = self.check_pass(r.pass.as_ref())?.ok_or(DsError::Forbidden)?;
        {
            let today = now_secs() / 86400;
            let mut g = self.pass_comments.lk();
            if g.0 != today {
                *g = (today, Default::default());
            }
            let n = g.1.entry(p).or_insert(0);
            if *n >= PASS_COMMENTS_PER_DAY {
                return Err(DsError::TooMany);
            }
            *n += 1;
        }
        let slot = self.sha256(&r.handle);
        let mut c = self.db.lk();
        let tx = c.transaction().map_err(dberr)?;
        let exists: Option<i64> = tx
            .query_row("SELECT 1 FROM feed_items WHERE id = ?1 AND seq = ?2", params![r.id, r.seq as i64], |x| x.get(0))
            .optional()
            .map_err(dberr)?;
        if exists.is_none() {
            return Err(DsError::NotFound);
        }
        let n: i64 = tx
            .query_row("SELECT COALESCE(MAX(n), 0) + 1 FROM feed_comments WHERE id = ?1 AND seq = ?2", params![r.id, r.seq as i64], |x| x.get(0))
            .map_err(dberr)?;
        tx.execute("INSERT INTO feed_comments (id, seq, n, slot, blob) VALUES (?1, ?2, ?3, ?4, ?5)", params![r.id, r.seq as i64, n, slot, r.blob])
            .map_err(dberr)?;
        tx.commit().map_err(dberr)?;
        Ok(FeedCommentOk { n: n as u64 })
    }

    pub fn feed_uncomment(&self, r: FeedUncomment) -> Result<(), DsError> {
        let c = self.db.lk();
        let slot: Vec<u8> = c
            .query_row("SELECT slot FROM feed_comments WHERE id = ?1 AND seq = ?2 AND n = ?3", params![r.id, r.seq as i64, r.n as i64], |x| x.get(0))
            .optional()
            .map_err(dberr)?
            .ok_or(DsError::NotFound)?;
        if r.handle.is_empty() {
            Self::fresh(r.ts)?;
            let wp: Vec<u8> = c
                .query_row("SELECT write_pub FROM feeds WHERE id = ?1", params![r.id], |x| x.get(0))
                .map_err(dberr)?;
            self.verify(&wp, &comment_del_sig_text(&r.id, r.seq, r.n, r.ts), &r.sig)?;
        } else if !ct_eq(&self.sha256(&r.handle), &slot) {
            return Err(DsError::Forbidden);
        }
        c.execute("DELETE FROM feed_comments WHERE id = ?1 AND seq = ?2 AND n = ?3", params![r.id, r.seq as i64, r.n as i64]).map_err(dberr)?;
        Ok(())
    }

    pub fn feed_comments(&self, r: FeedComments) -> Result<FetchOk, DsError> {
        let c = self.db.lk();
        let mut st = c
            .prepare("SELECT n, blob FROM feed_comments WHERE id = ?1 AND seq = ?2 AND n > ?3 ORDER BY n LIMIT 200")
            .map_err(dberr)?;
        let items = st
            .query_map(params![r.id, r.seq as i64, r.after as i64], |x| Ok(Envelope { seq: x.get::<_, i64>(0)? as u64, blob: x.get(1)?, at: 0 }))
            .map_err(dberr)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(dberr)?;
        Ok(FetchOk { items })
    }

    /// Views and sealed reactions of some posts.
    pub fn feed_stats(&self, r: FeedStats) -> Result<FeedStatsOk, DsError> {
        if r.seqs.len() > MAX_STATS_SEQS {
            return Err(DsError::Bad("too many posts"));
        }
        let c = self.db.lk();
        let mut posts = vec![];
        for seq in r.seqs {
            let views: Option<i64> = c
                .query_row("SELECT views FROM feed_items WHERE id = ?1 AND seq = ?2", params![r.id, seq as i64], |x| x.get(0))
                .optional()
                .map_err(dberr)?;
            let Some(views) = views else { continue };
            let reactions: i64 = c
                .query_row("SELECT COUNT(*) FROM feed_reacts WHERE id = ?1 AND seq = ?2", params![r.id, seq as i64], |x| x.get(0))
                .map_err(dberr)?;
            let mut st = c
                .prepare("SELECT blob FROM feed_reacts WHERE id = ?1 AND seq = ?2 ORDER BY n DESC LIMIT ?3")
                .map_err(dberr)?;
            let blobs = st
                .query_map(params![r.id, seq as i64, MAX_REACT_BLOBS as i64], |x| x.get(0))
                .map_err(dberr)?
                .collect::<Result<Vec<Vec<u8>>, _>>()
                .map_err(dberr)?;
            let comments: i64 = c
                .query_row("SELECT COUNT(*) FROM feed_comments WHERE id = ?1 AND seq = ?2", params![r.id, seq as i64], |x| x.get(0))
                .map_err(dberr)?;
            posts.push(PostStats { seq, views: views as u64, reactions: reactions as u64, blobs, comments: comments as u64 });
        }
        Ok(FeedStatsOk { posts })
    }

    /// Wake-ups to hand to the push gateway now.
    pub fn take_wakes(&self) -> Vec<Vec<u8>> {
        std::mem::take(&mut *self.wakes_out.lk())
    }

    pub fn fetch(&self, r: Fetch) -> Result<FetchOk, DsError> {
        Self::fresh(r.ts)?;
        let c = self.db.lk();
        let (auth_pub, _) = Self::queue_keys(&c, &r.qid)?;
        self.verify(&auth_pub, &fetch_sig_text(&r.qid, r.after, r.ts), &r.sig)?;
        let mut st = c.prepare("SELECT seq, blob, at FROM items WHERE qid = ?1 AND seq > ?2 ORDER BY seq LIMIT 500").map_err(dberr)?;
        let items = page(
            st.query_map(params![r.qid, r.after as i64], |x| {
                Ok(Envelope { seq: x.get::<_, i64>(0)? as u64, blob: x.get(1)?, at: x.get::<_, i64>(2)?.max(0) as u64 })
            })
            .map_err(dberr)?,
        )?;
        Ok(FetchOk { items })
    }

    pub fn ack(&self, r: Ack) -> Result<(), DsError> {
        Self::fresh(r.ts)?;
        let c = self.db.lk();
        let (auth_pub, _) = Self::queue_keys(&c, &r.qid)?;
        self.verify(&auth_pub, &ack_sig_text(&r.qid, r.upto, r.ts), &r.sig)?;
        c.execute("DELETE FROM items WHERE qid = ?1 AND seq <= ?2", params![r.qid, r.upto as i64]).map_err(dberr)?;
        Ok(())
    }

    /// Drop envelopes nobody fetched within `max_age_secs` (run daily).
    pub fn expire(&self, max_age_secs: u64) -> Result<usize, DsError> {
        self.expire_with(max_age_secs, max_age_secs)
    }

    /// Letters older than `letters_secs`, media older than `media_secs`
    /// (Eric 12-03: media kept 1 year, MEDIA_KEEP_SECS).
    pub fn expire_with(&self, letters_secs: u64, media_secs: u64) -> Result<usize, DsError> {
        let cut = now_secs().saturating_sub(letters_secs) as i64;
        let mcut = now_secs().saturating_sub(media_secs) as i64;
        let c = self.db.lk();
        let n = c.execute("DELETE FROM items WHERE at < ?1", params![cut]).map_err(dberr)?;
        c.execute("DELETE FROM chunks WHERE id IN (SELECT id FROM blobs WHERE at < ?1)", params![mcut]).map_err(dberr)?;
        let m = c.execute("DELETE FROM blobs WHERE at < ?1", params![mcut]).map_err(dberr)?;
        // Uploads never finished within a day: gone (v3 검수 S2).
        let day = now_secs().saturating_sub(UNFINISHED_UPLOAD_SECS) as i64;
        let stale = "SELECT b.id FROM blobs b WHERE b.at < ?1 AND (SELECT COUNT(*) FROM chunks k WHERE k.id = b.id) < b.chunks";
        c.execute(&format!("DELETE FROM chunks WHERE id IN ({stale})"), params![day]).map_err(dberr)?;
        let u = c.execute(&format!("DELETE FROM blobs WHERE id IN ({stale})"), params![day]).map_err(dberr)?;
        drop(c);
        let _ = self.close_due();
        let c = self.db.lk();
        // Deleted accounts' IDs free again after the hold.
        c.execute("DELETE FROM gone WHERE until < ?1", params![now_secs() as i64]).map_err(dberr)?;
        // Recovery backups nobody refreshed for BACKUP_KEEP_SECS (phones in
        // use put theirs up again every BACKUP_REFRESH_SECS).
        c.execute("DELETE FROM backups WHERE at < ?1", params![now_secs().saturating_sub(BACKUP_KEEP_SECS) as i64]).map_err(dberr)?;
        Ok(n + m + u)
    }

    // ---- media ----

    /// Size of one stored chunk: padded plaintext + 16-byte tag.
    pub const CHUNK_CT: usize = MEDIA_CHUNK + 16;

    pub fn blob_create(&self, r: BlobCreate) -> Result<(), DsError> {
        if r.id.len() != 32 || r.token.len() != 32 || r.chunks == 0 || r.chunks > MEDIA_MAX_CHUNKS {
            return Err(DsError::Bad("sizes"));
        }
        let c = self.db.lk();
        // Only pieces really stored count: an empty reservation takes no
        // space, so nobody can fill the server by reserving (v3 검수 S2).
        if (Self::stored_chunks(&c)? + r.chunks as u64) * Self::CHUNK_CT as u64 > self.media_limit {
            return Err(DsError::Full);
        }
        let th = self.sha256(&r.token);
        let n = c
            .execute(
                "INSERT OR IGNORE INTO blobs (id, token_hash, chunks, at) VALUES (?1, ?2, ?3, ?4)",
                params![r.id, th, r.chunks, now_secs() as i64],
            )
            .map_err(dberr)?;
        if n == 0 {
            return Err(DsError::Conflict(0));
        }
        Ok(())
    }

    fn stored_chunks(c: &Connection) -> Result<u64, DsError> {
        Ok(c.query_row("SELECT COUNT(*) FROM chunks", [], |x| x.get::<_, i64>(0)).map_err(dberr)? as u64)
    }

    pub fn blob_put(&self, r: BlobPut) -> Result<(), DsError> {
        if r.data.len() != Self::CHUNK_CT {
            return Err(DsError::Bad("chunk size"));
        }
        let c = self.db.lk();
        let (th, chunks): (Vec<u8>, u32) = c
            .query_row("SELECT token_hash, chunks FROM blobs WHERE id = ?1", params![r.id], |x| Ok((x.get(0)?, x.get(1)?)))
            .optional()
            .map_err(dberr)?
            .ok_or(DsError::NotFound)?;
        if !ct_eq(&th, &self.sha256(&r.token)) {
            return Err(DsError::Forbidden);
        }
        if r.index >= chunks {
            return Err(DsError::Bad("index"));
        }
        if (Self::stored_chunks(&c)? + 1) * Self::CHUNK_CT as u64 > self.media_limit {
            return Err(DsError::Full);
        }
        // Written once: an uploader can't swap a chunk after sharing it.
        let n = c.execute("INSERT OR IGNORE INTO chunks (id, idx, data) VALUES (?1, ?2, ?3)", params![r.id, r.index, r.data]).map_err(dberr)?;
        if n == 0 {
            return Err(DsError::Conflict(0));
        }
        Ok(())
    }

    pub fn blob_have(&self, r: BlobHave) -> Result<BlobHaveOk, DsError> {
        let c = self.db.lk();
        let th: Vec<u8> = c
            .query_row("SELECT token_hash FROM blobs WHERE id = ?1", params![r.id], |x| x.get(0))
            .optional()
            .map_err(dberr)?
            .ok_or(DsError::NotFound)?;
        if !ct_eq(&th, &self.sha256(&r.token)) {
            return Err(DsError::Forbidden);
        }
        let mut st = c.prepare("SELECT idx FROM chunks WHERE id = ?1 ORDER BY idx").map_err(dberr)?;
        let have = st.query_map(params![r.id], |x| x.get(0)).map_err(dberr)?.collect::<Result<_, _>>().map_err(dberr)?;
        Ok(BlobHaveOk { have })
    }

    pub fn blob_get(&self, r: BlobGet) -> Result<BlobGetOk, DsError> {
        let c = self.db.lk();
        let data: Vec<u8> = c
            .query_row("SELECT data FROM chunks WHERE id = ?1 AND idx = ?2", params![r.id, r.index], |x| x.get(0))
            .optional()
            .map_err(dberr)?
            .ok_or(DsError::NotFound)?;
        Ok(BlobGetOk { data })
    }

    pub fn publish(&self, r: Publish) -> Result<(), DsError> {
        self.publish_from(r, None)
    }

    /// `publish`; `from` = the network address the TLS proxy saw (counts
    /// new accounts per address; kept for this hour in memory only).
    pub fn publish_from(&self, r: Publish, from: Option<&str>) -> Result<(), DsError> {
        Self::fresh(r.ts)?;
        if r.user.is_empty() || r.device.is_empty() || r.user.len() > 128 || r.device.len() > 64 || r.user.contains('/') || r.device.contains('/') || r.user.contains('\0') || r.device.contains('\0') {
            return Err(DsError::Bad("ids"));
        }
        if r.key_packages.is_empty() || r.key_packages.len() > MAX_KEY_PACKAGES || r.key_packages.iter().any(|k| k.len() > 16 * 1024) {
            return Err(DsError::Bad("key packages"));
        }
        // A wrong-size lock would crash whoever seals to it (libcrux panics).
        if r.intro.hpke_pub.len() != XWING_PUB_LEN {
            return Err(DsError::Bad("intro"));
        }
        self.verify(&r.sign_pub, &publish_sig_text(&r), &r.sig)?;
        let ident = format!("{}/{}", r.user, r.device);
        self.verify(&r.uik_pub, &cert_payload(&ident, &r.sign_pub), &r.cert_sig)?;
        self.not_suspended(&r.user)?;
        let intro = serde_json::to_string(&r.intro).map_err(|_| DsError::Bad("intro"))?;
        let mut c = self.db.lk();
        let owner: Option<Vec<u8>> = c
            .query_row("SELECT sign_pub FROM book WHERE user = ?1 AND device = ?2", params![r.user, r.device], |x| x.get(0))
            .optional()
            .map_err(dberr)?;
        if let Some(o) = &owner
            && !ct_eq(o, &r.sign_pub)
        {
            return Err(DsError::Forbidden);
        }
        let uik: Option<Vec<u8>> =
            c.query_row("SELECT uik FROM users WHERE user = ?1", params![r.user], |x| x.get(0)).optional().map_err(dberr)?;
        if let Some(u) = &uik
            && !ct_eq(u, &r.uik_pub)
        {
            return Err(DsError::Forbidden);
        }
        if uik.is_none() {
            if !self.is_test_world() {
                // Someone already has an ID that looks the same (403: the app
                // says this ID can't be used).
                let twin: Option<String> = c
                    .query_row("SELECT user FROM skels WHERE s = ?1", params![id_skeleton(&r.user)], |x| x.get(0))
                    .optional()
                    .map_err(dberr)?;
                if twin.is_some_and(|t| t != r.user) || Self::held_after_delete(&c, &r.user)? {
                    return Err(DsError::Forbidden);
                }
            }
            self.new_account_in(&c, &r.user, from)?;
        }
        if owner.is_none() {
            let phones: i64 = c.query_row("SELECT COUNT(*) FROM book WHERE user = ?1", params![r.user], |x| x.get(0)).map_err(dberr)?;
            if phones >= MAX_DEVICES {
                return Err(DsError::Full);
            }
        }
        let tx = c.transaction().map_err(dberr)?;
        if uik.is_none() {
            tx.execute("INSERT INTO users (user, uik) VALUES (?1, ?2)", params![r.user, r.uik_pub]).map_err(dberr)?;
            tx.execute("INSERT OR IGNORE INTO skels (s, user) VALUES (?1, ?2)", params![id_skeleton(&r.user), r.user]).map_err(dberr)?;
        }
        tx.execute(
            "INSERT INTO book (user, device, sign_pub, intro) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (user, device) DO UPDATE SET intro = excluded.intro",
            params![r.user, r.device, r.sign_pub, intro],
        )
        .map_err(dberr)?;
        tx.execute("INSERT OR IGNORE INTO intro_qids (qid) VALUES (?1)", params![r.intro.qid]).map_err(dberr)?;
        for k in &r.key_packages {
            tx.execute("INSERT INTO cards (user, device, kp) VALUES (?1, ?2, ?3)", params![r.user, r.device, k]).map_err(dberr)?;
        }
        // Keep only the newest MAX_KEY_PACKAGES per phone.
        tx.execute(
            "DELETE FROM cards WHERE user = ?1 AND device = ?2 AND n NOT IN
             (SELECT n FROM cards WHERE user = ?1 AND device = ?2 ORDER BY n DESC LIMIT ?3)",
            params![r.user, r.device, MAX_KEY_PACKAGES as i64],
        )
        .map_err(dberr)?;
        tx.commit().map_err(dberr)
    }

    pub fn backup_put(&self, r: BackupPut) -> Result<(), DsError> {
        if r.slot.len() != 32 || r.token.len() != 32 || r.blob.is_empty() || r.blob.len() > MAX_BLOB {
            return Err(DsError::Bad("sizes"));
        }
        let th = self.sha256(&r.token);
        let c = self.db.lk();
        let cur: Option<Vec<u8>> =
            c.query_row("SELECT token_hash FROM backups WHERE slot = ?1", params![r.slot], |x| x.get(0)).optional().map_err(dberr)?;
        if let Some(t) = cur
            && !ct_eq(&t, &th)
        {
            return Err(DsError::Forbidden);
        }
        c.execute(
            "INSERT INTO backups (slot, token_hash, blob, at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (slot) DO UPDATE SET blob = excluded.blob, at = excluded.at",
            params![r.slot, th, r.blob, now_secs() as i64],
        )
        .map_err(dberr)?;
        Ok(())
    }

    pub fn backup_get(&self, r: BackupGet) -> Result<BackupGetOk, DsError> {
        let c = self.db.lk();
        let blob: Vec<u8> = c
            .query_row("SELECT blob FROM backups WHERE slot = ?1", params![r.slot], |x| x.get(0))
            .optional()
            .map_err(dberr)?
            .ok_or(DsError::NotFound)?;
        Ok(BackupGetOk { blob })
    }

    pub fn backup_delete(&self, r: BackupDelete) -> Result<(), DsError> {
        let th = self.sha256(&r.token);
        let c = self.db.lk();
        let cur: Vec<u8> = c
            .query_row("SELECT token_hash FROM backups WHERE slot = ?1", params![r.slot], |x| x.get(0))
            .optional()
            .map_err(dberr)?
            .ok_or(DsError::NotFound)?;
        if !ct_eq(&cur, &th) {
            return Err(DsError::Forbidden);
        }
        c.execute("DELETE FROM backups WHERE slot = ?1", params![r.slot]).map_err(dberr)?;
        Ok(())
    }

    /// My phone replaces my sealed log-in copies (see LoginPut). A new put
    /// also lifts a lock.
    pub fn login_put(&self, r: LoginPut) -> Result<(), DsError> {
        Self::fresh(r.ts)?;
        if r.slots.len() > LOGIN_SLOTS
            || r.slots.iter().any(|s| s.verifier.len() != 32 || s.blob.is_empty() || s.blob.len() > MAX_BLOB)
        {
            return Err(DsError::Bad("sizes"));
        }
        let mut c = self.db.lk();
        let uik: Vec<u8> = c
            .query_row("SELECT uik FROM users WHERE user = ?1", params![r.user], |x| x.get(0))
            .optional()
            .map_err(dberr)?
            .ok_or(DsError::NotFound)?;
        self.verify(&uik, &login_put_sig_text(&r.user, &r.slots, r.ts), &r.sig)?;
        let tx = c.transaction().map_err(dberr)?;
        tx.execute("DELETE FROM logins WHERE user = ?1", params![r.user]).map_err(dberr)?;
        self.login_fails.lk().remove(&r.user);
        for s in &r.slots {
            tx.execute(
                "INSERT OR REPLACE INTO logins (user, verifier, blob) VALUES (?1, ?2, ?3)",
                params![r.user, s.verifier, s.blob],
            )
            .map_err(dberr)?;
        }
        tx.commit().map_err(dberr)
    }

    /// Make a backup look `secs` old (tests of the half-year rule).
    pub fn backup_age_for_test(&self, slot: &[u8], secs: u64) {
        let _ = self.db.lk().execute("UPDATE backups SET at = ?2 WHERE slot = ?1", params![slot, now_secs().saturating_sub(secs) as i64]);
    }

    /// Sizes of a person's sealed log-in copies (tests: they must all look
    /// the same).
    pub fn login_slot_sizes(&self, user: &str) -> Vec<usize> {
        let c = self.db.lk();
        let mut st = c.prepare("SELECT length(blob) FROM logins WHERE user = ?1").expect("sql");
        st.query_map(params![user], |x| x.get::<_, i64>(0)).expect("sql").filter_map(|x| x.ok()).map(|x| x as usize).collect()
    }

    /// A new phone shows a proof made from the password. Right: the sealed
    /// copy (and the wrong-try count starts again). Wrong: nothing, one
    /// try fewer; at none left, locked until my phone puts new copies.
    pub fn login_get(&self, r: LoginGet) -> Result<LoginGetOk, DsError> {
        if r.proof.len() != 32 {
            return Err(DsError::Bad("sizes"));
        }
        let v = self.sha256(&r.proof);
        let c = self.db.lk();
        let slots: Vec<(Vec<u8>, Vec<u8>)> = {
            let mut st = c.prepare("SELECT verifier, blob FROM logins WHERE user = ?1").map_err(dberr)?;
            st.query_map(params![r.user], |x| Ok((x.get(0)?, x.get(1)?))).map_err(dberr)?.collect::<Result<_, _>>().map_err(dberr)?
        };
        if slots.is_empty() {
            return Err(DsError::NotFound);
        }
        let fails: u32 = self.login_fails.lk().get(&r.user).copied().unwrap_or(0);
        // `login_oprf` already counted this try (the tenth may still come
        // here and be answered; past it, locked).
        if fails > LOGIN_TRIES {
            return Err(DsError::Locked);
        }
        // Every slot is compared (no early exit): the time does not tell
        // which kind of password it was.
        let mut found: Option<Vec<u8>> = None;
        for (ver, blob) in slots {
            if ct_eq(&ver, &v) && found.is_none() {
                found = Some(blob);
            }
        }
        match found {
            Some(blob) => {
                // Tries left as a wrong password would show it (the account
                // password answers "wrong password" on purpose, 검수
                // 2026-12-04): normal log-ins ignore it.
                let left = LOGIN_TRIES.saturating_sub(fails);
                self.login_fails.lk().remove(&r.user);
                Ok(LoginGetOk { blob, left })
            }
            // The try was counted when the phone asked for the server's
            // half (`login_oprf`); a proof can't be guessed without it.
            None => Ok(LoginGetOk { blob: vec![], left: LOGIN_TRIES.saturating_sub(fails) }),
        }
    }

    /// The server's half of a password key (see `LoginOprf`). Each call is
    /// one try; at LOGIN_TRIES in a row it stops until my phone puts new
    /// copies (or a right password comes in). The key differs per user.
    pub fn login_oprf(&self, r: LoginOprf) -> Result<LoginOprfOk, DsError> {
        use voprf::{BlindedElement, OprfServer, Ristretto255};
        if r.user.is_empty() || r.user.len() > 128 || r.blinded.len() != 32 {
            return Err(DsError::Bad("sizes"));
        }
        let blinded = BlindedElement::<Ristretto255>::deserialize(&r.blinded).map_err(|_| DsError::Bad("point"))?;
        let seed = self.oprf_seed.lk().clone();
        let server = OprfServer::<Ristretto255>::new_from_seed(&seed, r.user.as_bytes()).map_err(|_| DsError::Bad("key"))?;
        let c = self.db.lk();
        let answer = || LoginOprfOk { evaluated: server.blind_evaluate(&blinded).serialize().to_vec() };
        if !r.sig.is_empty() {
            // The account's own phone (signed): not a guess, not counted.
            Self::fresh(r.ts)?;
            let uik: Vec<u8> = c
                .query_row("SELECT uik FROM users WHERE user = ?1", params![r.user], |x| x.get(0))
                .optional()
                .map_err(dberr)?
                .ok_or(DsError::NotFound)?;
            self.verify(&uik, &login_oprf_sig_text(&r.user, &r.blinded, r.ts), &r.sig)?;
            return Ok(answer());
        }
        {
            let mut f = self.login_fails.lk();
            let n = f.entry(r.user.clone()).or_insert(0);
            if *n >= LOGIN_TRIES {
                return Err(DsError::Locked);
            }
            *n += 1;
        }
        let _ = &c;
        Ok(answer())
    }

    fn call_server(&self) -> Result<voprf::VoprfServer<voprf::Ristretto255>, DsError> {
        voprf::VoprfServer::<voprf::Ristretto255>::new_from_seed(&self.call_seed, b"burumy call tickets v1").map_err(|_| DsError::Bad("key"))
    }

    fn invite_server(&self) -> Result<voprf::VoprfServer<voprf::Ristretto255>, DsError> {
        voprf::VoprfServer::<voprf::Ristretto255>::new_from_seed(&self.call_seed, b"burumy invite passes v1").map_err(|_| DsError::Bad("key"))
    }

    /// Blind-sign invite passes for a signed-in user (at most
    /// INVITE_PASSES_PER_DAY a day). The server sees only blinded points,
    /// so a spent pass can't be tied back to the person.
    pub fn invite_passes(&self, r: InvitePasses) -> Result<FeedPassesOk, DsError> {
        use voprf::{BlindedElement, Group, Ristretto255};
        Self::fresh(r.ts)?;
        self.not_suspended(&r.user)?;
        let today = now_secs() / 86400;
        if r.blinded.is_empty() || r.blinded.len() > INVITE_PASSES_PER_ASK || r.blinded.iter().any(|b| b.len() != 32) || r.day != today {
            return Err(DsError::Bad("sizes"));
        }
        {
            let c = self.db.lk();
            let uik: Vec<u8> = c
                .query_row("SELECT uik FROM users WHERE user = ?1", params![r.user], |x| x.get(0))
                .optional()
                .map_err(dberr)?
                .ok_or(DsError::NotFound)?;
            self.verify(&uik, &invite_passes_sig_text(&r.user, r.day, &r.blinded, r.ts), &r.sig)?;
        }
        let blinded: Vec<BlindedElement<Ristretto255>> =
            r.blinded.iter().map(|b| BlindedElement::deserialize(b).map_err(|_| DsError::Bad("point"))).collect::<Result<_, _>>()?;
        {
            let mut g = self.invite_given.lk();
            if g.0 != today {
                *g = (today, Default::default());
            }
            let n = g.1.entry(r.user.clone()).or_insert(0);
            if *n + blinded.len() as u32 > INVITE_PASSES_PER_DAY {
                return Err(DsError::TooMany);
            }
            *n += blinded.len() as u32;
        }
        let server = self.invite_server()?;
        let prepared: Vec<_> = server.batch_blind_evaluate_prepare(blinded.iter()).collect();
        let res = server
            .batch_blind_evaluate_finish::<_, _, Vec<_>>(&mut DsRng(&self.crypto), blinded.iter(), &prepared)
            .map_err(|_| DsError::Bad("evaluate"))?;
        Ok(FeedPassesOk {
            public: Ristretto255::serialize_elem(server.get_public_key()).to_vec(),
            evaluated: res.messages.map(|m| m.serialize().to_vec()).collect(),
            proof: res.proof.serialize().to_vec(),
        })
    }

    /// May this claim add the person? Their own ask (signed by them, not
    /// expired), or an invite pass of today or yesterday, used once. 429
    /// with neither: the phone gets passes and tries again, or tells the
    /// person today's invites are used up.
    fn may_add(&self, r: &Claim) -> Result<(), DsError> {
        if self.is_test_world() || !self.invite_rules.load(std::sync::atomic::Ordering::Relaxed) {
            return Ok(());
        }
        if let Some(a) = &r.ask {
            if a.until < now_secs() || a.until > now_secs() + ASK_SECS + 86400 || a.nonce.len() > 64 {
                return Err(DsError::Forbidden);
            }
            let uik: Option<Vec<u8>> =
                self.db.lk().query_row("SELECT uik FROM users WHERE user = ?1", params![r.user], |x| x.get(0)).optional().map_err(dberr)?;
            // No such person: the same answer as a wrong signature (an ask
            // is no way to test which IDs exist).
            let Some(uik) = uik else { return Err(DsError::Forbidden) };
            return self.verify(&uik, &ask_sig_text(&r.user, a.until, &a.nonce), &a.sig);
        }
        let Some(p) = &r.pass else { return Err(DsError::TooMany) };
        let today = now_secs() / 86400;
        if p.ticket.len() != 32 || p.output.len() != 64 || !(p.day == today || p.day + 1 == today) {
            return Err(DsError::Forbidden);
        }
        let want = self.invite_server()?.evaluate(&invite_pass_input(p.day, &p.ticket)).map_err(|_| DsError::Forbidden)?;
        if !ct_eq(want.as_slice(), &p.output) {
            return Err(DsError::Forbidden);
        }
        let mut v = b"inv".to_vec();
        v.extend_from_slice(&p.day.to_be_bytes());
        v.extend_from_slice(&p.ticket);
        let c = self.db.lk();
        c.execute("DELETE FROM inv_spent WHERE day < ?1", params![today as i64 - 1]).map_err(dberr)?;
        let n = c.execute("INSERT OR IGNORE INTO inv_spent (t, day) VALUES (?1, ?2)", params![self.sha256(&v), p.day as i64]).map_err(dberr)?;
        if n == 0 {
            return Err(DsError::Forbidden);
        }
        Ok(())
    }

    /// Public half of the call-ticket key (phones pin the first one).
    pub fn call_key(&self) -> Result<CallKeyOk, DsError> {
        use voprf::Group;
        Ok(CallKeyOk { public: voprf::Ristretto255::serialize_elem(self.call_server()?.get_public_key()).to_vec() })
    }

    /// Blind-sign up to CALL_TICKETS_PER_ASK tickets for a signed-in user.
    /// The server sees only blinded points, so it can't tell later which
    /// ticket it gave to whom.
    pub fn call_tickets(&self, r: CallTickets) -> Result<CallTicketsOk, DsError> {
        use voprf::{BlindedElement, Ristretto255};
        Self::fresh(r.ts)?;
        if r.blinded.is_empty() || r.blinded.len() > CALL_TICKETS_PER_ASK || r.blinded.iter().any(|b| b.len() != 32) {
            return Err(DsError::Bad("sizes"));
        }
        {
            let c = self.db.lk();
            let uik: Vec<u8> = c
                .query_row("SELECT uik FROM users WHERE user = ?1", params![r.user], |x| x.get(0))
                .optional()
                .map_err(dberr)?
                .ok_or(DsError::NotFound)?;
            self.verify(&uik, &call_tickets_sig_text(&r.user, &r.blinded, r.ts), &r.sig)?;
        }
        let blinded: Vec<BlindedElement<Ristretto255>> =
            r.blinded.iter().map(|b| BlindedElement::deserialize(b).map_err(|_| DsError::Bad("point"))).collect::<Result<_, _>>()?;
        {
            let day = now_secs() / 86400;
            let mut g = self.call_given.lk();
            if g.0 != day {
                *g = (day, Default::default());
            }
            let n = g.1.entry(r.user.clone()).or_insert(0);
            if *n + blinded.len() as u32 > CALL_TICKETS_PER_DAY {
                return Err(DsError::TooMany);
            }
            *n += blinded.len() as u32;
        }
        let server = self.call_server()?;
        let prepared: Vec<_> = server.batch_blind_evaluate_prepare(blinded.iter()).collect();
        let res = server
            .batch_blind_evaluate_finish::<_, _, Vec<_>>(&mut DsRng(&self.crypto), blinded.iter(), &prepared)
            .map_err(|_| DsError::Bad("evaluate"))?;
        Ok(CallTicketsOk {
            evaluated: res.messages.map(|m| m.serialize().to_vec()).collect(),
            proof: res.proof.serialize().to_vec(),
        })
    }

    /// Spend a ticket once (the call-pass service asks). Good + unused =
    /// Ok; the answer says nothing about who it belonged to.
    pub fn call_redeem(&self, r: CallRedeem) -> Result<(), DsError> {
        if r.ticket.len() != 32 || r.output.len() != 64 {
            return Err(DsError::Bad("sizes"));
        }
        let want = self.call_server()?.evaluate(&r.ticket).map_err(|_| DsError::Forbidden)?;
        if !ct_eq(want.as_slice(), &r.output) {
            return Err(DsError::Forbidden);
        }
        let c = self.db.lk();
        let n = c
            .execute("INSERT OR IGNORE INTO spent (t, at) VALUES (?1, ?2)", params![self.sha256(&r.ticket), now_secs() as i64])
            .map_err(dberr)?;
        if n == 0 {
            return Err(DsError::Forbidden);
        }
        Ok(())
    }

    /// Is this ID (or one that reads the same) held after an account was
    /// deleted?
    fn held_after_delete(c: &Connection, id: &str) -> Result<bool, DsError> {
        Ok(c.query_row("SELECT 1 FROM gone WHERE s = ?1 AND until >= ?2", params![id_skeleton(id), now_secs() as i64], |_| Ok(()))
            .optional()
            .map_err(dberr)?
            .is_some())
    }

    /// Delete a whole account (signed with its identity key): ID, every
    /// phone and its cards and first-contact mailbox, log-in copies,
    /// profile. The ID is held ACCOUNT_HOLD_SECS, then free.
    pub fn account_delete(&self, r: AccountDelete) -> Result<(), DsError> {
        Self::fresh(r.ts)?;
        let uik = self.uik_of(&r.user).ok_or(DsError::NotFound)?;
        self.verify(&uik, &account_delete_sig_text(&r.user, r.ts), &r.sig)?;
        self.forget_user(&r.user)
    }

    /// Everything the server keeps under this ID goes; the ID is held
    /// ACCOUNT_HOLD_SECS. Same for a delete now and a quiet close later.
    fn forget_user(&self, user: &str) -> Result<(), DsError> {
        let mut c = self.db.lk();
        let intros: Vec<String> = {
            let mut st = c.prepare("SELECT intro FROM book WHERE user = ?1").map_err(dberr)?;
            st.query_map(params![user], |x| x.get(0)).map_err(dberr)?.collect::<Result<_, _>>().map_err(dberr)?
        };
        let tx = c.transaction().map_err(dberr)?;
        for i in intros {
            let Ok(q) = serde_json::from_str::<QueueRef>(&i) else { continue };
            for t in ["items", "queues", "wakes", "intro_qids"] {
                tx.execute(&format!("DELETE FROM {t} WHERE qid = ?1"), params![q.qid]).map_err(dberr)?;
            }
        }
        self.login_fails.lk().remove(user);
        for t in ["users", "book", "cards", "logins", "login_tries", "profiles", "skels", "hidden", "closing"] {
            tx.execute(&format!("DELETE FROM {t} WHERE user = ?1"), params![user]).map_err(dberr)?;
        }
        tx.execute(
            "INSERT INTO gone (s, until) VALUES (?1, ?2) ON CONFLICT (s) DO UPDATE SET until = excluded.until",
            params![id_skeleton(user), (now_secs() + ACCOUNT_HOLD_SECS) as i64],
        )
        .map_err(dberr)?;
        tx.commit().map_err(dberr)
    }

    /// Quiet close (account password, Eric 12-04). Until `at` nothing
    /// changes for others (the ID is found, the profile shows); the log-in
    /// copies go now, so nobody signs in to it in the meantime. At `at`
    /// (`close_due`) the account is deleted like `account_delete`.
    pub fn account_close(&self, r: AccountClose) -> Result<(), DsError> {
        Self::fresh(r.ts)?;
        let now = now_secs();
        if r.at < now || r.at > now + ACCOUNT_CLOSE_MAX_SECS {
            return Err(DsError::Bad("close time"));
        }
        let uik = self.uik_of(&r.user).ok_or(DsError::NotFound)?;
        self.verify(&uik, &account_close_sig_text(&r.user, r.at, r.ts), &r.sig)?;
        let c = self.db.lk();
        c.execute(
            "INSERT INTO closing (user, at) VALUES (?1, ?2) ON CONFLICT (user) DO UPDATE SET at = excluded.at",
            params![r.user, r.at as i64],
        )
        .map_err(dberr)?;
        // The log-in copies stop working now, but keep their number and
        // size: a log-in in the meantime answers "wrong password" like any
        // other account, never "no log-in here", which only a quiet close
        // makes (검수 2026-12-04 Q1).
        let old: Vec<usize> = {
            let mut st = c.prepare("SELECT length(blob) FROM logins WHERE user = ?1").map_err(dberr)?;
            st.query_map(params![r.user], |x| x.get::<_, i64>(0)).map_err(dberr)?.map(|n| n.map(|n| n as usize)).collect::<Result<_, _>>().map_err(dberr)?
        };
        c.execute("DELETE FROM logins WHERE user = ?1", params![r.user]).map_err(dberr)?;
        for len in old {
            let v = self.crypto.random_vec(32).map_err(|_| DsError::Bad("rng"))?;
            let b = self.crypto.random_vec(len).map_err(|_| DsError::Bad("rng"))?;
            c.execute("INSERT OR REPLACE INTO logins (user, verifier, blob) VALUES (?1, ?2, ?3)", params![r.user, v, b]).map_err(dberr)?;
        }
        drop(c);
        Ok(())
    }

    /// Quiet closes whose time has come (checked hourly and on lookups).
    pub fn close_due(&self) -> Result<usize, DsError> {
        let due: Vec<String> = {
            let c = self.db.lk();
            let mut st = c.prepare("SELECT user FROM closing WHERE at <= ?1").map_err(dberr)?;
            st.query_map(params![now_secs() as i64], |x| x.get(0)).map_err(dberr)?.collect::<Result<_, _>>().map_err(dberr)?
        };
        for u in &due {
            self.forget_user(u)?;
        }
        Ok(due.len())
    }

    /// Close one of my mailboxes for good (signed with its key).
    pub fn queue_delete(&self, r: QueueDelete) -> Result<(), DsError> {
        Self::fresh(r.ts)?;
        let c = self.db.lk();
        let (auth_pub, _) = Self::queue_keys(&c, &r.qid)?;
        self.verify(&auth_pub, &queue_delete_sig_text(&r.qid, r.ts), &r.sig)?;
        for t in ["items", "queues", "wakes", "intro_qids"] {
            c.execute(&format!("DELETE FROM {t} WHERE qid = ?1"), params![r.qid]).map_err(dberr)?;
        }
        Ok(())
    }

    pub fn unpublish(&self, r: Unpublish) -> Result<(), DsError> {
        Self::fresh(r.ts)?;
        let c = self.db.lk();
        let uik: Vec<u8> = c
            .query_row("SELECT uik FROM users WHERE user = ?1", params![r.user], |x| x.get(0))
            .optional()
            .map_err(dberr)?
            .ok_or(DsError::NotFound)?;
        self.verify(&uik, &unpublish_sig_text(&r.user, &r.device, r.ts), &r.sig)?;
        c.execute("DELETE FROM book WHERE user = ?1 AND device = ?2", params![r.user, r.device]).map_err(dberr)?;
        c.execute("DELETE FROM cards WHERE user = ?1 AND device = ?2", params![r.user, r.device]).map_err(dberr)?;
        Ok(())
    }

    /// One card per phone. The last card is kept (and handed out again) so a
    /// phone that has been offline for a long time can still be added.
    pub fn claim(&self, r: Claim) -> Result<ClaimOk, DsError> {
        // Per looked-up person. Fast guessing of many ids is limited per
        // network address in the TLS proxy in front (this code keeps no IPs).
        // Past the limit the person's phones still answer, with their last
        // card (handed out again, not used up): a stranger draining cards
        // can't stop friends from adding them (v3 검수 S1).
        // Hidden and no right find code: the same answer as no such person.
        let _ = self.close_due();
        self.may_add(&r)?;
        if !self.findable(&r.user, r.find.as_deref())? {
            return Err(DsError::NotFound);
        }
        let keep_all = self.count_claim(&r.user).is_err();
        let mut c = self.db.lk();
        let tx = c.transaction().map_err(dberr)?;
        let devs: Vec<(String, String)> = {
            let mut st = tx.prepare("SELECT device, intro FROM book WHERE user = ?1 ORDER BY device").map_err(dberr)?;
            st.query_map(params![r.user], |x| Ok((x.get(0)?, x.get(1)?))).map_err(dberr)?.collect::<Result<_, _>>().map_err(dberr)?
        };
        if devs.is_empty() {
            return Err(DsError::NotFound);
        }
        let mut out = vec![];
        for (d, intro) in devs {
            let cards: Vec<(i64, Vec<u8>)> = {
                // Past the limit: only the last card (kept for good).
                let q = if keep_all { "SELECT n, kp FROM cards WHERE user = ?1 AND device = ?2 ORDER BY n DESC LIMIT 1" } else { "SELECT n, kp FROM cards WHERE user = ?1 AND device = ?2 ORDER BY n LIMIT 2" };
                let mut st = tx.prepare(q).map_err(dberr)?;
                st.query_map(params![r.user, d], |x| Ok((x.get(0)?, x.get(1)?))).map_err(dberr)?.collect::<Result<_, _>>().map_err(dberr)?
            };
            let Some((n, kp)) = cards.first().cloned() else { continue };
            if cards.len() > 1 && !keep_all {
                tx.execute("DELETE FROM cards WHERE n = ?1", params![n]).map_err(dberr)?;
            }
            let intro: QueueRef = serde_json::from_str(&intro).map_err(|_| DsError::Bad("intro"))?;
            out.push(ClaimedDevice { device: d, key_package: kp, intro });
        }
        tx.commit().map_err(dberr)?;
        Ok(ClaimOk { devices: out })
    }

    /// Every envelope still waiting in any mailbox. Only for the privacy
    /// tests (to check the server holds nothing readable); not on HTTP.
    pub fn audit_stored_envelopes(&self) -> Vec<Vec<u8>> {
        let c = self.db.lk();
        let mut st = c.prepare("SELECT blob FROM items").unwrap();
        st.query_map([], |x| x.get(0)).unwrap().filter_map(|x| x.ok()).collect()
    }

    pub fn seq_init(&self, r: SeqInit) -> Result<SeqOk, DsError> {
        if r.gh.len() != 32 || r.key_hash.len() != 32 {
            return Err(DsError::Bad("sizes"));
        }
        let c = self.db.lk();
        let cur: Option<i64> =
            c.query_row("SELECT epoch FROM seqs WHERE gh = ?1", params![r.gh], |x| x.get(0)).optional().map_err(dberr)?;
        if let Some(e) = cur {
            return Err(DsError::Conflict(e as u64));
        }
        c.execute("INSERT INTO seqs (gh, epoch, key_hash) VALUES (?1, 0, ?2)", params![r.gh, r.key_hash]).map_err(dberr)?;
        Ok(SeqOk { epoch: 0 })
    }

    pub fn seq_commit(&self, r: SeqCommit) -> Result<SeqOk, DsError> {
        if r.next_hash.len() != 32 {
            return Err(DsError::Bad("sizes"));
        }
        let kh = self.sha256(&r.key);
        let c = self.db.lk();
        let (epoch, key_hash): (i64, Vec<u8>) = c
            .query_row("SELECT epoch, key_hash FROM seqs WHERE gh = ?1", params![r.gh], |x| Ok((x.get(0)?, x.get(1)?)))
            .optional()
            .map_err(dberr)?
            .ok_or(DsError::NotFound)?;
        // The same change asked again (its phone lost the answer, e.g. it
        // died or went offline): it already won, say so again. Only the
        // phone that made the change knows `next_hash`; nothing changes here.
        if epoch as u64 == r.epoch.wrapping_add(1) && ct_eq(&key_hash, &r.next_hash) {
            return Ok(SeqOk { epoch: epoch as u64 });
        }
        if epoch as u64 != r.epoch {
            return Err(DsError::Conflict(epoch as u64));
        }
        if !ct_eq(&key_hash, &kh) {
            return Err(DsError::Forbidden);
        }
        c.execute("UPDATE seqs SET epoch = epoch + 1, key_hash = ?2 WHERE gh = ?1", params![r.gh, r.next_hash]).map_err(dberr)?;
        Ok(SeqOk { epoch: epoch as u64 + 1 })
    }
}

/// Write a secret file readable only by its owner.
fn write_secret_file(path: &std::path::Path, k: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path)?.write_all(k)
}

/// Constant-time compare (no early exit on the first different byte).
fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// One report as the operator sees it (JSON): opened, signature checked
/// against the reporter's identity key in the phone book.
pub fn report_line(ds: &Ds, key: &opkey::OpKey, n: i64, blob: &[u8], at: u64) -> serde_json::Value {
    let Some(plain) = key.open(REPORT_MAGIC, REPORT_INFO, blob) else {
        return serde_json::json!({ "n": n, "at": at, "error": "can't open (other key or broken)" });
    };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&plain) else {
        return serde_json::json!({ "n": n, "at": at, "error": "broken" });
    };
    use base64::{Engine, engine::general_purpose::STANDARD};
    let get = |k: &str| v[k].as_str().and_then(|s| STANDARD.decode(s).ok()).unwrap_or_default();
    let (body, sig) = (get("body"), get("sig"));
    let Ok(mut b) = serde_json::from_slice::<serde_json::Value>(&body) else {
        return serde_json::json!({ "n": n, "at": at, "error": "broken" });
    };
    let reporter = b["reporter"].as_str().unwrap_or_default().to_string();
    let signed = ds
        .uik_of(&reporter)
        .is_some_and(|uik| ds.verify(&uik, &report_sig_text(&body), &sig).is_ok());
    // Message body as text when it is text (base64 otherwise).
    if let Some(m) = b["msg"].as_object_mut()
        && let Some(raw) = m.get("body").and_then(|x| x.as_str()).and_then(|s| STANDARD.decode(s).ok())
        && let Ok(t) = String::from_utf8(raw)
    {
        m.insert("text".into(), t.into());
    }
    serde_json::json!({ "n": n, "at": at, "signed_by_reporter": signed, "report": b })
}

#[cfg(test)]
mod lock_tests {
    use super::*;

    /// One request panicking with the database lock held doesn't take the
    /// server down.
    #[test]
    fn server_keeps_going_after_a_panic() {
        let ds = std::sync::Arc::new(Ds::new());
        let d2 = ds.clone();
        let _ = std::thread::spawn(move || {
            let _g = d2.db.lk();
            panic!("a bug in one request");
        })
        .join();
        assert!(ds.db.is_poisoned());
        let q = ds.create_queue(CreateQueue { auth_pub: vec![1; 32], token_hash: vec![2; 32] });
        assert!(q.is_ok());
    }
}

#[cfg(test)]
mod export_tests {
    use super::*;
    #[test]
    fn export_and_import_keep_everything() {
        let ds = Ds::new();
        let before = ds.change_count();
        let q = ds.create_queue(CreateQueue { auth_pub: vec![7; 32], token_hash: vec![1; 32] }).unwrap();
        assert!(ds.change_count() > before);
        let bytes = ds.export().unwrap();
        let back = Ds::import(&bytes).unwrap();
        assert_eq!(back.export().unwrap(), bytes);
        let n: i64 = back.db.lk().query_row("SELECT COUNT(*) FROM queues", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1, "{q:?}");
    }
}

#[cfg(test)]
mod signup_tests {
    use super::*;

    /// One person, one look (실전 시험 2026-12-02).
    #[test]
    fn look_alike_ids_read_the_same() {
        let k = id_skeleton("minji.kim");
        for twin in ["minjikim", "minji_kim", "minji-kim", "m1nji.kim", "rninji.kirn", "MINJI.KIM", "mlnjl.klm"] {
            assert_eq!(id_skeleton(twin), k, "{twin}");
        }
        for other in ["minji.kim2", "minju.kim", "seojun"] {
            assert_ne!(id_skeleton(other), k, "{other}");
        }
    }

    /// The admin page's settings change sign-ups without a restart.
    #[test]
    fn signup_settings_from_the_admin_page() {
        let ds = Ds::new();
        ds.op_set("signups_per_address", "2", "eric").unwrap();
        ds.new_account("seojun", Some("10.0.0.9")).unwrap();
        ds.new_account("seojun2", Some("10.0.0.9")).unwrap();
        assert_eq!(ds.new_account("seojun3", Some("10.0.0.9")), Err(DsError::TooMany));
        ds.op_set("signups_open", "off", "eric").unwrap();
        assert_eq!(ds.new_account("hana_kim", Some("10.0.0.8")), Err(DsError::TooMany));
        ds.op_set("signups_open", "on", "eric").unwrap();
        ds.new_account("hana_kim", Some("10.0.0.8")).unwrap();
        ds.op_set("signups_per_hour", "3", "eric").unwrap();
        assert_eq!(ds.new_account("dahye", Some("10.0.0.7")), Err(DsError::TooMany));
        assert!(ds.op_set("signups_per_hour", "0", "eric").is_err());
        assert!(ds.op_set("anything", "1", "eric").is_err());
        let st = ds.op_stats();
        let v = |k: &str| st.iter().find(|(x, _)| *x == k).unwrap().1.clone();
        assert_eq!(v("새 가입 (오늘)"), "3");
        assert_eq!(v("가입 막힘 (7일, 한도 넘음)"), "3");
    }

    /// IDs, held-back names and sign-ups per address (v3 검수 X1, X2, X4).
    #[test]
    fn new_accounts_follow_the_rules() {
        let ds = Ds::new();
        ds.id_rules(true);
        for bad in ["Minji", "min ji", "m\u{0456}nji", "민지", "x", ".minji", "a_very_long_id_that_goes_past_32_chars"] {
            assert!(ds.new_account(bad, None).is_err(), "{bad}");
        }
        for held in ["burumy", "bu-rumy", "the_admin", "support1"] {
            assert_eq!(ds.new_account(held, None), Err(DsError::Forbidden), "{held}");
        }
        for i in 0..SIGNUPS_PER_ADDRESS {
            ds.new_account(&format!("minji{i}"), Some("10.0.0.1")).unwrap();
        }
        assert_eq!(ds.new_account("minji_more", Some("10.0.0.1")), Err(DsError::TooMany));
        ds.new_account("seojun", Some("10.0.0.2")).unwrap();
        // Our words written with digits (실전 시험 2026-12-02).
        for held in ["adm1n", "supp0rt", "0fficial", "officia1", "bururny"] {
            assert_eq!(ds.new_account(held, None), Err(DsError::Forbidden), "{held}");
        }
        // v2 rules (Eric 2026-12-02): 4 letters or fewer, short numbers,
        // one repeated letter and the 16 lists are held.
        for held in ["mina", "abc", "123456", "aaaaaa", "samsung", "samsung_official", "newjeans", "seoul", "news"] {
            assert_eq!(ds.new_account(held, Some("10.0.0.3")), Err(DsError::Forbidden), "{held}");
        }
        let why = |id: &str| {
            let r = ds.name_check(NameCheck { id: id.into() }).unwrap();
            format!("{}/{}", r.why, r.claim)
        };
        assert_eq!(why("xqzt"), "reserved/sale");
        assert_eq!(why("samsung"), "reserved/owner");
        assert_eq!(why("news"), "reserved/sale");
        assert_eq!(why("adm1n"), "reserved/system");
        assert_eq!(why("eric.kim"), "/");
        // Taken, or reads the same as a taken one.
        ds.db.lk().execute("INSERT INTO users (user, uik) VALUES ('minji.kim', x'00')", []).unwrap();
        ds.db.lk().execute("INSERT OR IGNORE INTO skels (s, user) VALUES (?1, ?2)", params![id_skeleton("minji.kim"), "minji.kim"]).unwrap();
        assert_eq!(why("minji.kim"), "taken/");
        assert_eq!(why("minjikim"), "taken/");
        assert_eq!(why("m1nji_kim"), "taken/");
        // The in-page test world has friends named "burumy".
        let w = Ds::new();
        w.test_world();
        w.new_account("burumy", None).unwrap();
    }
}
