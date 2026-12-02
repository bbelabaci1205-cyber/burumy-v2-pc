// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! [`super::Transport`] on Matrix (matrix-rust-sdk, Apache-2.0).
//! The only place in the engine allowed to `use matrix_sdk`.
//!
//! Every function here is the same Matrix call the engine made before the
//! move (2026-11-28); only where it lives changed.

use std::{path::Path, time::Duration};

use anyhow::{Context, Result, anyhow};
use matrix_sdk::{
    Client,
    config::SyncSettings,
    deserialized_responses::{ProcessedToDeviceEvent, TimelineEvent, TimelineEventKind},
    encryption::{BackupDownloadStrategy, EncryptionSettings},
    ruma::api::client::{
        account::register::v3::Request as RegisterRequest,
        uiaa::{AuthData, Dummy, Password, UserIdentifier},
    },
};
use serde_json::Value;

mod keys;

use super::{MediaRef, PublicRoom, DeviceInfo, PeerDeviceInfo, NewRoom, Preset, Batch, DeviceId, DeviceMessage, Event, EventId, Levels, MemberInfo, Membership, RoomId, RoomInfo, Transport, UserId};

/// SDK errors are not thread-safe on the web, so they become plain text
/// errors here (same on every platform).
pub(crate) fn to_err(e: impl std::fmt::Display) -> anyhow::Error {
    anyhow!("{e}")
}

/// Matrix under the engine. Wraps one matrix-sdk client.
#[derive(Clone)]
pub struct MatrixTransport {
    client: Client,
}

// ----- conversions (Matrix → our types) ------------------------------------

pub(crate) fn rid(r: &matrix_sdk::ruma::RoomId) -> RoomId {
    RoomId::from_trusted(r.as_str())
}
pub(crate) fn uid(u: &matrix_sdk::ruma::UserId) -> UserId {
    UserId::from_trusted(u.as_str())
}
pub(crate) fn mx_room(r: &RoomId) -> Result<matrix_sdk::ruma::OwnedRoomId> {
    matrix_sdk::ruma::RoomId::parse(r.as_str()).map_err(to_err)
}
pub(crate) fn mx_user(u: &UserId) -> Result<matrix_sdk::ruma::OwnedUserId> {
    matrix_sdk::ruma::UserId::parse(u.as_str()).map_err(to_err)
}
pub(crate) fn mx_alias(a: &str) -> Result<matrix_sdk::ruma::OwnedRoomAliasId> {
    matrix_sdk::ruma::RoomAliasId::parse(a).map_err(to_err)
}

/// The SDK's request for one file (whole file, no thumbnail).
pub(crate) fn media_request(file: &MediaRef) -> Result<matrix_sdk::media::MediaRequestParameters> {
    use matrix_sdk::{media::{MediaFormat, MediaRequestParameters}, ruma::events::room::{EncryptedFile, MediaSource}};
    let source = match file {
        MediaRef::Encrypted(v) => {
            let f: EncryptedFile = serde_json::from_value(v.clone()).context("bad file")?;
            MediaSource::Encrypted(Box::new(f))
        }
        MediaRef::Plain(u) => MediaSource::Plain(u.as_str().into()),
    };
    Ok(MediaRequestParameters { source, format: MediaFormat::File })
}

pub(crate) fn mx_event(e: &EventId) -> Result<matrix_sdk::ruma::OwnedEventId> {
    matrix_sdk::ruma::EventId::parse(e.as_str()).map_err(to_err)
}

/// One timeline event as the engine reads it.
pub(crate) fn event_of(room: &str, e: &TimelineEvent) -> Event {
    let raw = e.raw().json().get();
    let (encrypted, locked, sender_device) = match &e.kind {
        TimelineEventKind::Decrypted(d) => {
            (true, false, d.encryption_info.sender_device.as_ref().map(|d| d.to_string()))
        }
        TimelineEventKind::UnableToDecrypt { .. } => (true, true, None),
        TimelineEventKind::PlainText { .. } => (false, false, None),
    };
    Event::from_raw(room, raw, encrypted, locked, sender_device)
}

fn device_message_of(e: &ProcessedToDeviceEvent) -> Option<DeviceMessage> {
    let (raw, encrypted, device) = match e {
        ProcessedToDeviceEvent::Decrypted { raw, encryption_info } => (
            raw.json().get(),
            true,
            encryption_info.sender_device.as_ref().map(|d| d.to_string()),
        ),
        ProcessedToDeviceEvent::PlainText(raw) => (raw.json().get(), false, None),
        _ => return None,
    };
    let json: Value = serde_json::from_str(raw).ok()?;
    Some(DeviceMessage {
        sender: UserId::from_trusted(json["sender"].as_str().unwrap_or_default()),
        sender_device: device,
        kind: json["type"].as_str().unwrap_or_default().to_owned(),
        content: json["content"].clone(),
        encrypted,
        json,
    })
}

impl Transport for MatrixTransport {
    async fn open(server: &str, data_dir: &Path, store_passphrase: &str) -> Result<Self> {
        let builder = Client::builder().homeserver_url(server);
        #[cfg(not(target_arch = "wasm32"))]
        let builder = builder.sqlite_store(data_dir, Some(store_passphrase));
        #[cfg(target_arch = "wasm32")]
        let builder = builder.indexeddb_store(&data_dir.to_string_lossy(), Some(store_passphrase));
        let client = builder
            .with_encryption_settings(EncryptionSettings {
                auto_enable_cross_signing: true,
                auto_enable_backups: true,
                backup_download_strategy: BackupDownloadStrategy::AfterDecryptionFailure,
            })
            .build()
            .await
            .map_err(to_err)?;
        // Keep a local copy of every chat on this device (offline reading,
        // fast chat list). It stays inside the encrypted store.
        client.event_cache().subscribe().map_err(to_err)?;
        Ok(Self { client })
    }

    async fn register(&self, username: &str, password: &str, token: Option<&str>) -> Result<()> {
        let mut req = RegisterRequest::new();
        req.username = Some(username.to_owned());
        req.password = Some(password.to_owned());
        req.initial_device_display_name = Some("Burumy v2".to_owned());
        // First try: the server tells us which steps it wants.
        match self.client.matrix_auth().register(req.clone()).await {
            Ok(_) => {}
            Err(e) => {
                let uiaa = e.as_uiaa_response().ok_or_else(|| anyhow!("register: {e}"))?;
                let session = uiaa.session.clone();
                let wants_token = uiaa.flows.iter().any(|f| {
                    f.stages.iter().any(|s| s.as_str() == "m.login.registration_token")
                });
                req.auth = Some(if wants_token {
                    let mut t = matrix_sdk::ruma::api::client::uiaa::RegistrationToken::new(
                        token.context("server wants an invite code")?.to_owned(),
                    );
                    t.session = session;
                    AuthData::RegistrationToken(t)
                } else {
                    let mut d = Dummy::new();
                    d.session = session;
                    AuthData::Dummy(d)
                });
                self.client.matrix_auth().register(req).await.map_err(to_err)?;
            }
        }
        Ok(())
    }

    async fn login(&self, username: &str, password: &str, device_name: &str) -> Result<()> {
        self.client
            .matrix_auth()
            .login_username(username, password)
            .initial_device_display_name(device_name)
            .send()
            .await
            .map_err(to_err)?;
        Ok(())
    }

    async fn login_token(&self, token: &str, device_name: &str) -> Result<()> {
        self.client
            .matrix_auth()
            .login_token(token)
            .initial_device_display_name(device_name)
            .send()
            .await
            .map_err(to_err)?;
        Ok(())
    }

    async fn prepare_keys(&self, password: &str) -> Result<()> {
        self.client.encryption().wait_for_e2ee_initialization_tasks().await;
        // Some servers ask for the password again before the signing keys
        // can be uploaded; do it here if the automatic step was refused.
        // Only a brand-new account makes signing keys. A new device of an
        // existing account must never replace them (it gets them later
        // from the 대화 복구 키 or from an emoji check with an old device).
        let user = self.client.user_id().context("no user")?.to_owned();
        if let Err(e) = self.client.encryption().bootstrap_cross_signing_if_needed(None).await {
            let uiaa = e.as_uiaa_response().ok_or_else(|| anyhow!("cross-signing: {e}"))?;
            let mut p = Password::new(
                UserIdentifier::Matrix(
                    matrix_sdk::ruma::api::client::uiaa::MatrixUserIdentifier::new(
                        user.to_string(),
                    ),
                ),
                password.to_owned(),
            );
            p.session = uiaa.session.clone();
            self.client
                .encryption()
                .bootstrap_cross_signing_if_needed(Some(AuthData::Password(p)))
                .await
                .map_err(to_err)?;
        }
        Ok(())
    }

    fn session_json(&self) -> Result<String> {
        let s = self.client.matrix_auth().session().context("not logged in")?;
        Ok(serde_json::to_string(&s)?)
    }

    async fn restore(&self, session_json: &str) -> Result<()> {
        let s: matrix_sdk::authentication::matrix::MatrixSession =
            serde_json::from_str(session_json)?;
        self.client.restore_session(s).await.map_err(to_err)?;
        Ok(())
    }

    fn is_logged_in(&self) -> bool {
        self.client.matrix_auth().logged_in()
    }

    fn user_id(&self) -> Option<UserId> {
        self.client.user_id().map(uid)
    }

    fn device_id(&self) -> Option<DeviceId> {
        self.client.device_id().map(|d| d.to_string())
    }

    async fn identity_token(&self) -> Result<String> {
        use matrix_sdk::ruma::api::client::account::request_openid_token::v3::Request;
        let me = self.client.user_id().context("not logged in")?.to_owned();
        let t = self.client.send(Request::new(me)).await.map_err(to_err)?;
        Ok(t.access_token)
    }

    async fn next_batch(&self, timeout_ms: u64) -> Result<Batch> {
        let r = self
            .client
            .sync_once(SyncSettings::default().timeout(Duration::from_millis(timeout_ms)))
            .await
            .map_err(to_err)?;
        let mut b = Batch::default();
        for (room_id, upd) in &r.rooms.joined {
            let id = rid(room_id);
            let evs: Vec<Event> =
                upd.timeline.events.iter().map(|e| event_of(room_id.as_str(), e)).collect();
            for raw in &upd.ephemeral {
                let Ok(v) = serde_json::from_str::<Value>(raw.json().get()) else { continue };
                if v["type"].as_str() == Some("m.typing") {
                    let who = v["content"]["user_ids"]
                        .as_array()
                        .map(|a| a.iter().filter_map(|u| u.as_str()).map(UserId::from_trusted).collect())
                        .unwrap_or_default();
                    b.typing.insert(id.clone(), who);
                }
            }
            b.rooms.insert(id, evs);
        }
        for room_id in r.rooms.invited.keys() {
            b.invited.insert(rid(room_id), vec![]);
        }
        b.left = r.rooms.left.keys().map(|r| rid(r)).collect();
        b.to_device = r.to_device.iter().filter_map(device_message_of).collect();
        Ok(b)
    }

    // ----- 3. Rooms (local reads) ------------------------------------------
    fn rooms(&self, membership: Membership) -> Vec<RoomId> {
        let list = match membership {
            Membership::Joined => self.client.joined_rooms(),
            Membership::Invited => self.client.invited_rooms(),
            Membership::Left => self.client.left_rooms(),
            Membership::Knocked | Membership::Banned => self
                .client
                .rooms()
                .into_iter()
                .filter(|r| {
                    matches!(
                        (membership, r.state()),
                        (Membership::Knocked, matrix_sdk::RoomState::Knocked)
                            | (Membership::Banned, matrix_sdk::RoomState::Banned)
                    )
                })
                .collect(),
        };
        list.iter().map(|r| rid(r.room_id())).collect()
    }

    fn has_room(&self, room: &RoomId) -> bool {
        self.room(room).is_ok()
    }

    fn room_info(&self, room: &RoomId) -> Option<RoomInfo> {
        let r = self.room(room).ok()?;
        Some(RoomInfo {
            name: r.name(),
            topic: r.topic(),
            avatar_url: r.avatar_url().map(|u| u.to_string()),
            direct_targets: r
                .direct_targets()
                .iter()
                .filter_map(|t| t.as_user_id().map(uid))
                .collect(),
            creators: r.creators().unwrap_or_default().iter().map(|u| uid(u)).collect(),
            joined_count: r.joined_members_count(),
            invited_count: r.invited_members_count(),
            membership: Some(match r.state() {
                matrix_sdk::RoomState::Joined => Membership::Joined,
                matrix_sdk::RoomState::Invited => Membership::Invited,
                matrix_sdk::RoomState::Knocked => Membership::Knocked,
                matrix_sdk::RoomState::Banned => Membership::Banned,
                _ => Membership::Left,
            }),
            join_rule: r.join_rule().map(|j| j.as_str().to_owned()),
            unread: r.num_unread_messages(),
            pinned: r
                .pinned_event_ids()
                .unwrap_or_default()
                .iter()
                .map(|e| EventId::from_trusted(e.as_str()))
                .collect(),
        })
    }

    async fn room_display_name(&self, room: &RoomId) -> Option<String> {
        self.room(room).ok()?.display_name().await.ok().map(|n| n.to_string())
    }

    async fn inviter(&self, room: &RoomId) -> Option<UserId> {
        let d = self.room(room).ok()?.invite_details().await.ok()?;
        Some(uid(&d.inviter_id))
    }

    async fn is_direct(&self, room: &RoomId) -> Result<bool> {
        self.room(room)?.is_direct().await.map_err(to_err)
    }

    async fn is_encrypted(&self, room: &RoomId) -> Result<bool> {
        Ok(self.room(room)?.latest_encryption_state().await.map_err(to_err)?.is_encrypted())
    }

    async fn members(&self, room: &RoomId, which: &[Membership]) -> Result<Vec<MemberInfo>> {
        let list = self.room(room)?.members(filter_of(which)).await.map_err(to_err)?;
        Ok(list.iter().map(member_of).collect())
    }

    async fn member(&self, room: &RoomId, user: &UserId) -> Result<Option<MemberInfo>> {
        let m = self.room(room)?.get_member_no_sync(&mx_user(user)?).await.map_err(to_err)?;
        Ok(m.as_ref().map(member_of))
    }

    async fn levels(&self, room: &RoomId) -> Result<Levels> {
        use matrix_sdk::ruma::events::room::power_levels::UserPowerLevel;
        let pl = self.room(room)?.power_levels().await.map_err(to_err)?;
        let mut l = Levels {
            users: pl.users.iter().map(|(u, i)| (u.to_string(), i64::from(*i))).collect(),
            users_default: pl.users_default.into(),
            events: pl.events.iter().map(|(k, i)| (k.to_string(), i64::from(*i))).collect(),
            events_default: pl.events_default.into(),
            state_default: pl.state_default.into(),
            invite: pl.invite.into(),
            kick: pl.kick.into(),
            ban: pl.ban.into(),
            redact: pl.redact.into(),
            ..Default::default()
        };
        // Room v12: creators stand above every level.
        if let Some(c) = self.room(room)?.creators() {
            for u in c {
                if matches!(pl.for_user(&u), UserPowerLevel::Infinite) {
                    l.owners.push(u.to_string());
                }
            }
        }
        Ok(l)
    }

    async fn state(&self, room: &RoomId, kind: &str, key: &str) -> Result<Option<Value>> {
        let raw = self.room(room)?.get_state_event(kind.into(), key).await.map_err(to_err)?;
        Ok(raw.as_ref().map(raw_state_json))
    }

    async fn state_all(&self, room: &RoomId, kind: &str) -> Result<Vec<Value>> {
        let list = self.room(room)?.get_state_events(kind.into()).await.map_err(to_err)?;
        Ok(list.iter().map(raw_state_json).collect())
    }

    async fn state_fresh(&self, room: &RoomId, kind: &str, key: &str) -> Result<Option<Value>> {
        use matrix_sdk::ruma::api::client::state::get_state_event_for_key::v3::Request;
        let req = Request::new(mx_room(room)?, kind.into(), key.to_owned());
        match self.client.send(req).await {
            Ok(r) => Ok(serde_json::from_str::<Value>(r.event_or_content.get()).ok()),
            Err(e) => Err(to_err(e)),
        }
    }

    async fn state_all_fresh(&self, room: &RoomId, kind: &str) -> Result<Vec<Value>> {
        use matrix_sdk::ruma::api::client::state::get_state_events::v3::Request;
        let res = self.client.send(Request::new(mx_room(room)?)).await.map_err(to_err)?;
        Ok(res
            .room_state
            .iter()
            .filter_map(|raw| serde_json::from_str::<Value>(raw.json().get()).ok())
            .filter(|v| v["type"] == kind)
            .collect())
    }

    async fn cached_events(&self, room: &RoomId) -> Result<Vec<Event>> {
        let (cache, _drop) = self.room(room)?.event_cache().await.map_err(to_err)?;
        let evs = cache.events().await.map_err(to_err)?;
        Ok(evs.iter().map(|e| event_of(room.as_str(), e)).collect())
    }

    async fn event(&self, room: &RoomId, id: &EventId) -> Result<Event> {
        let ev = self.room(room)?.event(&mx_event(id)?, None).await.map_err(to_err)?;
        Ok(event_of(room.as_str(), &ev))
    }

    async fn latest_from_server(&self, room: &RoomId, limit: u32) -> Result<Vec<Event>> {
        let mut opts = matrix_sdk::room::MessagesOptions::backward();
        opts.limit = limit.into();
        let page = self.room(room)?.messages(opts).await.map_err(to_err)?;
        Ok(page.chunk.iter().map(|e| event_of(room.as_str(), e)).collect())
    }

    async fn load_older(&self, room: &RoomId, limit: u16) -> Result<bool> {
        let (cache, _drop) = self.room(room)?.event_cache().await.map_err(to_err)?;
        let outcome = cache.pagination().run_backwards_once(limit).await.map_err(to_err)?;
        Ok(outcome.reached_start)
    }

    async fn read_mark(&self, room: &RoomId, user: &UserId) -> Result<Option<(EventId, u64)>> {
        use matrix_sdk::ruma::events::receipt::{ReceiptThread, ReceiptType};
        let r = self
            .room(room)?
            .load_user_receipt(ReceiptType::Read, &ReceiptThread::Unthreaded, &mx_user(user)?)
            .await
            .map_err(to_err)?;
        Ok(r.map(|(e, rc)| (EventId::from_trusted(e.as_str()), rc.ts.map(|t| u64::from(t.get())).unwrap_or(0))))
    }

    // ----- 4. Sending into a room -------------------------------------------
    async fn send(&self, room: &RoomId, kind: &str, content: Value) -> Result<EventId> {
        let r = self.room(room)?.send_raw(kind, content).await.map_err(to_err)?;
        Ok(EventId::from_trusted(r.response.event_id.as_str()))
    }

    async fn send_state(&self, room: &RoomId, kind: &str, key: &str, content: Value) -> Result<EventId> {
        let r = self.room(room)?.send_state_event_raw(kind, key, content).await.map_err(to_err)?;
        Ok(EventId::from_trusted(r.event_id.as_str()))
    }

    async fn redact(&self, room: &RoomId, id: &EventId, reason: Option<&str>) -> Result<()> {
        self.room(room)?.redact(&mx_event(id)?, reason, None).await.map_err(to_err)?;
        Ok(())
    }

    async fn mark_read(&self, room: &RoomId, id: &EventId, public: bool) -> Result<()> {
        use matrix_sdk::ruma::{api::client::receipt::create_receipt::v3::ReceiptType as Send, events::receipt::ReceiptThread};
        let kind = if public { Send::Read } else { Send::ReadPrivate };
        self.room(room)?
            .send_single_receipt(kind, ReceiptThread::Unthreaded, mx_event(id)?)
            .await
            .map_err(to_err)?;
        Ok(())
    }

    async fn typing(&self, room: &RoomId, on: bool) -> Result<()> {
        self.room(room)?.typing_notice(on).await.map_err(to_err)
    }

    // ----- 5. Changing a room -------------------------------------------------
    async fn create_room(&self, new: NewRoom) -> Result<RoomId> {
        use matrix_sdk::ruma::{
            api::client::room::create_room::v3::{CreationContent, Request as CreateRoom, RoomPreset},
            events::{InitialStateEvent, room::encryption::RoomEncryptionEventContent},
            serde::Raw,
        };
        let mut req = CreateRoom::new();
        req.name = new.name;
        req.invite = new.invite.iter().map(mx_user).collect::<Result<_>>()?;
        req.is_direct = new.direct;
        req.preset = match new.preset {
            Preset::Default => None,
            Preset::Private => Some(RoomPreset::PrivateChat),
            Preset::TrustedPrivate => Some(RoomPreset::TrustedPrivateChat),
        };
        if new.encrypted {
            req.initial_state = vec![
                Raw::new(&InitialStateEvent::new(
                    Default::default(),
                    RoomEncryptionEventContent::with_recommended_defaults(),
                ))?
                .cast(),
            ];
        }
        if let Some(c) = new.create_content {
            req.creation_content = Some(Raw::<CreationContent>::from_json_string(c.to_string())?);
        }
        if let Some(l) = new.levels_override {
            req.power_level_content_override = Some(Raw::from_json_string(l.to_string())?);
        }
        let room = self.client.create_room(req).await.map_err(to_err)?;
        Ok(rid(room.room_id()))
    }

    async fn create_dm(&self, with: &UserId) -> Result<RoomId> {
        let room = self.client.create_dm(&mx_user(with)?).await.map_err(to_err)?;
        Ok(rid(room.room_id()))
    }
    async fn join(&self, room: &RoomId) -> Result<()> {
        self.client.join_room_by_id(&mx_room(room)?).await.map_err(to_err)?;
        Ok(())
    }

    async fn leave(&self, room: &RoomId, reason: Option<&str>) -> Result<()> {
        match reason {
            None => self.room(room)?.leave().await.map_err(to_err),
            Some(why) => {
                use matrix_sdk::ruma::api::client::membership::leave_room;
                let mut req = leave_room::v3::Request::new(mx_room(room)?);
                req.reason = Some(why.to_owned());
                self.client.send(req).await.map_err(to_err)?;
                Ok(())
            }
        }
    }

    async fn forget(&self, room: &RoomId) -> Result<()> {
        self.room(room)?.forget().await.map_err(to_err)
    }

    async fn invite(&self, room: &RoomId, user: &UserId) -> Result<()> {
        self.room(room)?.invite_user_by_id(&mx_user(user)?).await.map_err(to_err)
    }

    async fn kick(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()> {
        self.room(room)?.kick_user(&mx_user(user)?, reason).await.map_err(to_err)
    }

    async fn ban(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()> {
        self.room(room)?.ban_user(&mx_user(user)?, reason).await.map_err(to_err)
    }

    async fn unban(&self, room: &RoomId, user: &UserId) -> Result<()> {
        self.room(room)?.unban_user(&mx_user(user)?, None).await.map_err(to_err)
    }

    async fn set_level(&self, room: &RoomId, user: &UserId, level: i64) -> Result<()> {
        let level = matrix_sdk::ruma::Int::new(level).context("bad level")?;
        let u = mx_user(user)?;
        self.room(room)?.update_power_levels(vec![(&u, level)]).await.map_err(to_err)?;
        Ok(())
    }

    async fn set_name(&self, room: &RoomId, name: &str) -> Result<()> {
        self.room(room)?.set_name(name.to_owned()).await.map_err(to_err)?;
        Ok(())
    }

    async fn set_topic(&self, room: &RoomId, topic: &str) -> Result<()> {
        self.room(room)?.set_room_topic(topic).await.map_err(to_err)?;
        Ok(())
    }

    async fn set_room_photo(&self, room: &RoomId, photo: Option<(&str, Vec<u8>)>) -> Result<()> {
        let r = self.room(room)?;
        match photo {
            Some((mime, data)) => {
                let m: mime::Mime = mime.parse().context("bad mime")?;
                r.upload_avatar(&m, data, None).await.map_err(to_err)?;
            }
            None => {
                r.remove_avatar().await.map_err(to_err)?;
            }
        }
        Ok(())
    }

    async fn pin(&self, room: &RoomId, id: &EventId, on: bool) -> Result<()> {
        let r = self.room(room)?;
        let e = mx_event(id)?;
        if on {
            r.pin_event(&e).await.map_err(to_err)?;
        } else {
            r.unpin_event(&e).await.map_err(to_err)?;
        }
        Ok(())
    }

    // ----- 7. My account and devices -----------------------------------------
    async fn devices(&self) -> Result<Vec<DeviceInfo>> {
        keys::devices(self).await
    }
    async fn log_out_devices(&self, ids: &[DeviceId], password: &str) -> Result<()> {
        keys::log_out_devices(self, ids, password).await
    }
    async fn change_password(&self, old: &str, new: &str) -> Result<()> {
        keys::change_password(self, old, new).await
    }
    async fn logout(&self) -> Result<()> {
        self.client.matrix_auth().logout().await.map_err(to_err)?;
        Ok(())
    }


    // ----- 7b. Settings ------------------------------------------------------
    async fn blocked(&self) -> Vec<String> {
        use matrix_sdk::ruma::events::ignored_user_list::IgnoredUserListEventContent;
        self.client
            .account()
            .account_data::<IgnoredUserListEventContent>()
            .await
            .ok()
            .flatten()
            .and_then(|r| r.deserialize().ok())
            .map(|c| c.ignored_users.keys().map(|u| u.to_string()).collect())
            .unwrap_or_default()
    }

    async fn block(&self, user: &UserId, on: bool) -> Result<()> {
        let a = self.client.account();
        let u = mx_user(user)?;
        if on { a.ignore_user(&u).await } else { a.unignore_user(&u).await }.map_err(to_err)
    }

    async fn my_data(&self, kind: &str) -> Result<Option<Value>> {
        use matrix_sdk::ruma::events::GlobalAccountDataEventType;
        let raw = self
            .client
            .account()
            .account_data_raw(GlobalAccountDataEventType::from(kind))
            .await
            .map_err(to_err)?;
        Ok(raw.and_then(|r| serde_json::from_str::<Value>(r.json().get()).ok()))
    }

    async fn my_data_fresh(&self, kind: &str) -> Result<Option<Value>> {
        use matrix_sdk::ruma::events::GlobalAccountDataEventType;
        let raw = self
            .client
            .account()
            .fetch_account_data(GlobalAccountDataEventType::from(kind))
            .await
            .map_err(to_err)?;
        Ok(raw.and_then(|r| serde_json::from_str::<Value>(r.json().get()).ok()))
    }

    async fn set_my_data(&self, kind: &str, content: Value) -> Result<()> {
        use matrix_sdk::ruma::{events::GlobalAccountDataEventType, serde::Raw};
        let content = Raw::from_json_string(content.to_string())?;
        self.client
            .account()
            .set_account_data_raw(GlobalAccountDataEventType::from(kind), content)
            .await
            .map_err(to_err)?;
        Ok(())
    }

    async fn set_push(&self, gateway_url: &str, pushkey: &str, app_id: &str) -> Result<()> {
        use matrix_sdk::ruma::{
            api::client::push::{PusherIds, PusherInit, PusherKind},
            push::{HttpPusherData, PushFormat},
        };
        let mut data = HttpPusherData::new(gateway_url.to_owned());
        data.format = Some(PushFormat::EventIdOnly);
        let pusher = PusherInit {
            ids: PusherIds::new(pushkey.to_owned(), app_id.to_owned()),
            kind: PusherKind::Http(data),
            app_display_name: "Burumy".to_owned(),
            device_display_name: "phone".to_owned(),
            profile_tag: None,
            lang: "ko".to_owned(),
        };
        self.client.pusher().set(pusher.into(), false).await.map_err(to_err)?;
        Ok(())
    }

    async fn room_muted(&self, room: &RoomId) -> bool {
        let Ok(r) = mx_room(room) else { return false };
        let ns = self.client.notification_settings().await;
        matches!(
            ns.get_user_defined_room_notification_mode(&r).await,
            Some(matrix_sdk::notification_settings::RoomNotificationMode::Mute)
        )
    }

    async fn set_room_muted(&self, room: &RoomId, on: bool) -> Result<()> {
        let r = mx_room(room)?;
        let ns = self.client.notification_settings().await;
        if on {
            ns.set_room_notification_mode(&r, matrix_sdk::notification_settings::RoomNotificationMode::Mute)
                .await
                .map_err(to_err)?;
        } else {
            ns.delete_user_defined_room_rules(&r).await.map_err(to_err)?;
        }
        Ok(())
    }

    async fn report(&self, room: &RoomId, id: &EventId, text: &str) -> Result<()> {
        self.room(room)?.report_content(mx_event(id)?, Some(text.to_owned())).await.map_err(to_err)?;
        Ok(())
    }

    // ----- 8. Profile, people, public names -----------------------------------
    async fn my_display_name(&self) -> Result<Option<String>> {
        self.client.account().get_display_name().await.map_err(to_err)
    }

    async fn set_display_name(&self, name: Option<&str>) -> Result<()> {
        self.client.account().set_display_name(name).await.map_err(to_err)
    }

    async fn my_avatar(&self) -> Result<Option<Vec<u8>>> {
        self.client.account().get_avatar(matrix_sdk::media::MediaFormat::File).await.map_err(to_err)
    }

    async fn set_my_avatar(&self, photo: Option<(&str, Vec<u8>)>) -> Result<()> {
        match photo {
            None => self.client.account().set_avatar_url(None).await.map_err(to_err),
            Some((mime, data)) => {
                let m: mime::Mime = mime.parse().map_err(to_err)?;
                self.client.account().upload_avatar(&m, data).await.map_err(to_err)?;
                Ok(())
            }
        }
    }

    async fn avatar_url_of(&self, user: &UserId) -> Result<Option<String>> {
        let p = self.client.account().fetch_user_profile_of(&mx_user(user)?).await.map_err(to_err)?;
        Ok(p.get_static::<matrix_sdk::ruma::profile::AvatarUrl>().ok().flatten().map(|u| u.to_string()))
    }

    async fn profile_field_of(&self, user: &UserId, key: &str) -> Result<Option<Value>> {
        let v = self
            .client
            .account()
            .fetch_profile_field_of(mx_user(user)?, key.into())
            .await
            .map_err(to_err)?;
        Ok(v.map(|v| v.value().into_owned()))
    }

    async fn set_profile_field(&self, key: &str, value: Option<Value>) -> Result<()> {
        use matrix_sdk::ruma::profile::{ProfileFieldName, ProfileFieldValue};
        let account = self.client.account();
        match value {
            None => account.delete_profile_field(ProfileFieldName::from(key)).await.map_err(to_err),
            Some(v) => {
                let v = ProfileFieldValue::new(key, v).map_err(to_err)?;
                account.set_profile_field(v).await.map_err(to_err)
            }
        }
    }

    async fn search_users(&self, term: &str, limit: u32) -> Result<Vec<(UserId, Option<String>)>> {
        let r = self.client.search_users(term, limit.into()).await.map_err(to_err)?;
        Ok(r.results.into_iter().map(|u| (uid(&u.user_id), u.display_name)).collect())
    }

    async fn alias_available(&self, alias: &str) -> Result<bool> {
        self.client.is_room_alias_available(&mx_alias(alias)?).await.map_err(to_err)
    }

    async fn resolve_alias(&self, alias: &str) -> Result<RoomId> {
        let r = self.client.resolve_room_alias(&mx_alias(alias)?).await.map_err(to_err)?;
        Ok(rid(&r.room_id))
    }

    async fn create_alias(&self, alias: &str, room: &RoomId) -> Result<()> {
        self.client.create_room_alias(&mx_alias(alias)?, &mx_room(room)?).await.map_err(to_err)
    }

    async fn remove_alias(&self, alias: &str) -> Result<()> {
        self.client.remove_room_alias(&mx_alias(alias)?).await.map_err(to_err)
    }

    async fn set_listed(&self, room: &RoomId, listed: bool) -> Result<()> {
        use matrix_sdk::ruma::api::client::{directory::set_room_visibility::v3::Request, room::Visibility};
        let v = if listed { Visibility::Public } else { Visibility::Private };
        self.client.send(Request::new(mx_room(room)?, v)).await.map_err(to_err)?;
        Ok(())
    }

    async fn public_rooms(&self, term: &str, limit: u32) -> Result<Vec<PublicRoom>> {
        use matrix_sdk::ruma::{api::client::directory::get_public_rooms_filtered::v3::Request, directory::Filter};
        let mut req = Request::new();
        let mut f = Filter::new();
        f.generic_search_term = Some(term.to_owned());
        req.filter = f;
        req.limit = Some(limit.into());
        let res = self.client.public_rooms_filtered(req).await.map_err(to_err)?;
        Ok(res
            .chunk
            .into_iter()
            .map(|c| PublicRoom {
                id: Some(rid(&c.room_id)),
                name: c.name,
                topic: c.topic,
                alias: c.canonical_alias.map(|a| a.to_string()),
                avatar_url: c.avatar_url.map(|u| u.to_string()),
                members: u64::from(c.num_joined_members),
                room_type: c.room_type.map(|t| t.to_string()),
                join_rule: c.join_rule.as_str().to_owned(),
            })
            .collect())
    }

    async fn join_alias(&self, alias: &str) -> Result<RoomId> {
        let target: matrix_sdk::ruma::OwnedRoomOrAliasId = mx_alias(alias)?.into();
        let room = self.client.join_room_by_id_or_alias(&target, &[]).await.map_err(to_err)?;
        Ok(rid(room.room_id()))
    }

    async fn knock(&self, room_or_alias: &str, reason: Option<String>) -> Result<RoomId> {
        let target = matrix_sdk::ruma::OwnedRoomOrAliasId::try_from(room_or_alias).map_err(to_err)?;
        let room = self.client.knock(target, reason, vec![]).await.map_err(to_err)?;
        Ok(rid(room.room_id()))
    }

    // ----- 10. Files ----------------------------------------------------------
    async fn upload_encrypted(&self, data: Vec<u8>) -> Result<Value> {
        let mut cursor = std::io::Cursor::new(data);
        let file = self.client.upload_encrypted_file(&mut cursor).await.map_err(to_err)?;
        Ok(serde_json::to_value(&file)?)
    }

    async fn upload_plain(&self, mime: &str, data: Vec<u8>) -> Result<String> {
        let m: mime::Mime = mime.parse().map_err(to_err)?;
        let up = self.client.media().upload(&m, data, None).await.map_err(to_err)?;
        Ok(up.content_uri.to_string())
    }

    async fn download(&self, file: &MediaRef, cache: bool) -> Result<Vec<u8>> {
        self.client.media().get_media_content(&media_request(file)?, cache).await.map_err(to_err)
    }

    async fn forget_download(&self, file: &MediaRef) -> Result<()> {
        self.client.media().remove_media_content(&media_request(file)?).await.map_err(to_err)
    }

    async fn set_media_keep(&self, max_file: Option<u64>, keep_secs: Option<u64>) -> Result<()> {
        use matrix_sdk::media::MediaRetentionPolicy;
        let policy = MediaRetentionPolicy::new()
            .with_max_cache_size(Some(4 * 1024 * 1024 * 1024))
            .with_max_file_size(max_file)
            .with_last_access_expiry(keep_secs.map(std::time::Duration::from_secs));
        let media = self.client.media();
        media.set_media_retention_policy(policy).await.map_err(to_err)?;
        media.clean().await.map_err(to_err)
    }

    // ----- 11. This device only -------------------------------------------------
    async fn local_get(&self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        self.client.state_store().get_custom_value(key).await.map_err(to_err)
    }

    async fn local_set(&self, key: &[u8], value: Vec<u8>) -> Result<()> {
        self.client.state_store().set_custom_value_no_read(key, value).await.map_err(to_err)
    }

    async fn local_remove(&self, key: &[u8]) -> Result<()> {
        self.client.state_store().remove_custom_value(key).await.map_err(to_err)?;
        Ok(())
    }

    async fn clear_local_room(&self, room: &RoomId) -> Result<()> {
        let r = mx_room(room)?;
        if let Ok(state) = self.client.event_cache_store().lock().await {
            let (matrix_sdk::cross_process_lock::MappedCrossProcessLockState::Clean(g)
            | matrix_sdk::cross_process_lock::MappedCrossProcessLockState::Dirty(g)) = state;
            let _ = g.clear_all_events(Some(&r)).await;
        }
        Ok(())
    }

    async fn key_backup_id(&self) -> Option<String> {
        use matrix_sdk::ruma::api::client::backup::get_latest_backup_info::v3::Request;
        self.client.send(Request::new()).await.ok().map(|r| r.version)
    }

    async fn drop_room_backup(&self, room: &RoomId, backup_id: &str) -> Result<()> {
        use matrix_sdk::ruma::api::client::backup::delete_backup_keys_for_room::v3::Request;
        self.client
            .send(Request::new(backup_id.to_owned(), mx_room(room)?))
            .await
            .map_err(to_err)?;
        Ok(())
    }

    // ----- 9. Keys, trust, recovery -----------------------------------------
    async fn my_keys(&self) -> (String, String) {
        keys::my_keys(self).await
    }
    async fn this_device_verified(&self) -> bool {
        keys::this_device_verified(self).await
    }
    async fn user_verified(&self, user: &UserId) -> Result<bool> {
        keys::user_verified(self, user).await
    }
    async fn peer_devices(&self, user: &UserId) -> Result<Vec<PeerDeviceInfo>> {
        keys::peer_devices(self, user).await
    }
    async fn request_check(&self, user: &UserId) -> Result<String> {
        keys::request_check(self, user).await
    }
    async fn accept_check(&self, user: &UserId, flow: &str) -> Result<()> {
        keys::accept_check(self, user, flow).await
    }
    async fn start_emoji(&self, user: &UserId, flow: &str) -> Result<()> {
        keys::start_emoji(self, user, flow).await
    }
    async fn check_emoji(&self, user: &UserId, flow: &str) -> Result<Option<Vec<String>>> {
        keys::check_emoji(self, user, flow).await
    }
    async fn confirm_check(&self, user: &UserId, flow: &str) -> Result<bool> {
        keys::confirm_check(self, user, flow).await
    }
    async fn check_state(&self, user: &UserId, flow: &str) -> Result<String> {
        keys::check_state(self, user, flow).await
    }
    async fn cancel_check(&self, user: &UserId, flow: &str) -> Result<()> {
        keys::cancel_check(self, user, flow).await
    }
    async fn enable_recovery(&self) -> Result<String> {
        keys::enable_recovery(self).await
    }
    async fn recover(&self, key: &str) -> Result<()> {
        keys::recover(self, key).await
    }
    fn has_recovery(&self) -> bool {
        keys::has_recovery(self)
    }
    async fn download_room_keys(&self, room: &RoomId) -> Result<()> {
        keys::download_room_keys(self, room).await
    }

    // ----- 6. Private messages to devices ----------------------------------
    async fn send_to_devices(&self, user: &UserId, kind: &str, content: &Value) -> Result<(usize, usize)> {
        let devices = self.client.encryption().get_user_devices(&mx_user(user)?).await.map_err(to_err)?;
        let list: Vec<_> = devices.devices().collect();
        if list.is_empty() {
            return Ok((0, 0));
        }
        let raw = matrix_sdk::ruma::serde::Raw::new(content)?.cast_unchecked();
        let failed = self
            .client
            .encryption()
            .encrypt_and_send_raw_to_device(
                list.iter().collect(),
                kind,
                raw,
                matrix_sdk_base::crypto::CollectStrategy::AllDevices,
            )
            .await
            .map_err(to_err)?;
        Ok((list.len(), failed.len()))
    }
}

fn membership_of(m: &matrix_sdk::ruma::events::room::member::MembershipState) -> Membership {
    use matrix_sdk::ruma::events::room::member::MembershipState as M;
    match m {
        M::Join => Membership::Joined,
        M::Invite => Membership::Invited,
        M::Knock => Membership::Knocked,
        M::Ban => Membership::Banned,
        _ => Membership::Left,
    }
}

fn filter_of(which: &[Membership]) -> matrix_sdk::RoomMemberships {
    use matrix_sdk::RoomMemberships as F;
    let mut f = F::empty();
    for m in which {
        f |= match m {
            Membership::Joined => F::JOIN,
            Membership::Invited => F::INVITE,
            Membership::Knocked => F::KNOCK,
            Membership::Banned => F::BAN,
            Membership::Left => F::LEAVE,
        };
    }
    f
}

fn member_of(m: &matrix_sdk::room::RoomMember) -> MemberInfo {
    MemberInfo {
        user: uid(m.user_id()),
        display_name: m.display_name().map(str::to_owned),
        avatar_url: m.avatar_url().map(|u| u.to_string()),
        membership: membership_of(m.membership()),
        reason: m.event().reason().map(str::to_owned),
        level: match m.power_level() {
            matrix_sdk::ruma::events::room::power_levels::UserPowerLevel::Int(i) => i.into(),
            _ => i64::MAX,
        },
        since: m.event().timestamp().map(u64::from).unwrap_or(0),
    }
}

pub(crate) fn raw_state_json(raw: &matrix_sdk::deserialized_responses::RawAnySyncOrStrippedState) -> Value {
    use matrix_sdk::deserialized_responses::RawAnySyncOrStrippedState as S;
    let s = match raw {
        S::Sync(r) => r.json().get(),
        S::Stripped(r) => r.json().get(),
    };
    serde_json::from_str(s).unwrap_or(Value::Null)
}

impl MatrixTransport {
    pub(crate) fn room(&self, room: &RoomId) -> Result<matrix_sdk::Room> {
        self.client.get_room(&mx_room(room)?).context("unknown room")
    }
}

#[cfg(not(feature = "mls-active"))]
impl crate::Engine {
    /// The Matrix client itself, ONLY for the Matrix-specific checks in
    /// engine/examples (server rules, attack tests). App code never uses it.
    #[doc(hidden)]
    pub fn matrix_client(&self) -> &Client {
        &self.t.client
    }

    /// One Matrix room by our id (examples only, like [Self::matrix_client]).
    #[doc(hidden)]
    pub fn matrix_room(&self, id: &RoomId) -> Option<matrix_sdk::Room> {
        self.t.client.get_room(&mx_room(id).ok()?)
    }
}
