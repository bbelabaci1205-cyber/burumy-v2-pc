// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! 기기 목록의 "마지막 사용" and 오래 안 쓴 기기 자동 로그아웃 on MLS.
//!
//! On Matrix the server knew when each device last synced and logged out
//! the ones idle longer than my setting (rule 10 of our Conduit fork). Our
//! MLS server knows neither who owns which phone nor when it was used, so
//! my phones tell each other instead: each phone writes "I was used at …"
//! into my own sealed data (shared only with my phones) at most every few
//! hours, and a phone in use takes out my other phones that stayed silent
//! longer than the setting. The phone in use is never taken out.
use super::*;

/// One write per phone at most this often (ms).
const EVERY: u64 = 6 * 3600 * 1000;
const PRIVACY: &str = "app.burumy.privacy";

pub(super) fn key(device: &str) -> String {
    format!("burumy.seen.{device}")
}

impl MlsTransport {
    /// When each of my phones was last used (ms; 0 = not known yet).
    pub(super) async fn seen_of(&self, device: &str) -> u64 {
        self.my_data(&key(device))
            .await
            .ok()
            .flatten()
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
    }

    /// After a sync: note this phone as used, then the idle rule. Best
    /// effort, never fails a sync.
    pub(super) async fn after_sync_seen(&self) {
        let now = crate::format::now_ms();
        {
            let mut at = self.0.seen_at.lock().unwrap();
            if !cfg!(test) && now.saturating_sub(*at) < EVERY {
                return;
            }
            *at = now;
        }
        let Some(me) = self.device_id() else { return };
        if now.saturating_sub(self.seen_of(me.as_str()).await) >= EVERY {
            let _ = self.set_my_data(&key(me.as_str()), json!(now)).await;
        }
        let days = self
            .my_data(PRIVACY)
            .await
            .ok()
            .flatten()
            .and_then(|v| v["device_idle_days"].as_u64())
            .filter(|d| (7..=365).contains(d));
        let Some(days) = days else { return };
        let limit = days * 24 * 3600 * 1000;
        let others: Vec<String> = self
            .with(async |d| Ok(d.my_devices()))
            .await
            .unwrap_or_default()
            .into_iter()
            .filter(|x| *x != me.as_str())
            .collect();
        for dev in others {
            let seen = self.seen_of(&dev).await;
            if seen == 0 {
                // An older phone that never wrote: count from now.
                let _ = self.set_my_data(&key(&dev), json!(now)).await;
            } else if now.saturating_sub(seen) > limit {
                let _ = self
                    .with(async |d| Ok(d.remove_my_phone(&dev).await?))
                    .await;
            }
        }
    }
}
