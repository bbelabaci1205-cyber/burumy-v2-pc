// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Log-in with ID and password on a new phone (Eric 2026-12-02 "비밀번호
//! 로그인 추가").
//!
//! The same idea as the recovery code (대화 복구 키), opened with a password
//! instead: my phone puts sealed copies of what a new phone needs (my
//! identity key and who is in my chats) on the server, one per password
//! (normal, hide, delete). Each copy is sealed with a key made from the
//! password by Argon2id on the phone, so the server can't open it. To hand
//! a copy out, the server wants a proof made from the same password; it
//! keeps only the proof's hash and locks after LOGIN_TRIES wrong ones.
//!
//! A new phone that opens a copy becomes me (like a QR-linked phone): it
//! asks my friends' phones to add it to our chats (no old phone is
//! dropped) and asks my own phones to add it to the rest and send history.
//! A copy made for the hide or delete password leaves the hidden chats
//! out, and my phones leave them out too (they kept the list).
//!
//! The server sees three same-size slots for everyone (unused ones are
//! random), so it can't tell who has hide or delete passwords.
//!
//! Server secret (12-03): the copy key and the proof are not made from the
//! password key alone. The phone first asks the server for its half
//! (`harden`: an oblivious PRF, RFC 9497 / ristretto255, per-user key from
//! a secret kept outside the server's database). The server never sees the
//! password key (blinded), and a stolen database alone is useless for
//! guessing passwords: every guess needs the server, which counts it.
use super::*;

/// Argon2id for the log-in key: 64 MiB, 3 passes (RFC 9106 second
/// recommendation, one lane: phones and browsers run one thread here).
const KDF_MIB: u32 = 64;
const KDF_PASSES: u32 = 3;
/// Copies are padded to a multiple of this (sizes say little).
const PAD: usize = 4096;

/// The key made from one password, kept on my phone (sealed in its
/// encrypted store like the recovery code).
#[derive(Clone, Serialize, Deserialize)]
pub struct LoginKey {
    #[serde(with = "b64")]
    rk: Vec<u8>,
    /// 0 normal, 1 hide, 2 delete.
    kind: u8,
    /// Chats a phone opened with this password must not get.
    skip: Vec<ChatId>,
    /// The server's half for this key (asked once, then kept here).
    #[serde(with = "b64", default)]
    hk: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
struct Copy {
    b: Backup,
    kind: u8,
    /// My profile key (hex), so a lone new phone still shows my name.
    #[serde(default)]
    pk: String,
    /// This phone's private mailbox, so a log-in screen can reach my phone
    /// even when the account has no chat yet (검수 2026-12-04).
    #[serde(default)]
    mine: Vec<(String, QueueRef)>,
}

/// Password -> key (slow on purpose). Same ID and password give the same
/// key on any phone. Takes about a second on a phone.
pub fn login_key(user: &str, password: &str) -> Result<Vec<u8>> {
    let c = store::safe_crypto::SafeCrypto::new().map_err(mls)?;
    let mut salt = b"burumy login v1\0".to_vec();
    salt.extend_from_slice(user.to_lowercase().as_bytes());
    let salt = c.hash(HashType::Sha2_256, &salt).map_err(mls)?;
    let params = argon2::Params::new(KDF_MIB * 1024, KDF_PASSES, 1, Some(32)).map_err(|_| Error::Other("argon2"))?;
    let a = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut out = vec![0u8; 32];
    a.hash_password_into(password.as_bytes(), &salt, &mut out).map_err(|_| Error::Other("argon2"))?;
    Ok(out)
}

/// The server's half of a password key: blind, ask, unblind. 64 bytes.
/// `owner` = my identity key (my own phone: not counted as a try).
pub async fn harden<D: DsApi>(ds: &D, user: &str, rk: &[u8], owner: Option<&[u8]>) -> Result<Vec<u8>> {
    use voprf::{EvaluationElement, OprfClient, Ristretto255};
    let mut rng = rand_core_06::OsRng;
    let b = OprfClient::<Ristretto255>::blind(rk, &mut rng).map_err(|_| Error::Other("oprf"))?;
    let blinded = b.message.serialize().to_vec();
    let (ts, sig) = match owner {
        Some(sk) => {
            let ts = now();
            let c = store::safe_crypto::SafeCrypto::new().map_err(mls)?;
            (ts, c.sign(SignatureScheme::ED25519, &login_oprf_sig_text(user, &blinded, ts), sk).map_err(mls)?)
        }
        None => (0, vec![]),
    };
    let got = ds.login_oprf(LoginOprf { user: user.to_string(), blinded, ts, sig }).await?;
    let ev = EvaluationElement::<Ristretto255>::deserialize(&got.evaluated).map_err(|_| Error::Other("oprf answer"))?;
    let out = b.state.finalize(rk, &ev).map_err(|_| Error::Other("oprf answer"))?;
    Ok(out.to_vec())
}

/// Key material for the copy: password key + the server's half.
fn mixed(rk: &[u8], hk: &[u8]) -> Vec<u8> {
    let mut v = rk.to_vec();
    v.extend_from_slice(hk);
    v
}

fn part(rk: &[u8], label: &[u8]) -> Result<Vec<u8>> {
    let c = store::safe_crypto::SafeCrypto::new().map_err(mls)?;
    Ok(c.hmac(HashType::Sha2_256, rk, label).map_err(mls)?.as_slice().to_vec())
}

fn phone_join_text(user: &str, device: &str, kind: u8, ts: u64) -> Vec<u8> {
    let mut v = b"burumy phone join v0".to_vec();
    for s in [user, device] {
        v.extend_from_slice(&(s.len() as u32).to_be_bytes());
        v.extend_from_slice(s.as_bytes());
    }
    v.push(kind);
    v.extend_from_slice(&ts.to_be_bytes());
    v
}

/// Copies are put again at least this often (lifts a lock).
const REPUT_SECS: u64 = 24 * 3600;

/// A PhoneJoin older than this is not taken (replay).
const JOIN_FRESH_SECS: u64 = 7 * 24 * 3600;

impl<D: DsApi> Device<D> {
    /// Keep password log-in copies on the server: one key per password
    /// (made with [`login_key`]), with the chats that password must not
    /// give. An empty list turns log-in by password off. Put now, and again
    /// whenever my chats change (next syncs).
    pub async fn set_login_keys(&mut self, keys: Vec<(Vec<u8>, u8, Vec<ChatId>)>) -> Result<()> {
        if keys.len() > LOGIN_SLOTS || keys.iter().any(|(rk, kind, _)| rk.len() != 32 || *kind > 3) {
            return Err(Error::Other("bad log-in keys"));
        }
        let off = keys.is_empty();
        let had = std::mem::take(&mut self.login_keys);
        self.login_keys = keys
            .into_iter()
            .map(|(rk, kind, skip)| {
                let hk = had.iter().find(|k| k.rk == rk).map(|k| k.hk.clone()).unwrap_or_default();
                LoginKey { rk, kind, skip, hk }
            })
            .collect();
        self.login_put.clear();
        self.save()?;
        if off {
            return self.put_login_slots(vec![]).await;
        }
        self.login_if_needed().await
    }

    /// Set (Some) or remove (None) the key for one kind of password (0
    /// normal, 1 hide, 2 delete), keeping its chats-to-leave-out. Removing
    /// the normal one turns log-in by password off.
    pub async fn set_login_key(&mut self, kind: u8, rk: Option<Vec<u8>>) -> Result<()> {
        if kind > 3 || rk.as_ref().is_some_and(|k| k.len() != 32) {
            return Err(Error::Other("bad log-in key"));
        }
        // Two kinds with one password would be one slot on the server.
        if let Some(rk) = &rk
            && self.login_keys.iter().any(|k| k.kind != kind && k.rk == *rk)
        {
            return Err(Error::Other("password already used"));
        }
        let skip = self.login_keys.iter().find(|k| k.kind == kind).map(|k| k.skip.clone()).unwrap_or_default();
        self.login_keys.retain(|k| k.kind != kind);
        if let Some(rk) = rk {
            self.login_keys.push(LoginKey { rk, kind, skip, hk: vec![] });
            self.login_keys.sort_by_key(|k| k.kind);
        }
        if !self.login_keys.iter().any(|k| k.kind == 0) {
            self.login_keys.clear();
        }
        let keys = self.login_keys.iter().map(|k| (k.rk.clone(), k.kind, k.skip.clone())).collect();
        self.set_login_keys(keys).await
    }

    /// The chats a phone opened with this kind of password must not get
    /// (follows the hide and delete lists). Put up on the next sync when
    /// it changed.
    pub fn set_login_skip(&mut self, kind: u8, mut skip: Vec<ChatId>) -> Result<()> {
        skip.sort();
        skip.dedup();
        let Some(k) = self.login_keys.iter_mut().find(|k| k.kind == kind) else { return Ok(()) };
        if k.skip != skip {
            k.skip = skip;
            self.save()?;
        }
        Ok(())
    }

    /// Is this the key of that kind of password? (Password change: the old
    /// one must be right.)
    pub fn login_key_is(&self, kind: u8, rk: &[u8]) -> bool {
        self.login_keys.iter().any(|k| k.kind == kind && k.rk.len() == rk.len() && k.rk.iter().zip(rk).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0)
    }

    /// Is log-in by password kept up from this phone?
    pub fn has_login(&self) -> bool {
        !self.login_keys.is_empty()
    }

    /// Put fresh copies when what they hold changed.
    pub(crate) async fn login_if_needed(&mut self) -> Result<()> {
        if self.login_keys.is_empty() {
            return Ok(());
        }
        let all: Vec<(String, Vec<(String, QueueRef)>)> = {
            let mut v: Vec<_> = self
                .chats
                .iter()
                .map(|(gh, c)| (hex(gh), c.roster.iter().map(|(a, b)| (a.clone(), b.clone())).collect::<Vec<_>>()))
                .collect();
            v.sort_by(|a, b| a.0.cmp(&b.0));
            v
        };
        // The server's half of each key, once (signed as my own phone: not
        // a try, and works while log-in is locked).
        for i in 0..self.login_keys.len() {
            if self.login_keys[i].hk.is_empty() {
                let hk = harden(&self.ds, &self.user, &self.login_keys[i].rk, Some(&self.uik.0)).await?;
                self.login_keys[i].hk = hk;
                self.save()?;
            }
        }
        let pk = self.profile_key_now().map(|k| hex(&k)).unwrap_or_default();
        let mut plains = vec![];
        for k in &self.login_keys {
            let chats = all.iter().filter(|(id, _)| !k.skip.contains(id)).cloned().collect();
            let b = Backup { user: self.user.clone(), uik_sk: self.uik.0.clone(), uik_pub: self.uik.1.clone(), chats, hist: self.hist_key() };
            plains.push((k.clone(), serde_json::to_vec(&Copy { b, kind: k.kind, pk: pk.clone(), mine: vec![(self.identity(), self.private.r.clone())] }).map_err(mls)?));
        }
        let mut h = vec![];
        for (k, p) in &plains {
            h.extend_from_slice(&k.rk);
            h.extend_from_slice(&k.hk);
            h.extend_from_slice(p);
        }
        let h = self.sha(&h)?;
        // `login_put` = hash of what was put + when (8 bytes). Put again
        // when it changed, or a day later: that also lifts a lock from
        // ten wrong tries once this phone is on.
        let at = self.login_put.get(32..40).and_then(|b| b.try_into().ok()).map(u64::from_be_bytes).unwrap_or(0);
        if self.login_put.get(..32) == Some(&h[..]) && now().saturating_sub(at) < REPUT_SECS {
            return Ok(());
        }
        // All copies the same size, three slots always.
        let size = plains.iter().map(|(_, p)| p.len() + 4).max().unwrap_or(0).div_ceil(PAD) * PAD;
        let rand = self.provider.rand();
        let mut slots = vec![];
        for (k, p) in &plains {
            let m = mixed(&k.rk, &k.hk);
            let key = part(&m, b"burumy login key v2")?;
            let proof = part(&m, b"burumy login proof v2")?;
            let mut padded = (p.len() as u32).to_be_bytes().to_vec();
            padded.extend_from_slice(p);
            padded.resize(size, 0);
            let nonce = rand.random_vec(12).map_err(mls)?;
            let mut blob = nonce.clone();
            blob.extend(
                self.provider
                    .crypto()
                    .aead_encrypt(openmls_traits::types::AeadType::ChaCha20Poly1305, &key, &padded, &nonce, self.user.as_bytes())
                    .map_err(mls)?,
            );
            slots.push(LoginSlot { verifier: self.sha(&proof)?, blob });
        }
        let blob_len = slots[0].blob.len();
        while slots.len() < LOGIN_SLOTS {
            slots.push(LoginSlot { verifier: rand.random_vec(32).map_err(mls)?, blob: rand.random_vec(blob_len).map_err(mls)? });
        }
        // Order says nothing either.
        slots.sort_by(|a, b| a.verifier.cmp(&b.verifier));
        self.put_login_slots(slots).await?;
        let mut mark = h;
        mark.extend_from_slice(&now().to_be_bytes());
        self.login_put = mark;
        self.save()
    }

    async fn put_login_slots(&self, slots: Vec<LoginSlot>) -> Result<()> {
        let ts = now();
        let sig = self
            .provider
            .crypto()
            .sign(SignatureScheme::ED25519, &login_put_sig_text(&self.user, &slots, ts), &self.uik.0)
            .map_err(mls)?;
        self.ds.login_put(LoginPut { user: self.user.clone(), slots, ts, sig }).await?;
        Ok(())
    }

    /// A brand-new phone with my ID and the key from my password: becomes
    /// me and asks to be put in my chats. Returns the phone and which kind
    /// of password it was (0 normal, 1 hide, 2 delete). Wrong password:
    /// [`Error::WrongPassword`] with the tries left; locked: server 423;
    /// no copies put up: server 404.
    pub async fn login(user: &str, rk: &[u8], device: &str, ds: D, db: Db) -> Result<(Self, u8)> {
        let hk = harden(&ds, user, rk, None).await?;
        let m = mixed(rk, &hk);
        let proof = part(&m, b"burumy login proof v2")?;
        let key = part(&m, b"burumy login key v2")?;
        let got = ds.login_get(LoginGet { user: user.to_string(), proof }).await?;
        if got.blob.is_empty() {
            return Err(Error::WrongPassword(got.left));
        }
        if got.blob.len() < 12 + 16 {
            return Err(Error::Other("log-in copy damaged"));
        }
        let c = store::safe_crypto::SafeCrypto::new().map_err(mls)?;
        let padded = c
            .aead_decrypt(openmls_traits::types::AeadType::ChaCha20Poly1305, &key, &got.blob[12..], &got.blob[..12], user.as_bytes())
            .map_err(|_| Error::Other("log-in copy damaged"))?;
        let n = u32::from_be_bytes(padded.get(..4).ok_or(Error::Other("log-in copy damaged"))?.try_into().map_err(mls)?) as usize;
        let copy: Copy = serde_json::from_slice(padded.get(4..4 + n).ok_or(Error::Other("log-in copy damaged"))?).map_err(mls)?;
        let b = copy.b;
        if b.user != user {
            return Err(Error::Other("log-in copy damaged"));
        }
        if copy.kind == 3 {
            // The account password (Eric 12-04): looks like a wrong
            // password here; my own phones are told to close the account
            // quietly. Nothing joins, nothing is kept on this device.
            let ts = now();
            let sig = c.sign(SignatureScheme::ED25519, &phone_join_text(&b.user, device, 3, ts), &b.uik_sk).map_err(mls)?;
            let order = Sealed::PhoneJoin { device: device.to_string(), kind: 3, ts, sig };
            let provider = new_provider(vec![])?;
            let mut told: Vec<String> = vec![];
            let rosters = b.chats.iter().flat_map(|(_, r)| r.iter()).chain(copy.mine.iter());
            for (ident, q) in rosters {
                if user_of(ident) == b.user && !told.contains(ident) {
                    told.push(ident.clone());
                    let _ = post_with(&provider, &ds, q, &order).await;
                }
            }
            return Err(Error::WrongPassword(got.left));
        }
        let link = LinkSecret { user: b.user.clone(), uik_private: b.uik_sk.clone(), uik_public: b.uik_pub.clone() };
        let me = Self::create_linked(&link, device, ds, db).await?;
        let mut me = me;
        me.expect = b.chats.iter().map(|(gid, _)| (gid.clone(), now())).collect();
        me.hist_came_back(&b.hist, &b.chats.iter().map(|(g, _)| g.clone()).collect::<Vec<_>>(), true);
        me.save()?;
        if let Some(k) = unhex(&copy.pk) {
            let _ = me.restore_profile_key(&k).await;
        }
        // My own phones: "add me" (they know what this password must not
        // get). Each phone once, at its private mailbox.
        let ts = now();
        let sig = c.sign(SignatureScheme::ED25519, &phone_join_text(&b.user, device, copy.kind, ts), &b.uik_sk).map_err(mls)?;
        let join = Sealed::PhoneJoin { device: device.to_string(), kind: copy.kind, ts, sig };
        let mut told: Vec<String> = vec![];
        for (ident, q) in b.chats.iter().flat_map(|(_, r)| r.iter()).chain(copy.mine.iter()) {
            if user_of(ident) == b.user && !ident.ends_with(&format!("/{device}")) && !told.contains(ident) {
                told.push(ident.clone());
                let _ = me.post(q, &join).await;
            }
        }
        // Friends' phones: put this phone in our chats too (in case all my
        // phones are off or gone). Nobody is dropped.
        for (gid, roster) in &b.chats {
            let Some(gh) = unhex(gid) else { continue };
            let sig = c.sign(SignatureScheme::ED25519, &rejoin_text(&gh, &b.user, device, &[]), &b.uik_sk).map_err(mls)?;
            let s = Sealed::Rejoin { gh: gh.clone(), user: b.user.clone(), device: device.to_string(), drop: vec![], sig, ask: me.my_ask().ok() };
            for (ident, q) in roster {
                if user_of(ident) != b.user {
                    let _ = me.post(q, &s).await;
                }
            }
        }
        Ok((me, copy.kind))
    }

    /// My existing phone: a new phone of mine logged in by password.
    pub(crate) fn take_phone_join(&mut self, device: String, kind: u8, ts: u64, sig: Vec<u8>, ev: &mut Vec<Event>) {
        let ok = self
            .provider
            .crypto()
            .verify_signature(SignatureScheme::ED25519, &phone_join_text(&self.user, &device, kind, ts), &self.uik.1, &sig)
            .is_ok();
        if ok && kind == 3 && now().saturating_sub(ts) <= JOIN_FRESH_SECS && !device.is_empty() {
            // The account password at a log-in screen: no phone joins; this
            // phone closes the account quietly (the engine runs it).
            ev.push(Event::CloseOrdered);
            return;
        }
        if !ok || kind > 2 || device == self.device || device.is_empty() || device.contains('/') || now().saturating_sub(ts) > JOIN_FRESH_SECS {
            return;
        }
        if self.links_todo.contains(&device) {
            return;
        }
        // What this password must not give; a kind this phone has no key
        // for (set on another phone) leaves out every chat any of my keys
        // leaves out.
        let skip: Vec<ChatId> = match self.login_keys.iter().find(|k| k.kind == kind) {
            Some(k) => k.skip.clone(),
            None if kind == 0 => vec![],
            None => {
                let mut v: Vec<ChatId> = self.login_keys.iter().flat_map(|k| k.skip.clone()).collect();
                v.sort();
                v.dedup();
                v
            }
        };
        self.link_skip.retain(|(d, _)| *d != device);
        if !skip.is_empty() {
            self.link_skip.push((device.clone(), skip));
        }
        self.links_todo.push(device.clone());
        let _ = self.save();
        ev.push(Event::PhoneJoined { device, kind });
    }
}
