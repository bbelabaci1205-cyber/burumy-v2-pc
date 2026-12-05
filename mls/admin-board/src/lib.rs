// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! 관리자 연습판: the real admin page code (burumy_ds::oppage) on a test
//! server inside the browser, filled with sample data. Each sample operator
//! (eric 주인, jiho 주인, mina 도우미) has its own sign-in; the board signs
//! in for you (it knows their sample keys and makes the 6-digit code), so
//! the approval flow can be tried by switching person.
use std::collections::HashMap;

use burumy_ds::oppage::{self, OpCfg, Req};
use burumy_ds::{Ds, now_secs, ops::NewOp, totp};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct Board {
    ds: Ds,
    cfg: OpCfg,
    admins: Vec<(String, NewOp)>,
    /// Signed-in cookie per sample operator.
    cookies: HashMap<String, String>,
    who: String,
    /// Codes already used per person: a new sign-in waits for the next one.
    step_used: HashMap<String, u64>,
}

#[wasm_bindgen]
impl Board {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Board {
        let ds = Ds::new();
        let p = ds.seed_practice_board();
        let trust: std::sync::Arc<dyn oppage::TrustLink> = std::sync::Arc::new(burumy_ds::opdemo::FakeTrust::new());
        let cfg = OpCfg { report_key: Some(p.key), trust: Some(trust), hosts: vec![], demo: true };
        Board { ds, cfg, admins: p.admins, cookies: HashMap::new(), who: String::new(), step_used: HashMap::new() }
    }

    /// Sample operators: "eric:owner,jiho:owner,mina:helper".
    pub fn people(&self) -> String {
        self.ds.op_admins().unwrap_or_default().iter().map(|a| format!("{}:{}:{}", a.name, a.role.as_str(), if a.off { "off" } else { "on" })).collect::<Vec<_>>().join(",")
    }

    pub fn who(&self) -> String {
        self.who.clone()
    }

    /// Sign in as a sample operator (name + key + the current 6-digit code).
    pub fn sign_in(&mut self, name: &str) -> bool {
        let Some((_, n)) = self.admins.iter().find(|(x, _)| x == name) else { return false };
        // One code per 30 s per person; a second sign-in uses a later step
        // (the server refuses a code used before).
        let mut now = now_secs();
        let last = self.step_used.get(name).copied().unwrap_or(0);
        if now / totp::STEP <= last {
            now = (last + 1) * totp::STEP;
        }
        let code = format!("{:06}", totp::code_at(&n.totp_secret, now / totp::STEP));
        match self.ds.op_login(name, &n.key, &code, now) {
            Ok(t) => {
                self.step_used.insert(name.to_string(), now / totp::STEP);
                self.cookies.insert(name.to_string(), format!("op={t}"));
                self.who = name.to_string();
                true
            }
            Err(_) => false,
        }
    }

    /// Switch to someone already signed in (or sign them in).
    pub fn switch_to(&mut self, name: &str) -> bool {
        let alive = self.cookies.get(name).and_then(|c| c.strip_prefix("op=")).is_some_and(|t| self.ds.op_session(t, now_secs()).is_some());
        if alive {
            self.who = name.to_string();
            true
        } else {
            self.sign_in(name)
        }
    }

    /// One request to the page: returns JSON {status, location, body}.
    pub fn request(&mut self, method: &str, path: &str, body: &str) -> String {
        let cookie = self.cookies.get(&self.who).cloned().unwrap_or_default();
        let r = oppage::handle(&self.ds, &self.cfg, &Req { method, path, host: None, cookie: Some(&cookie), body: body.as_bytes(), now: now_secs() });
        if let Some(c) = &r.set_cookie {
            let v = c.split(';').next().unwrap_or_default().to_string();
            if v == "op=" {
                self.cookies.remove(&self.who);
            } else if !self.who.is_empty() {
                self.cookies.insert(self.who.clone(), v);
            }
        }
        serde_json::json!({ "status": r.status, "location": r.location, "body": r.body }).to_string()
    }
}

impl Default for Board {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn practice_board_flow() {
        let mut b = Board::new();
        assert!(b.sign_in("mina"));
        let v: serde_json::Value = serde_json::from_str(&b.request("GET", "/", "")).unwrap();
        let page = v["body"].as_str().unwrap();
        assert!(page.contains("연습판") && page.contains("신고 4건") && page.contains("리딩방"));
        assert!(page.contains("✗ 서명 안 맞음"), "the forged sample shows as forged");
        assert!(page.contains("✓ 서명 확인"));
        let csrf = page.split("name=t value='").nth(1).unwrap().split('\'').next().unwrap().to_string();
        // mina (helper) can't approve her own request; jiho can.
        let v: serde_json::Value = serde_json::from_str(&b.request("GET", "/?tab=requests", "")).unwrap();
        assert!(v["body"].as_str().unwrap().contains("dark_user77 영구 정지"));
        let n = b.ds.op_pending().unwrap()[0].n;
        let v: serde_json::Value = serde_json::from_str(&b.request("POST", "/act", &format!("t={csrf}&what=approve&n={n}"))).unwrap();
        assert!(v["location"].as_str().unwrap().contains("owner_only"));
        assert!(b.switch_to("jiho"));
        let v: serde_json::Value = serde_json::from_str(&b.request("GET", "/?tab=requests", "")).unwrap();
        let page = v["body"].as_str().unwrap();
        let csrf = page.split("name=t value='").nth(1).unwrap().split('\'').next().unwrap().to_string();
        let v: serde_json::Value = serde_json::from_str(&b.request("POST", "/act", &format!("t={csrf}&what=approve&n={n}"))).unwrap();
        assert!(v["location"].as_str().unwrap().contains("approved"));
        assert_eq!(b.ds.suspension("dark_user77").unwrap().0, 0);
        // Back to mina: still signed in.
        assert!(b.switch_to("mina"));
        assert_eq!(b.who(), "mina");
        assert!(b.people().contains("mina:helper:on"));
    }
}
