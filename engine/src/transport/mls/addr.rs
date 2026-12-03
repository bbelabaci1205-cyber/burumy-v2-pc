// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Public addresses, invite links, search and join requests on MLS
//! (mls/core/src/joins.rs), shaped like the Matrix calls the engine makes:
//! an alias "#name:server" is an address/code in our server's address
//! book; joining always asks first (an admin's phone lets people in on its
//! next sync), so `join_alias` answers "forbidden" and the engine knocks.
use burumy_mls::joins::{AddrInfo, JoinLink, MAX_ADDR_PHOTO, MAX_WEB_PHOTO, WebPost, addr_name_ok};

use super::*;

/// Engine room state these calls follow (engine/src/links.rs).
const INVITE_STATE: &str = "app.burumy.invite";
const CANONICAL_ALIAS: &str = "m.room.canonical_alias";
const CHANNEL_TYPE: &str = "app.burumy.channel";
/// Channel web page (engine/src/links.rs): switch and shown posts.
const WEB_STATE: &str = "app.burumy.web";
/// Room tools (join helper switches and join questions live here).
const ROOM_CONFIG_STATE: &str = "app.burumy.room_config";
const WEB_POST: &str = "app.burumy.web_post";
/// Our own mark: this room's public address is listed in search.
pub(super) const LISTED: &str = "burumy.listed";

/// "#name:server" (or "name") -> "name".
pub(super) fn alias_name(alias: &str) -> Result<String> {
    let a = alias.trim().trim_start_matches('#');
    let n = a.split(':').next().unwrap_or_default().to_string();
    if !addr_name_ok(&n) {
        bail!("bad address");
    }
    Ok(n)
}

/// A listing photo travels inside search answers as a data link, so a
/// stranger's phone fetches nothing extra (the server sees no "who looked").
const PHOTO_LINK: &str = "data:image/jpeg;base64,";

pub(super) fn photo_link(photo: &[u8]) -> Option<String> {
    (!photo.is_empty()).then(|| format!("{PHOTO_LINK}{}", base64::engine::general_purpose::STANDARD.encode(photo)))
}

/// The bytes of a listing photo link (None = not one).
pub(super) fn photo_from_link(link: &str) -> Option<Vec<u8>> {
    let b = base64::engine::general_purpose::STANDARD.decode(link.strip_prefix(PHOTO_LINK)?).ok()?;
    (b.len() <= MAX_ADDR_PHOTO).then_some(b)
}

/// The room photo made small enough for the public listing (a JPEG of at
/// most MAX_ADDR_PHOTO bytes), or nothing when it can't be read.
pub(super) fn small_photo(data: &[u8]) -> Vec<u8> {
    shrink(data, &[(320, 80), (240, 70), (160, 60)], MAX_ADDR_PHOTO)
}

/// A web page post's photo: bigger than a listing photo, still small.
fn web_photo(data: &[u8]) -> Vec<u8> {
    shrink(data, &[(800, 75), (640, 70), (480, 65), (320, 60)], MAX_WEB_PHOTO)
}

fn shrink(data: &[u8], steps: &[(u32, u8)], max: usize) -> Vec<u8> {
    use image::{ImageReader, Limits, codecs::jpeg::JpegEncoder};
    if data.is_empty() || data.len() > 16 * 1024 * 1024 {
        return vec![];
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(256 * 1024 * 1024);
    let mut r = match ImageReader::new(std::io::Cursor::new(data)).with_guessed_format() {
        Ok(r) => r,
        Err(_) => return vec![],
    };
    r.limits(limits);
    let Ok(img) = r.decode() else { return vec![] };
    for &(side, quality) in steps {
        let small = img.thumbnail(side, side).to_rgb8();
        let mut out = Vec::new();
        if JpegEncoder::new_with_quality(&mut out, quality).encode_image(&small).is_ok() && out.len() <= max {
            return out;
        }
    }
    vec![]
}

impl MlsTransport {
    pub(super) fn alias_of(&self, name: &str) -> String {
        format!("#{name}:{}", self.0.host)
    }

    fn approval_on(d: &Dev, hex: &str) -> bool {
        Self::st(d, hex, kinds::JOIN_RULE, "").and_then(|v| v["join_rule"].as_str().map(str::to_string)).as_deref() == Some("knock")
    }

    /// What a listed room shows to anyone. The photo is the room's public
    /// photo (only public rooms have one, see Engine::plain_room_photo).
    async fn listing(&self, d: &mut Dev, hex: &str) -> AddrInfo {
        let info = self.info_of(d, hex);
        let photo = match Self::st(d, hex, kinds::AVATAR, "").and_then(|v| v["url"].as_str().and_then(media_from_link)) {
            Some(r) => d.download(&r).await.map(|b| small_photo(&b)).unwrap_or_default(),
            None => vec![],
        };
        AddrInfo {
            name: info.name.unwrap_or_default().chars().take(128).collect(),
            about: info.topic.unwrap_or_default().chars().take(400).collect(),
            members: info.joined_count,
            channel: Self::st(d, hex, kinds::CREATE, "").is_some_and(|v| v["type"] == CHANNEL_TYPE),
            approval: Self::approval_on(d, hex),
            photo,
        }
    }

    /// The rules of one code from the engine's state (invite links keep
    /// their end time, people limit and cancel mark in INVITE_STATE).
    fn link_rules(d: &Dev, hex: &str, code: &str) -> JoinLink {
        let had = d.join_links(hex).ok().and_then(|l| l.into_iter().find(|(c, _)| c == code)).map(|(_, l)| l).unwrap_or_default();
        let inv = code.strip_prefix("j_").and_then(|c| Self::st(d, hex, INVITE_STATE, c));
        JoinLink {
            approval: Self::approval_on(d, hex),
            max_uses: inv.as_ref().and_then(|v| v["max"].as_u64()).unwrap_or(0),
            until: inv.as_ref().and_then(|v| v["until"].as_u64()).unwrap_or(0),
            uses: had.uses,
            ended: inv.as_ref().is_some_and(|v| v["revoked"] == true),
            label: inv.as_ref().and_then(|v| v["name"].as_str().map(str::to_string)).unwrap_or_default(),
            questions: Self::st(d, hex, ROOM_CONFIG_STATE, "").and_then(|cfg| d.gate_public(&cfg, code)),
        }
    }

    /// Write one code's rules (and listing) again from the room's state.
    async fn put_code(&self, d: &mut Dev, hex: &str, code: &str) -> Result<()> {
        let listed = Self::st(d, hex, LISTED, "").is_some_and(|v| v["on"] == true)
            && Self::st(d, hex, CANONICAL_ALIAS, "").and_then(|v| v["alias"].as_str().and_then(|a| alias_name(a).ok())).as_deref() == Some(code);
        let listing = if listed { Some(self.listing(d, hex).await) } else { None };
        let rules = Self::link_rules(d, hex, code);
        d.set_join_link(hex, code, &rules, listing).await?;
        Ok(())
    }

    /// After a state change the engine made: keep codes' rules and the
    /// public listing in step.
    pub(super) async fn after_state(&self, d: &mut Dev, hex: &str, kind: &str, key: &str) -> Result<()> {
        let open: Vec<String> = d.join_links(hex)?.into_iter().filter(|(_, l)| !l.ended).map(|(c, _)| c).collect();
        let affected: Vec<String> = match kind {
            INVITE_STATE => vec![format!("j_{key}")].into_iter().filter(|c| open.contains(c)).collect(),
            k if k == kinds::JOIN_RULE || k == kinds::NAME || k == kinds::TOPIC || k == kinds::AVATAR || k == CANONICAL_ALIAS || k == LISTED || k == ROOM_CONFIG_STATE => open,
            _ => vec![],
        };
        for code in affected {
            self.put_code(d, hex, &code).await?;
        }
        if kind == WEB_STATE || kind == WEB_POST || kind == LISTED {
            self.web_sync(d, hex, kind, key).await?;
        }
        Ok(())
    }

    /// The public address of a chat (its canonical alias), if any.
    fn public_code(d: &Dev, hex: &str) -> Option<String> {
        Self::st(d, hex, CANONICAL_ALIAS, "").and_then(|v| v["alias"].as_str().and_then(|a| alias_name(a).ok()))
    }

    /// One shown post as the web page gets it (words + a small photo).
    async fn web_post_of(&self, d: &mut Dev, key: &str, c: &Value) -> Option<WebPost> {
        let ts = c["ts"].as_u64()?;
        let photo = match c["photo"].as_str().and_then(media_from_link) {
            Some(r) => d.download(&r).await.map(|b| web_photo(&b)).unwrap_or_default(),
            None => vec![],
        };
        Some(WebPost { id: key.trim_start_matches('$').to_string(), text: c["text"].as_str().unwrap_or_default().to_string(), ts, photo })
    }

    /// Channel web page on MLS: the admin's phone that made the change
    /// hands it to our server (signed with the address key). Only shown
    /// posts leave encryption; everything else stays in the chat.
    async fn web_sync(&self, d: &mut Dev, hex: &str, kind: &str, key: &str) -> Result<()> {
        let Some(code) = Self::public_code(d, hex) else { return Ok(()) };
        let on = Self::st(d, hex, WEB_STATE, "").is_some_and(|v| v["on"] == true);
        if kind == WEB_POST {
            if !on {
                return Ok(());
            }
            let c = Self::st(d, hex, WEB_POST, key).unwrap_or(Value::Null);
            return match self.web_post_of(d, key, &c).await {
                Some(p) => Ok(d.set_web_page(hex, &code, true, Some(p), vec![]).await?),
                None => Ok(d.set_web_page(hex, &code, true, None, vec![key.trim_start_matches('$').to_string()]).await?),
            };
        }
        // Switched (or listing changed): the whole page again.
        let listed = Self::st(d, hex, LISTED, "").is_some_and(|v| v["on"] == true);
        if !on || !listed {
            return match d.set_web_page(hex, &code, false, None, vec![]).await {
                Err(burumy_mls::Error::Ds(e)) if e.code == 404 => Ok(()),
                r => Ok(r?),
            };
        }
        d.set_web_page(hex, &code, true, None, vec![]).await?;
        let posts: Vec<(String, Value)> = d
            .state_all(hex)?
            .into_iter()
            .filter(|m| m.kind == WEB_POST && !m.redacted)
            .filter_map(|m| Some((m.state_key.clone()?, content_of(&m.body))))
            .collect();
        for (k, c) in posts {
            if let Some(p) = self.web_post_of(d, &k, &c).await {
                d.set_web_page(hex, &code, true, Some(p), vec![]).await?;
            }
        }
        Ok(())
    }

    pub(super) async fn addr_create(&self, alias: &str, room: &RoomId) -> Result<()> {
        let code = alias_name(alias)?;
        let hex = self.hex(room)?;
        self.with(async |d| {
            if d.address_taken(&code).await? && !d.address_free(&hex, &code).await? {
                bail!("address taken");
            }
            let rules = JoinLink { ended: false, ..Self::link_rules(d, &hex, &code) };
            d.set_join_link(&hex, &code, &rules, None).await?;
            Ok(())
        })
        .await
    }

    pub(super) async fn addr_remove(&self, alias: &str) -> Result<()> {
        let code = alias_name(alias)?;
        self.with(async |d| {
            let chat = d.address_chat(&code).await?;
            if d.chats().contains(&chat) {
                d.end_join_link(&chat, &code).await?;
            }
            Ok(())
        })
        .await
    }

    pub(super) async fn addr_set_listed(&self, room: &RoomId, listed: bool) -> Result<()> {
        self.send_state(room, LISTED, "", json!({ "on": listed })).await.map(|_| ())
    }

    pub(super) async fn addr_search(&self, term: &str, limit: u32) -> Result<Vec<PublicRoom>> {
        let to_room = |name: &str, info: AddrInfo, chat: &str| PublicRoom {
            id: Some(self.rid(chat)),
            name: Some(info.name).filter(|n| !n.is_empty()),
            topic: Some(info.about).filter(|n| !n.is_empty()),
            alias: Some(self.alias_of(name)),
            avatar_url: photo_link(&info.photo),
            members: info.members,
            room_type: info.channel.then(|| CHANNEL_TYPE.to_string()),
            join_rule: if info.approval { "knock".into() } else { "public".into() },
        };
        // The engine looks one address up by passing it as the term.
        if term.starts_with('#') {
            let name = alias_name(term)?;
            return self
                .with(async |d| {
                    let Some(info) = d.peek_address(&name).await? else { return Ok(vec![]) };
                    let chat = d.address_chat(&name).await?;
                    Ok(vec![to_room(&name, info, &chat)])
                })
                .await;
        }
        let hits = self.with(async |d| Ok(d.search_addresses(term, limit).await?)).await?;
        Ok(hits.into_iter().map(|h| to_room(&h.name, h.info, &h.chat)).collect())
    }

    /// A link's join questions, read from its address card.
    pub(super) async fn addr_questions(&self, alias: &str) -> Result<Option<Value>> {
        let code = alias_name(alias)?;
        self.with(async |d| Ok(d.address_questions(&code).await?)).await
    }

    /// Right / wrong per quiz answer, checked here (see Device::gate_check).
    pub(super) async fn addr_check(&self, alias: &str, answers: &[String]) -> Result<Vec<Option<bool>>> {
        let code = alias_name(alias)?;
        self.with(async |d| {
            let qs = d.address_questions(&code).await?.unwrap_or(Value::Null);
            Ok(d.gate_check(&qs, &code, answers))
        })
        .await
    }

    pub(super) async fn addr_knock(&self, room_or_alias: &str, reason: Option<String>) -> Result<RoomId> {
        let code = alias_name(room_or_alias)?;
        let answers: Vec<String> = reason.into_iter().collect();
        let chat = self.with(async |d| Ok(d.join_address(&code, &answers).await?)).await?;
        Ok(self.rid(&chat))
    }

    /// People waiting for an admin's yes, as knocked members.
    pub(super) async fn knocked(&self, hex: &str) -> Result<Vec<MemberInfo>> {
        let reqs = self.with(async |d| Ok(d.join_requests(hex)?)).await?;
        Ok(reqs
            .into_iter()
            .map(|r| MemberInfo {
                user: self.uid(&r.user),
                display_name: None,
                avatar_url: None,
                membership: Membership::Knocked,
                level: 0,
                since: r.ts * 1000,
                reason: r.answers.into_iter().next(),
            })
            .collect())
    }

    /// Invite links: the count of people let in lives with the code's
    /// rules (the admitting phone counts), not in the engine's state.
    pub(super) async fn add_link_uses(&self, hex: &str, kind: &str, key: &str, v: &mut Value) {
        if kind != INVITE_STATE || key.is_empty() {
            return;
        }
        let code = format!("j_{key}");
        let uses = self.with(async |d| Ok(d.join_links(hex)?)).await.ok().and_then(|l| l.into_iter().find(|(c, _)| *c == code)).map(|(_, l)| l.uses);
        if let (Some(u), Some(c)) = (uses, v.get_mut("content").and_then(|c| c.as_object_mut()))
            && !c.is_empty()
        {
            c.insert("uses".into(), u.into());
        }
    }

    /// RoomInfo of a chat I asked to join and wait for.
    pub(super) fn asked_info() -> RoomInfo {
        RoomInfo { membership: Some(Membership::Knocked), join_rule: Some("knock".into()), ..Default::default() }
    }
}
