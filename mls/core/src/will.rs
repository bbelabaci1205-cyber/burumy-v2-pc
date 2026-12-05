// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Quiet close (Eric 12-04): the account password takes an account off the
//! phone, and that account then leaves its chats one at a time much later
//! (first after ~14 days, then ~2 days apart), with no phone holding it.
//!
//! How, with nobody holding the account's keys afterwards:
//! - Before its keys are thrown away, the phone puts a "will" in every chat:
//!   room state `burumy.will` (its own key = its ID), end-to-end encrypted
//!   like any message. It says when this person is to be let go. The app
//!   never shows it (unknown state kinds are not drawn), it rings nothing.
//! - When that time comes, the member with the lowest place in the tree
//!   takes the person out on their next sync (the others an hour later
//!   each, in case it is offline). Because the will is the person's own
//!   signed wish, every phone counts it as leaving by choice (no "removed"
//!   warning, and nobody needs the level to remove people).
//! - The server is told only "this account ends at T" (`account_close`):
//!   until then the ID is found and the profile shows as before; at T it is
//!   deleted like a normal account delete (ID held a year).
//!
//! The server never learns which chats, or that a will exists. MLS epochs
//! don't matter: the will lives in room state, which every phone keeps and
//! hands to anyone added later.
use super::*;
use std::collections::BTreeSet;

/// Room state kind of a will; the key is the leaving user's ID.
pub const WILL: &str = "burumy.will";

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Will {
    /// When to let me go (seconds since 1970).
    pub at: u64,
    /// How long each member waits after the one before it (seconds): an
    /// hour normally, a second in fast tests.
    #[serde(default = "default_step")]
    pub step: u64,
    /// The identity key of the person who left it. A will counts only
    /// while the user's phones in the chat carry this key, so whoever gets
    /// the ID after the 1-year hold is never let go by an old will
    /// (검수 2026-12-04).
    #[serde(default)]
    pub key: Option<[u8; 32]>,
}

fn default_step() -> u64 {
    3600
}

/// The schedule of a quiet close. Real use: `QuietPlan::REAL`.
#[derive(Debug, Clone, Copy)]
pub struct QuietPlan {
    /// First chat after `first` ± `first_spread` seconds.
    pub first: u64,
    pub first_spread: u64,
    /// Then one chat every `gap` ± `gap_spread` seconds.
    pub gap: u64,
    pub gap_spread: u64,
    /// See `Will::step`.
    pub step: u64,
}

const DAY: u64 = 24 * 3600;

impl QuietPlan {
    /// 14 days ± 2, then 2 days ± 6 hours (the same as the delete
    /// password's quiet leaves on the old engine).
    pub const REAL: QuietPlan = QuietPlan { first: 14 * DAY, first_spread: 2 * DAY, gap: 2 * DAY, gap_spread: DAY / 4, step: 3600 };
    /// Test builds' "fast" switch: days become seconds.
    pub const FAST: QuietPlan = QuietPlan { first: 14, first_spread: 2, gap: 2, gap_spread: 1, step: 1 };

    /// The plan for `chats` chats, with gaps made shorter when needed so
    /// that the latest possible close time stays a day inside
    /// `ACCOUNT_CLOSE_MAX_SECS`.
    pub fn fit(self, chats: u64) -> QuietPlan {
        let budget = burumy_mls_proto::ACCOUNT_CLOSE_MAX_SECS - DAY;
        let fixed = self.first + self.first_spread;
        let worst = fixed + (chats + 1) * (self.gap + self.gap_spread);
        if worst <= budget || self.gap == 0 {
            return self;
        }
        let room = budget.saturating_sub(fixed) / (chats + 1);
        // Keep the spread's share of the gap.
        let spread = room * self.gap_spread / (self.gap + self.gap_spread);
        QuietPlan { gap: room - spread, gap_spread: spread, ..self }
    }
}

impl<D: DsApi> Device<D> {
    fn jitter(&self, centre: u64, spread: u64) -> Result<u64> {
        if spread == 0 {
            return Ok(centre);
        }
        let r = u64::from_be_bytes(self.provider.rand().random_array::<8>().map_err(mls)?) % (spread * 2 + 1);
        Ok(centre.saturating_sub(spread) + r)
    }

    /// Plan the quiet close of this account, then give it up on this phone:
    /// a will in every chat (random order), my other phones (PC) taken
    /// out, push wake-ups off, recovery backup off the server, and the
    /// server told when to delete the account. Returns that time. The app
    /// throws this phone's store away afterwards.
    pub async fn quiet_close(&mut self, plan: QuietPlan) -> Result<u64> {
        let mut chats: Vec<(u64, ChatId)> = vec![];
        for id in self.chats() {
            let k = u64::from_be_bytes(self.provider.rand().random_array::<8>().map_err(mls)?);
            chats.push((k, id));
        }
        chats.sort();
        // Many chats: squeeze the gaps so the whole plan (and the close
        // after it) stays inside what the server accepts, else the server
        // refuses the close after every chat already got a will (검수
        // 2026-12-04 H1: ~190+ chats with the real plan).
        let plan = plan.fit(chats.len() as u64);
        let mut at = now() + self.jitter(plan.first, plan.first_spread)?;
        let me = self.user.clone();
        for (_, id) in &chats {
            let body = serde_json::to_vec(&Will { at, step: plan.step, key: self.identity_key().try_into().ok() }).map_err(mls)?;
            self.send_state(id, WILL, &me, &body).await?;
            at += self.jitter(plan.gap, plan.gap_spread)?;
        }
        // My other phones (a PC) stop too: no ring, no message there.
        for dev in self.my_devices() {
            if dev != self.device {
                let _ = self.remove_my_phone(&dev).await;
            }
        }
        // No wake-ups to this phone for this account any more.
        let _ = self.set_wake(&[]).await;
        if !self.flush().await {
            return Err(Error::Other("offline: try again when online"));
        }
        if let Some(rk) = self.recovery.take() {
            let slot = self.provider.crypto().hmac(HashType::Sha2_256, &rk, b"burumy backup slot v0").map_err(mls)?.as_slice().to_vec();
            let token = self.provider.crypto().hmac(HashType::Sha2_256, &rk, b"burumy backup put v0").map_err(mls)?.as_slice().to_vec();
            match self.ds.backup_delete(BackupDelete { slot, token }).await {
                Ok(()) | Err(DsErr { code: 404, .. }) => {}
                Err(e) => return Err(e.into()),
            }
        }
        self.login_keys.clear();
        self.save()?;
        // The account ends a while after the last chat let it go.
        let close = at + self.jitter(plan.gap, plan.gap_spread)?;
        let ts = now();
        let sig = self
            .provider
            .crypto()
            .sign(SignatureScheme::ED25519, &account_close_sig_text(&self.user, close, ts), &self.uik.0)
            .map_err(mls)?;
        self.ds.account_close(AccountClose { user: self.user.clone(), at: close, ts, sig }).await?;
        Ok(close)
    }

    /// The will `user` left in this chat, if any.
    pub(crate) fn will_of(&self, gh: &[u8], user: &str) -> Option<Will> {
        let m = self.chats.get(gh)?.room.state.get(&format!("{WILL}\0{user}"))?;
        if m.redacted || user_of(&m.from) != user {
            return None;
        }
        let w: Will = serde_json::from_slice(&m.body).ok()?;
        if let Some(k) = w.key {
            let c = &self.chats.get(gh)?.mls;
            let same = c.members().any(|x| {
                let cred = x.credential.serialized_content();
                user_of(&identity::ident_of(cred)) == user && identity::uik_of(cred) == Some(k)
            });
            if !same {
                return None;
            }
        }
        Some(w)
    }

    /// Users of this chat who left a will (they count as leaving by choice).
    pub(crate) fn will_leavers(&self, gh: &[u8]) -> BTreeSet<String> {
        let Some(c) = self.chats.get(gh) else { return BTreeSet::new() };
        room::users_in(&c.mls).into_iter().filter(|u| self.will_of(gh, u).is_some()).collect()
    }

    /// On each sync: let go of people whose will is due.
    pub(crate) async fn run_wills(&mut self) -> Result<()> {
        let t = now();
        for id in self.chats() {
            let Some(gh) = unhex(&id) else { continue };
            let Some(c) = self.chats.get(&gh) else { continue };
            let users = room::users_in(&c.mls);
            let mut due = vec![];
            for u in &users {
                if *u == self.user {
                    continue;
                }
                if let Some(w) = self.will_of(&gh, u)
                    && w.at <= t
                {
                    due.push((u.clone(), w));
                }
            }
            if due.is_empty() {
                continue;
            }
            // My turn: members (not leaving) by their lowest place in the tree.
            let mut lowest: BTreeMap<String, u32> = BTreeMap::new();
            for m in c.mls.members() {
                let u = user_of(&identity::ident_of(m.credential.serialized_content())).to_string();
                let e = lowest.entry(u).or_insert(u32::MAX);
                *e = (*e).min(m.index.u32());
            }
            let mut order: Vec<(u32, String)> =
                lowest.into_iter().filter(|(u, _)| !due.iter().any(|(d, _)| d == u)).map(|(u, i)| (i, u)).collect();
            order.sort();
            let rank = order.iter().position(|(_, u)| *u == self.user).unwrap_or(0) as u64;
            // Everyone due goes in ONE change: several changes in a row
            // made messages sent just before them unreadable (a phone keeps
            // only 3 old key steps; 검수 2026-12-04 M1: 4 of 200 lost when
            // 4 people went at once).
            let go: Vec<String> = due.into_iter().filter(|(_, w)| t >= w.at + rank.min(6) * w.step).map(|(u, _)| u).collect();
            if !go.is_empty() {
                self.commit(&gh, Op::RemoveUser(go), vec![]).await?;
            }
        }
        Ok(())
    }
}
