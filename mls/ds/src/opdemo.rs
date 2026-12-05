// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! 관리자 연습판: sample operators, reports and a paused account for the
//! web preview (the admin page running in the browser), so Eric can try
//! every button on his PC or phone before a real server exists. Nothing
//! here touches a real server; every name and message is made up.
use base64::{Engine, engine::general_purpose::STANDARD};
use openmls_traits::{crypto::OpenMlsCrypto, types::SignatureScheme};
use rusqlite::params;

use crate::ops::{NewOp, Role};
use crate::opkey::{OpKey, seal_to};
use crate::{Ds, Lk, now_secs};
use burumy_mls_proto::{REPORT_INFO, REPORT_MAGIC, report_sig_text};

pub struct Practice {
    pub key: OpKey,
    /// (name, key + phone secret) — the board signs in for you.
    pub admins: Vec<(String, NewOp)>,
}

struct Person {
    sk: Vec<u8>,
}

impl Ds {
    fn demo_user(&self, user: &str) -> Person {
        let (sk, pk) = self.crypto.signature_key_gen(SignatureScheme::ED25519).expect("key");
        let _ = self.db.lk().execute("INSERT OR REPLACE INTO users (user, uik) VALUES (?1, ?2)", params![user, pk]);
        Person { sk }
    }

    #[allow(clippy::too_many_arguments)]
    fn demo_report(&self, key: &OpKey, reporter: &str, by: &Person, chat: &str, from: &str, text: &str, note: &str, mins_ago: u64, forge: bool) {
        let ts = now_secs().saturating_sub(mins_ago * 60);
        let msg = serde_json::json!({
            "id": format!("demo{:x}{}", ts, from.len()), "from": format!("{from}/phone"), "ts": ts, "kind": "text",
            "body": STANDARD.encode(text.as_bytes()), "state_key": null, "epoch": 1,
        });
        let body = serde_json::to_vec(&serde_json::json!({ "reporter": reporter, "chat": chat, "note": note, "ts": ts, "msg": msg })).unwrap();
        let mut sig = self.crypto.sign(SignatureScheme::ED25519, &report_sig_text(&body), &by.sk).unwrap_or_default();
        if forge {
            sig[0] ^= 1;
        }
        let plain = serde_json::to_vec(&serde_json::json!({ "body": STANDARD.encode(&body), "sig": STANDARD.encode(&sig) })).unwrap();
        let blob = seal_to(&key.public, REPORT_MAGIC, REPORT_INFO, &plain, 1024).expect("seal");
        let _ = self.db.lk().execute("INSERT INTO reports (blob, at) VALUES (?1, ?2)", params![blob, ts as i64]);
    }

    /// Fill an empty test server with the practice board's sample data.
    pub fn seed_practice_board(&self) -> Practice {
        let (_, key) = OpKey::generate();
        let mut admins = Vec::new();
        for (n, r) in [("eric", Role::Owner), ("jiho", Role::Owner), ("mina", Role::Helper)] {
            admins.push((n.to_string(), self.op_admin_add(n, r).expect("demo admin")));
        }
        let haneul = self.demo_user("haneul_star");
        let sora = self.demo_user("sora.lee");
        let fake = self.demo_user("fake_reporter");
        for u in ["coin_master99", "dark_user77", "burumy_help_desk", "spam_bot_2026"] {
            self.demo_user(u);
        }
        self.demo_report(&key, "haneul_star", &haneul, "c0ffee11aa22", "coin_master99", "오늘 밤 9시 코인 리딩방 무료 입장! 수익 300% 보장, 링크 눌러서 들어오세요", "모르는 사람이 하루에 열 번씩 보내요", 95, false);
        self.demo_report(&key, "sora.lee", &sora, "beef22cc33dd", "dark_user77", "사진 퍼뜨리기 싫으면 내일까지 50만원 보내", "협박받았어요. 무서워요", 40, false);
        self.demo_report(&key, "haneul_star", &haneul, "d00d44ee55ff", "burumy_help_desk", "부루미 고객센터입니다. 계정이 정지될 예정이니 비밀번호를 알려주세요", "운영자인 척하는 것 같아요", 12, false);
        self.demo_report(&key, "fake_reporter", &fake, "aa11bb22cc33", "sora.lee", "안녕하세요", "이 사람 정지시켜 주세요", 5, true);
        let _ = self.suspend_by("spam_bot_2026", now_secs() + 26 * 86400, "스팸 신고 5건 (연습 예시)", "eric");
        let _ = self.op_request(
            "suspend",
            &serde_json::json!({ "user": "dark_user77", "days": 0, "why": "협박 신고 #2 (연습 예시)" }),
            "협박이라 영구 정지가 맞는 것 같아요",
            "mina",
        );
        // Public channels / groups (only their addresses are on the server).
        let t = now_secs();
        for (i, (name, title, about, channel, members)) in [
            ("coin_signal_vip", "코인 시그널 VIP", "매일 수익 300% 보장 · 입장료 입금 후 링크", true, 1840u64),
            ("seoul_cats", "서울 고양이 모임", "길고양이 밥 주는 사람들", false, 212),
            ("burumy_news", "부루미 소식", "부루미 공식 채널", true, 5300),
            ("free_giftcard_kr", "상품권 무료 나눔", "번호 인증만 하면 5만원 상품권", true, 96),
        ]
        .into_iter()
        .enumerate()
        {
            let info = serde_json::json!({ "name": title, "about": about, "channel": channel, "members": members }).to_string();
            let _ = self.db.lk().execute(
                "INSERT OR REPLACE INTO addrs (name, owner_pub, card, info, search, members, at) VALUES (?1, ?2, x'', ?3, ?4, ?5, ?6)",
                params![name, vec![i as u8 + 1; 32], info, format!("{name} {title} {about}").to_lowercase(), members as i64, (t - 86400 * (i as u64 + 2)) as i64],
            );
        }
        // An appeal from the paused account.
        let _ = self.db.lk().execute(
            "INSERT OR REPLACE INTO appeals (user, text, at, state) VALUES ('spam_bot_2026', ?1, ?2, 'open')",
            params!["동창 모임 공지를 여러 명에게 보낸 거예요. 광고가 아니에요. 정지를 풀어 주세요.", (t - 3600) as i64],
        );
        let _ = self.legal_add("서울OO경찰서 (예시)", "2027-영장-0001 (예시)", "아이디 coin_master99 의 가입 여부와 연결된 기기 수", "압수수색영장 (예시)", "jiho");
        for _ in 0..4 {
            self.count_bump("report");
        }
        self.count_bump("signup");
        Practice { key, admins }
    }
}

/// The trust service for the practice board: its queue in memory with
/// sample reports, applications and owner requests; buttons change it.
pub struct FakeTrust {
    q: std::sync::Mutex<serde_json::Value>,
}

impl Default for FakeTrust {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeTrust {
    pub fn new() -> Self {
        let t = now_secs();
        let q = serde_json::json!({
            "content": [
                { "event": "$demo_ex1", "room": "!r1:burumy", "sender": "@dark_user77:burumy", "extortion": true, "hash": false, "auto": "", "state": "", "counted": 1,
                  "reports": [{ "id": 11, "reason": "extortion", "note": "돈 안 보내면 사진 퍼뜨린대요", "at": t - 3000 }] },
                { "event": "$demo_il2", "room": "!r2:burumy", "sender": "@anon_x91:burumy", "extortion": false, "hash": false, "auto": "", "state": "hidden", "counted": 3,
                  "reports": [{ "id": 12, "reason": "illegal", "note": "몰래 찍은 사진 같아요", "at": t - 9000 }, { "id": 13, "reason": "illegal", "note": "", "at": t - 8000 }, { "id": 14, "reason": "illegal", "note": "", "at": t - 7000 }] }
            ],
            "takedowns": { "reports": 3, "extortion": 1, "guard_hash": 0, "guard_spam": 2, "hidden": 1, "removed": 0 },
            "applications": [{ "id": 21, "user": "@haneul_star:burumy", "kind": "person", "name": "하늘별", "proof": "https://instagram.com/(예시)", "code": "BRM-7Q2K", "at": t - 20000, "done": false }],
            "reports": [{ "target": "@haneul_star_official:burumy", "name": "하늘별", "flag": "checking", "priority": true, "counted": 3,
                          "reports": [{ "id": 31, "victim": "@haneul_star:burumy", "note": "제 이름과 사진을 똑같이 썼어요", "at": t - 5000 }] }],
            "rights": [],
            "claim_requests": [{ "id": 41, "at": t - 40000, "name": "samsung", "who": "홍보팀 김OO (예시)", "kind": "brand", "contact": "pr@(예시 회사 메일)", "proof": "회사 메일로 보낸 확인 글", "claim": "owner", "group": "korea-companies" }],
            "claims": [],
            "reserved_count": 4891,
            "badges": { "@burumy_official:burumy": { "name": "부루미", "kind": "brand", "method": "partner", "since": t - 900000 } },
            "flags": { "@haneul_star_official:burumy": "checking" },
            "spam_links": "spam.example",
            "spam_words": "코인 리딩방\n수익 보장",
        });
        FakeTrust { q: std::sync::Mutex::new(q) }
    }
}

impl crate::oppage::TrustLink for FakeTrust {
    fn get(&self, _path: &str) -> Result<serde_json::Value, String> {
        Ok(self.q.lock().map_err(|_| "lock")?.clone())
    }
    fn post(&self, path: &str, b: &serde_json::Value) -> Result<serde_json::Value, String> {
        let mut q = self.q.lock().map_err(|_| "lock")?;
        let g = |k: &str| b[k].as_str().unwrap_or_default().to_string();
        let remove = b["remove"] == true;
        match path.rsplit('/').next().unwrap_or_default() {
            "badge" if remove => {
                q["badges"].as_object_mut().map(|m| m.remove(&g("user")));
            }
            "badge" => {
                q["badges"][g("user")] = serde_json::json!({ "name": g("name"), "kind": g("kind"), "method": g("method"), "since": now_secs() });
                q["flags"].as_object_mut().map(|m| m.remove(&g("user")));
            }
            "flag" => {
                let st = g("state");
                if st.is_empty() {
                    q["flags"].as_object_mut().map(|m| m.remove(&g("user")));
                } else {
                    q["flags"][g("user")] = st.clone().into();
                }
                if let Some(list) = q["reports"].as_array_mut() {
                    list.iter_mut().filter(|x| x["target"] == g("user").as_str()).for_each(|x| x["flag"] = st.clone().into());
                }
            }
            "content" | "hide" => {
                let st = if path.ends_with("hide") { "hidden".to_string() } else { g("state") };
                if let Some(list) = q["content"].as_array_mut() {
                    list.iter_mut().filter(|x| x["event"] == g("event").as_str()).for_each(|x| x["state"] = st.clone().into());
                }
            }
            "done" => {
                let id = b["item"].as_u64().unwrap_or(0);
                let key = match g("kind").as_str() {
                    "application" => "applications",
                    "claim" => "claim_requests",
                    "rights" => "rights",
                    "content" => "content",
                    _ => "reports",
                };
                if let Some(list) = q[key].as_array_mut() {
                    list.retain(|x| {
                        x["id"].as_u64() != Some(id) && !x["reports"].as_array().is_some_and(|r| r.iter().any(|y| y["id"].as_u64() == Some(id)))
                    });
                }
            }
            "claim" if remove => {
                if let Some(list) = q["claims"].as_array_mut() {
                    list.retain(|x| x["code"] != g("code").as_str());
                }
            }
            "claim" => {
                let code = format!("BRM-DEMO-{:04}", now_secs() % 10000);
                let c = serde_json::json!({ "code": code, "name": g("name"), "claim": "owner", "kind": g("kind"), "note": g("note"), "made": now_secs(), "expires": now_secs() + 30 * 86400, "used_by": "" });
                if let Some(list) = q["claims"].as_array_mut() {
                    list.push(c);
                }
                let id = b["item"].as_u64().unwrap_or(0);
                if let Some(list) = q["claim_requests"].as_array_mut() {
                    list.retain(|x| x["id"].as_u64() != Some(id));
                }
                return Ok(serde_json::json!({ "code": code }));
            }
            "reserve" => {
                let n = q["reserved_count"].as_u64().unwrap_or(0);
                q["reserved_count"] = (if remove { n.saturating_sub(1) } else { n + 1 }).into();
            }
            "rules" => {
                q["spam_links"] = g("links").into();
                q["spam_words"] = g("words").into();
            }
            "step" => {}
            _ => return Err("unknown".into()),
        }
        Ok(serde_json::json!({ "ok": true }))
    }
}
