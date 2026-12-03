// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! "PC에서 숨기기" and the phone's remote buttons for my PC (2026-12-03).
//!
//! - Per chat, my phone can keep the chat off my PCs. The list lives in my
//!   own sealed data (only my devices read it). My phones take every PC of
//!   mine out of those chats (so a PC never gets their keys again), and a
//!   PC that sees the list leaves them itself and wipes its copy at once
//!   (even before a phone has taken it out). A new PC is linked without
//!   them.
//! - "PC 지금 잠그기": a time in my data; each PC locks when it sees a newer
//!   one than it already followed.
//! - "PC 연결 끊기" is `remove_my_phone`: the PC is taken out of every chat,
//!   the "my phones" chat too, and on seeing that it signs itself out
//!   (`Event::Unlinked`).
//! A PC that is off gets all of this on its next sync, before it shows
//! anything new.
use super::*;

const HIDDEN: &str = "burumy.pc_hidden";
const LOCK: &str = "burumy.pc_lock";

/// PCs are linked with names "pc…" (see the app's approvePcLogin).
pub fn is_pc(device: &str) -> bool {
    device.starts_with("pc")
}

impl<D: DsApi> Device<D> {
    /// Chats kept off my PCs.
    pub fn pc_hidden(&self) -> Vec<ChatId> {
        self.my_data(HIDDEN).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Keep this chat off my PCs (or let them have it again). From a phone
    /// only: a PC can't change what is kept from it.
    pub async fn set_pc_hidden(&mut self, chat: &str, on: bool) -> Result<()> {
        if is_pc(&self.device) {
            return Err(Error::Other("only a phone can change this"));
        }
        let (gh, _) = self.chat(chat)?;
        let id = hex(&gh);
        let mut list = self.pc_hidden();
        list.retain(|c| *c != id);
        if on {
            list.push(id.clone());
        }
        self.set_my_data(HIDDEN, &serde_json::to_vec(&list).map_err(mls)?).await?;
        if on {
            self.take_pcs_out().await?;
        } else {
            // My PCs come back in (they get what is said from now on).
            let me = self.user.clone();
            let _ = self.add(&id, &[&me]).await;
        }
        Ok(())
    }

    /// "PC 지금 잠그기" from a phone.
    pub async fn lock_my_pcs(&mut self) -> Result<()> {
        if is_pc(&self.device) {
            return Err(Error::Other("only a phone can change this"));
        }
        self.set_my_data(LOCK, now_ms().to_string().as_bytes()).await
    }

    /// My PCs (device names).
    pub fn my_pcs(&self) -> Vec<String> {
        self.my_devices().into_iter().filter(|d| is_pc(d) && *d != self.device).collect()
    }

    /// After every sync: carry out the phone's orders.
    pub(crate) async fn guard_pc(&mut self, ev: &mut Vec<Event>) -> Result<()> {
        if is_pc(&self.device) {
            for id in self.pc_hidden() {
                let Some(gh) = unhex(&id) else { continue };
                if self.chats.contains_key(&gh) {
                    let _ = self.leave(&id).await;
                    // leave() keeps nothing; make sure the copy is gone.
                    let _ = self.db.drop_msgs(&gh);
                    ev.push(Event::Removed { chat: id });
                }
            }
            let at: u64 = self.my_data(LOCK).and_then(|b| String::from_utf8(b).ok()).and_then(|s| s.parse().ok()).unwrap_or(0);
            if at > self.pc_lock_seen {
                self.pc_lock_seen = at;
                self.save()?;
                ev.push(Event::LockNow);
            }
            Ok(())
        } else {
            self.take_pcs_out().await
        }
    }

    /// Take my PCs out of the chats kept off them (a phone does this).
    async fn take_pcs_out(&mut self) -> Result<()> {
        let me = self.user.clone();
        for id in self.pc_hidden() {
            let Some(gh) = unhex(&id) else { continue };
            let Some(c) = self.chats.get(&gh) else { continue };
            let leaves: Vec<LeafNodeIndex> = c
                .mls
                .members()
                .filter(|m| {
                    let ident = identity::ident_of(m.credential.serialized_content());
                    user_of(&ident) == me && ident.split_once('/').is_some_and(|(_, d)| is_pc(d))
                })
                .map(|m| m.index)
                .collect();
            // A PC that already asked to leave (it saw the list first):
            // carry out its ask instead of removing it twice.
            let asked: Vec<LeafNodeIndex> = c
                .mls
                .pending_proposals()
                .filter_map(|p| match p.proposal() {
                    Proposal::Remove(r) => Some(r.removed()),
                    _ => None,
                })
                .collect();
            if leaves.iter().any(|l| asked.contains(l)) {
                self.commit(&gh, Op::CommitPending, vec![]).await?;
                continue;
            }
            if !leaves.is_empty() {
                self.commit(&gh, Op::Remove(leaves), vec![]).await?;
            }
        }
        Ok(())
    }

    /// (A PC) at start, before showing anything: take the phone's newest
    /// orders first. What the sync found comes with the next `sync`.
    pub async fn pc_presync(&mut self) -> Result<()> {
        if !is_pc(&self.device) {
            return Ok(());
        }
        let ev = self.sync().await?;
        self.held.extend(ev);
        Ok(())
    }

    /// Chats a new device must not get (when it is a PC).
    pub fn skip_for_new_device(&self, device: &str) -> Vec<ChatId> {
        if is_pc(device) { self.pc_hidden() } else { vec![] }
    }
}
