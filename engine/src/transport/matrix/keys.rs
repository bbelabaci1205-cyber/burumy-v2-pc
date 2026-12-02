// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Keys, trust, devices and the 대화 복구 키 on Matrix. Moved here from
//! lib.rs / verify.rs / account.rs (2026-11-28) without changing a step.

use anyhow::{Context, Result};
use matrix_sdk::ruma::{
    OwnedDeviceId,
    api::client::uiaa::{AuthData, MatrixUserIdentifier, Password, UserIdentifier},
};

use super::{MatrixTransport, mx_room, mx_user, to_err};
use crate::transport::{DeviceInfo, PeerDeviceInfo, RoomId, UserId};

fn password_auth(t: &MatrixTransport, password: &str) -> Result<AuthData> {
    let me = t.client.user_id().context("no user")?;
    Ok(AuthData::Password(Password::new(
        UserIdentifier::Matrix(MatrixUserIdentifier::new(me.to_string())),
        password.to_owned(),
    )))
}

pub(super) async fn devices(t: &MatrixTransport) -> Result<Vec<DeviceInfo>> {
    let me = t.client.user_id().context("no user")?.to_owned();
    let list = t.client.devices().await.map_err(to_err)?;
    let mut out = Vec::new();
    for d in list.devices {
        let verified = match t.client.encryption().get_device(&me, &d.device_id).await {
            Ok(Some(x)) => x.is_verified(),
            _ => false,
        };
        out.push(DeviceInfo {
            id: d.device_id.to_string(),
            name: d.display_name.unwrap_or_default(),
            last_seen_ms: d.last_seen_ts.map(|t| u64::from(t.0)).unwrap_or(0),
            verified,
        });
    }
    Ok(out)
}

pub(super) async fn log_out_devices(t: &MatrixTransport, ids: &[String], password: &str) -> Result<()> {
    let ids: Vec<OwnedDeviceId> = ids.iter().map(|s| s.as_str().into()).collect();
    t.client
        .delete_devices(&ids, Some(password_auth(t, password)?))
        .await
        .map_err(to_err)?;
    Ok(())
}

pub(super) async fn change_password(t: &MatrixTransport, old: &str, new: &str) -> Result<()> {
    t.client
        .account()
        .change_password(new, Some(password_auth(t, old)?))
        .await
        .map_err(to_err)?;
    Ok(())
}

pub(super) async fn my_keys(t: &MatrixTransport) -> (String, String) {
    let e = t.client.encryption();
    let device = e.curve25519_key().await.map(|k| k.to_base64()).unwrap_or_default();
    (e.ed25519_key().await.unwrap_or_default(), device)
}

pub(super) async fn this_device_verified(t: &MatrixTransport) -> bool {
    matches!(t.client.encryption().get_own_device().await, Ok(Some(d)) if d.is_verified())
}

pub(super) async fn peer_devices(t: &MatrixTransport, other: &UserId) -> Result<Vec<PeerDeviceInfo>> {
    let list = t.client.encryption().get_user_devices(&mx_user(other)?).await.map_err(to_err)?;
    Ok(list
        .devices()
        .map(|d| PeerDeviceInfo {
            id: d.device_id().to_string(),
            name: d.display_name().unwrap_or_default().to_owned(),
            key: d.ed25519_key().map(|k| k.to_base64()).unwrap_or_default(),
            verified: d.is_verified(),
        })
        .collect())
}

pub(super) async fn enable_recovery(t: &MatrixTransport) -> Result<String> {
    t.client
        .encryption()
        .recovery()
        .enable()
        .wait_for_backups_to_upload()
        .await
        .map_err(to_err)
}

pub(super) async fn recover(t: &MatrixTransport, key: &str) -> Result<()> {
    t.client.encryption().recovery().recover(key).await.map_err(to_err)?;
    Ok(())
}

pub(super) async fn download_room_keys(t: &MatrixTransport, room: &RoomId) -> Result<()> {
    t.client
        .encryption()
        .backups()
        .download_room_keys_for_room(&mx_room(room)?)
        .await
        .map_err(to_err)?;
    Ok(())
}

pub(super) fn has_recovery(t: &MatrixTransport) -> bool {
    matches!(
        t.client.encryption().recovery().state(),
        matrix_sdk::encryption::recovery::RecoveryState::Enabled
    )
}

pub(super) async fn user_verified(t: &MatrixTransport, other: &UserId) -> Result<bool> {
    Ok(t
        .client
        .encryption()
        .get_user_identity(&mx_user(other)?)
        .await
        .map_err(to_err)?
        .map(|i| i.is_verified())
        .unwrap_or(false))
}

pub(super) async fn request_check(t: &MatrixTransport, other: &UserId) -> Result<String> {
    let id = t
        .client
        .encryption()
        .request_user_identity(&mx_user(other)?)
        .await
        .map_err(to_err)?
        .context("no identity for that user yet")?;
    let req = id.request_verification().await.map_err(to_err)?;
    Ok(req.flow_id().to_owned())
}

pub(super) async fn accept_check(t: &MatrixTransport, other: &UserId, flow_id: &str) -> Result<()> {
    let req = t
        .client
        .encryption()
        .get_verification_request(&mx_user(other)?, flow_id)
        .await
        .context("no such request")?;
    req.accept().await.map_err(to_err)?;
    Ok(())
}

pub(super) async fn start_emoji(t: &MatrixTransport, other: &UserId, flow_id: &str) -> Result<()> {
    let req = t
        .client
        .encryption()
        .get_verification_request(&mx_user(other)?, flow_id)
        .await
        .context("no such request")?;
    req.start_sas().await.map_err(to_err)?.context("other side cannot do emoji")?;
    Ok(())
}

pub(super) async fn check_emoji(t: &MatrixTransport, other: &UserId, flow_id: &str) -> Result<Option<Vec<String>>> {
    let Some(v) = t.client.encryption().get_verification(&mx_user(other)?, flow_id).await else {
        return Ok(None);
    };
    let Some(sas) = v.sas() else { return Ok(None) };
    if !sas.we_started() && !sas.can_be_presented() {
        let _ = sas.accept().await;
    }
    Ok(sas.emoji().map(|e| e.iter().map(|x| format!("{} {}", x.symbol, x.description)).collect()))
}

pub(super) async fn confirm_check(t: &MatrixTransport, other: &UserId, flow_id: &str) -> Result<bool> {
    let v = t
        .client
        .encryption()
        .get_verification(&mx_user(other)?, flow_id)
        .await
        .context("no verification")?;
    let sas = v.sas().context("not an emoji check")?;
    sas.confirm().await.map_err(to_err)?;
    Ok(sas.is_done())
}

pub(super) async fn check_state(t: &MatrixTransport, other: &UserId, flow_id: &str) -> Result<String> {
    let enc = t.client.encryption();
    let who = mx_user(other)?;
    if let Some(v) = enc.get_verification(&who, flow_id).await {
        if let Some(sas) = v.sas() {
            if sas.is_done() {
                return Ok("done".into());
            }
            if sas.is_cancelled() {
                return Ok("cancelled".into());
            }
            if !sas.we_started() && !sas.can_be_presented() {
                let _ = sas.accept().await;
            }
            if matches!(sas.state(), matrix_sdk::encryption::verification::SasState::Confirmed) {
                return Ok("confirmed".into());
            }
            if sas.can_be_presented() {
                return Ok("emoji".into());
            }
            return Ok("starting".into());
        }
    }
    let Some(req) = enc.get_verification_request(&who, flow_id).await else {
        // A finished check is dropped from memory; if the person is
        // trusted now, it ended well.
        if user_verified(t, other).await.unwrap_or(false) {
            return Ok("done".into());
        }
        return Ok("gone".into());
    };
    if req.is_done() {
        return Ok("done".into());
    }
    if req.is_cancelled() {
        return Ok("cancelled".into());
    }
    if req.is_ready() {
        // The one who asked starts the emoji step.
        if req.we_started() {
            let _ = req.start_sas().await;
        }
        return Ok("starting".into());
    }
    Ok(if req.we_started() { "waiting" } else { "incoming" }.into())
}

pub(super) async fn cancel_check(t: &MatrixTransport, other: &UserId, flow_id: &str) -> Result<()> {
    let enc = t.client.encryption();
    let who = mx_user(other)?;
    if let Some(v) = enc.get_verification(&who, flow_id).await {
        if let Some(sas) = v.sas() {
            sas.mismatch().await.map_err(to_err)?;
            return Ok(());
        }
    }
    let req = enc.get_verification_request(&who, flow_id).await.context("no such check")?;
    req.cancel().await.map_err(to_err)?;
    Ok(())
}
