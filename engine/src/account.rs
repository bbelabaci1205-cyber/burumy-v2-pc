// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Account tools for Settings: blocked people, my logged-in devices,
//! changing the password, my keys, and the "saved messages" chat.

use anyhow::{Context, Result};
use crate::{OwnedRoomId, UserId};

use crate::transport::Transport as _;
use crate::Engine;

/// One device logged in to my account.
#[derive(Clone, Debug)]
pub struct DeviceRow {
    pub device_id: String,
    pub name: String,
    /// Last time the server saw it (ms), 0 if unknown.
    pub last_seen: u64,
    pub this_device: bool,
    /// Checked with an emoji check or the recovery key.
    pub verified: bool,
}

const SAVED: &str = "im.burumy.saved";

/// Account data our server reads: "아이디 검색 막기" (no_id_search).
const PRIVACY: &str = "app.burumy.privacy";

impl Engine {
    /// People I blocked (their messages and invitations do not reach me).
    pub async fn blocked(&self) -> Vec<String> {
        self.t.blocked().await
    }

    pub async fn block(&self, user: &UserId, on: bool) -> Result<()> {
        self.t.block(user, on).await
    }

    /// My logged-in devices, this one first.
    pub async fn devices(&self) -> Result<Vec<DeviceRow>> {
        let mine = self.t.device_id();
        let mut out: Vec<DeviceRow> = self
            .t
            .devices()
            .await?
            .into_iter()
            .map(|d| DeviceRow {
                this_device: Some(&d.id) == mine.as_ref(),
                name: d.name,
                last_seen: d.last_seen_ms,
                device_id: d.id,
                verified: d.verified,
            })
            .collect();
        out.sort_by(|a, b| {
            b.this_device
                .cmp(&a.this_device)
                .then(b.last_seen.cmp(&a.last_seen))
        });
        Ok(out)
    }

    /// Logs other devices out (needs my password again).
    pub async fn log_out_devices(&self, ids: &[String], password: &str) -> Result<()> {
        self.t.log_out_devices(ids, password).await
    }

    pub async fn change_password(&self, old: &str, new: &str) -> Result<()> {
        self.t.change_password(old, new).await
    }

    /// (my identity key, this device's key), for comparing by hand.
    pub async fn my_keys(&self) -> (String, String) {
        self.t.my_keys().await
    }

    /// Is this device checked (emoji check or recovery key)?
    pub async fn this_device_verified(&self) -> bool {
        self.t.this_device_verified().await
    }

    /// My "saved messages" chat (only me in it), made on first use. Its id
    /// is kept in my account so all my devices find the same one.
    pub async fn saved_room(&self, create: bool) -> Result<Option<OwnedRoomId>> {
        let known = self
            .t
            .my_data(SAVED)
            .await
            .ok()
            .flatten()
            .and_then(|v| v.get("room_id").and_then(|x| x.as_str()).map(str::to_owned))
            .and_then(|s| OwnedRoomId::parse(&s).ok());
        if let Some(id) = known {
            if self.room(&id).is_some() {
                return Ok(Some(id));
            }
        }
        if !create {
            return Ok(None);
        }
        let id = self.create_group("", &[], false).await?;
        self.t
            .set_my_data(SAVED, serde_json::json!({ "room_id": id.to_string() }))
            .await?;
        Ok(Some(id))
    }

    /// "아이디 검색 막기": strangers can't find me by ID or name; people
    /// who share a room still can. Our server reads it from my account.
    pub async fn set_id_search_hidden(&self, on: bool) -> Result<()> {
        // New engine (Eric 2026-12-03): then only my QR code / invite link
        // (or a chat we share) starts a chat with me.
        self.t.set_id_hidden(on).await?;
        self.set_privacy_value("no_id_search", serde_json::json!(on)).await
    }

    /// My find code for my QR code and invite link ("" = not needed).
    pub async fn my_find_code(&self) -> String {
        self.t.my_find_code().await
    }

    /// A find code that came with someone's QR code or invite link.
    pub async fn remember_find_code(&self, user_id: &str, code: &str) -> Result<()> {
        let user = UserId::parse(user_id).context("bad user id")?;
        self.t.remember_find(&user, code).await
    }

    /// My privacy settings that live in my account (all my devices and our
    /// server read them): no_id_search, device_idle_days (오래 안 쓴 기기
    /// 자동 로그아웃, done by our server), no_call_devices (devices that
    /// don't ring for calls).
    pub async fn privacy(&self) -> serde_json::Value {
        self.t
            .my_data(PRIVACY)
            .await
            .ok()
            .flatten()
            .filter(|v| v.is_object())
            .unwrap_or_else(|| serde_json::json!({}))
    }

    /// [Self::set_privacy_value] with the value as JSON text (app bridge).
    pub async fn set_privacy_json(&self, key: &str, value_json: &str) -> Result<()> {
        self.set_privacy_value(key, serde_json::from_str(value_json)?).await
    }

    /// Changes one of [Self::privacy] (null removes it); the rest stays.
    pub async fn set_privacy_value(&self, key: &str, value: serde_json::Value) -> Result<()> {
        anyhow::ensure!(
            matches!(key, "no_id_search" | "device_idle_days" | "no_call_devices"),
            "unknown privacy setting"
        );
        // Read the server's copy: the local one only catches up on sync, so
        // two quick changes would lose the first.
        let fresh = self
            .t
            .my_data_fresh(PRIVACY)
            .await
            .ok()
            .flatten()
            .filter(|v| v.is_object());
        let mut all = match fresh {
            Some(v) => v,
            None => self.privacy().await,
        };
        let map = all.as_object_mut().context("privacy is an object")?;
        if value.is_null() {
            map.remove(key);
        } else {
            map.insert(key.to_owned(), value);
        }
        self.t.set_my_data(PRIVACY, all).await?;
        Ok(())
    }
}
