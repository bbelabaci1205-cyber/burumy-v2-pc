// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! "My phones" chat (step 8): a hidden MLS chat with only my own phones in
//! it. Settings and per-chat data that must follow me to every phone (chat
//! folders, mute, pinned chats, drafts list, saved stickers … Matrix "account
//! data") are kept there as room state, end-to-end encrypted. The server sees
//! one more chat handle and nothing else.
//!
//! Made when a phone is created; a linked phone is added like to any chat
//! (and gets its history, so the data comes along). After a recovery the old
//! one is gone with the lost phones and a new one starts empty.
use super::*;

const SELF_MARK: &str = "burumy.self";
const MY: &str = "burumy.my";

impl<D: DsApi> Device<D> {
    /// Is this chat one of my "my phones" chats? (Marked, and every phone in
    /// it is mine: a chat someone else is in is never used for my data.)
    pub(crate) fn is_my_chat(&self, gh: &[u8]) -> bool {
        let Some(c) = self.chats.get(gh) else { return false };
        c.room.creator == self.user
            && c.room.state.contains_key(&format!("{SELF_MARK}\0"))
            && c.mls.members().all(|m| user_of(&identity::ident_of(m.credential.serialized_content())) == self.user)
    }

    fn my_chats(&self) -> Vec<Vec<u8>> {
        let mut v: Vec<Vec<u8>> = self.chats.keys().filter(|g| self.is_my_chat(g)).cloned().collect();
        v.sort();
        v
    }

    /// Make the "my phones" chat (on a new phone, or after recovery).
    pub(crate) async fn make_my_chat(&mut self) -> Result<()> {
        if !self.my_chats().is_empty() {
            return Ok(());
        }
        let id = self.create_chat().await?;
        let (gh, _) = self.chat(&id)?;
        self.send_event(&gh, SELF_MARK, Some(""), b"{}").await?;
        // My other phones, if any are in the phone book.
        let me = self.user.clone();
        self.add(&id, &[&me]).await
    }

    /// My data of this kind (the newest from any of my phones).
    pub fn my_data(&self, kind: &str) -> Option<Vec<u8>> {
        self.my_get(kind)
    }

    /// Set my data of this kind; my other phones get it on their next sync.
    pub async fn set_my_data(&mut self, kind: &str, body: &[u8]) -> Result<()> {
        self.my_set(kind, body).await
    }

    /// My data about one chat (e.g. muted, folder, draft).
    pub fn my_chat_data(&self, chat: &str, kind: &str) -> Option<Vec<u8>> {
        self.my_get(&format!("{chat}/{kind}"))
    }

    pub async fn set_my_chat_data(&mut self, chat: &str, kind: &str, body: &[u8]) -> Result<()> {
        self.my_set(&format!("{chat}/{kind}"), body).await
    }

    fn my_get(&self, key: &str) -> Option<Vec<u8>> {
        let k = format!("{MY}\0{key}");
        self.my_chats()
            .iter()
            .filter_map(|g| self.chats[g].room.state.get(&k))
            .max_by(|a, b| (a.ts, &a.id).cmp(&(b.ts, &b.id)))
            .map(|m| m.body.clone())
    }

    async fn my_set(&mut self, key: &str, body: &[u8]) -> Result<()> {
        if self.my_chats().is_empty() {
            self.make_my_chat().await?;
        }
        let gh = self.my_chats().into_iter().next().ok_or(Error::Other("no my-phones chat"))?;
        self.commit(&gh, Op::CommitPending, vec![]).await?;
        self.send_event(&gh, MY, Some(key), body).await?;
        Ok(())
    }

    /// Turn raw events into what the app sees: the "my phones" chat is
    /// hidden; its changes show up as `MyDataChanged`.
    pub(crate) fn hide_my_chat(&self, ev: Vec<Event>) -> Vec<Event> {
        let mine: Vec<String> = self.my_chats().iter().map(|g| hex(g)).collect();
        let is_mine = |c: &str| mine.iter().any(|m| m == c);
        ev.into_iter()
            .filter_map(|e| match e {
                Event::Message { chat, kind, state_key: Some(key), .. } if is_mine(&chat) => {
                    (kind == MY).then_some(Event::MyDataChanged { key })
                }
                Event::Joined { ref chat }
                | Event::MembersChanged { ref chat }
                | Event::HistoryArrived { ref chat, .. }
                | Event::Message { ref chat, .. }
                | Event::ReadMark { ref chat, .. }
                | Event::Typing { ref chat, .. }
                | Event::Redacted { ref chat, .. }
                    if is_mine(chat) =>
                {
                    None
                }
                e => Some(e),
            })
            .collect()
    }

    /// Chats the app shows (without the hidden "my phones" chat).
    pub fn chats(&self) -> Vec<ChatId> {
        let mut v: Vec<_> = self.chats.keys().filter(|g| !self.is_my_chat(g)).map(|k| hex(k)).collect();
        v.sort();
        v
    }
}

impl<D: DsApi> Device<D> {
    /// Every chat, the hidden one too (for adding/removing my own phones).
    pub(crate) fn all_chats(&self) -> Vec<ChatId> {
        let mut v: Vec<_> = self.chats.keys().map(|k| hex(k)).collect();
        v.sort();
        v
    }
}
