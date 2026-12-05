// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! 운영자 관리 페이지: the page itself, with no web server in it, so the
//! same page runs behind `burumy-reports serve` (admin.rs) and inside the
//! browser for the web preview's 연습판 (practice board with sample data).
//!
//! Rules (Eric): the operator never sees chats, only the one message a
//! reporter chose to show; no backdoor; every look and action is written
//! down with who did it. Big actions need a second owner (see ops.rs).
use crate::ops::{LoginErr, OpSession, Pending, Role};
use crate::{Ds, opkey::OpKey, report_line};

/// The trust service (badges, '가짜' labels, impersonation and illegal /
/// extortion reports, reserved IDs, the public hidden list every app
/// reads). Its own one-key page is turned off; this page is the one door.
pub trait TrustLink: Send + Sync {
    fn get(&self, path: &str) -> Result<serde_json::Value, String>;
    fn post(&self, path: &str, body: &serde_json::Value) -> Result<serde_json::Value, String>;
}

pub struct OpCfg {
    /// Opens the sealed reports (BURUMY_REPORT_KEY_FILE).
    pub report_key: Option<OpKey>,
    /// TRUST_URL + TRUST_OPERATOR_KEY (None = those tabs say how to set up).
    pub trust: Option<std::sync::Arc<dyn TrustLink>>,
    /// Host names the page answers to (empty = any). Stops a web page
    /// elsewhere from reaching the page through DNS tricks.
    pub hosts: Vec<String>,
    /// 연습판: sample data, says so on every screen.
    pub demo: bool,
}

pub struct Req<'a> {
    pub method: &'a str,
    /// Path with query, e.g. "/?tab=log".
    pub path: &'a str,
    pub host: Option<&'a str>,
    pub cookie: Option<&'a str>,
    pub body: &'a [u8],
    pub now: u64,
}

#[derive(Debug)]
pub struct Resp {
    pub status: u16,
    /// Redirect target (status 303).
    pub location: Option<String>,
    pub set_cookie: Option<String>,
    pub body: String,
}

impl Resp {
    fn page(body: String) -> Self {
        Resp { status: 200, location: None, set_cookie: None, body }
    }
    fn go(to: String) -> Self {
        Resp { status: 303, location: Some(to), set_cookie: None, body: String::new() }
    }
    fn code(status: u16, text: &str) -> Self {
        Resp { status, location: None, set_cookie: None, body: shell("운영자 관리", &format!("<p>{}</p><p><a href=/>처음으로</a></p>", esc(text)), false) }
    }
}

/// Security headers every answer carries (the glue adds them).
pub const HEADERS: &[(&str, &str)] = &[
    ("content-type", "text/html; charset=utf-8"),
    ("cache-control", "no-store"),
    ("x-frame-options", "DENY"),
    ("content-security-policy", "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'"),
    ("referrer-policy", "no-referrer"),
    ("x-content-type-options", "nosniff"),
];

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            _ => o.push(c),
        }
    }
    o
}

/// URL-encoded form / query into pairs.
pub fn form(body: &[u8]) -> Vec<(String, String)> {
    fn dec(s: &str) -> String {
        let b = s.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'+' => out.push(b' '),
                b'%' if i + 2 < b.len() => match (hex(b[i + 1]), hex(b[i + 2])) {
                    (Some(h), Some(l)) => {
                        out.push(h * 16 + l);
                        i += 2;
                    }
                    _ => out.push(b'%'),
                },
                x => out.push(x),
            }
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }
    fn hex(c: u8) -> Option<u8> {
        (c as char).to_digit(16).map(|d| d as u8)
    }
    String::from_utf8_lossy(body)
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (dec(k), dec(v))
        })
        .collect()
}

pub fn when(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let (h, m) = ((secs % 86400) / 3600, (secs % 3600) / 60);
    // Civil date from days since 1970-01-01 (H. Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(mo <= 2);
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{m:02} UTC")
}

/// Korean time (Eric reads the page in Korea).
pub fn when_kst(secs: u64) -> String {
    when(secs + 9 * 3600).replace(" UTC", "")
}

/// "2026-12-05T09:30" (Korean time, from a date-time box) -> unix seconds.
pub fn kst_to_secs(s: &str) -> Option<u64> {
    let (d, t) = s.trim().split_once('T').or_else(|| s.trim().split_once(' '))?;
    let mut dp = d.split('-').map(|x| x.parse::<i64>());
    let (y, m, dd) = (dp.next()?.ok()?, dp.next()?.ok()?, dp.next()?.ok()?);
    let mut tp = t.split(':').map(|x| x.parse::<i64>());
    let (h, mi) = (tp.next()?.ok()?, tp.next().unwrap_or(Ok(0)).ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&dd) || !(0..24).contains(&h) || !(0..60).contains(&mi) || y < 2020 {
        return None;
    }
    // Days from civil (H. Hinnant).
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + dd - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86400 + h * 3600 + mi * 60 - 9 * 3600;
    (secs > 0).then_some(secs as u64)
}

const STYLE: &str = "body{font:15px/1.5 -apple-system,system-ui,'Apple SD Gothic Neo',sans-serif;margin:0 auto;max-width:980px;padding:16px;background:#f2f2f7;color:#111}\
h1{font-size:22px;margin:4px 0}h2{font-size:17px;margin-top:24px}.card{background:#fff;border-radius:12px;padding:12px 14px;margin:10px 0}\
.msg{white-space:pre-wrap;background:#f6f6f8;border-radius:8px;padding:8px;margin:6px 0;word-break:break-word}\
.small{color:#666;font-size:13px}input,select,textarea{max-width:100%;box-sizing:border-box}form{display:inline}button{font:inherit;border:0;border-radius:8px;padding:6px 10px;margin:4px 4px 0 0;background:#e5e5ea;cursor:pointer;color:#111}\
button.red{background:#ff3b30;color:#fff}button.go{background:#34c759;color:#fff}input,select{font:inherit;padding:6px;border:1px solid #ccc;border-radius:8px;max-width:100%;background:#fff;color:#111}\
nav{display:flex;flex-wrap:wrap;gap:6px;margin:12px 0}nav a{padding:6px 12px;border-radius:99px;background:#e5e5ea;color:#111;text-decoration:none}nav a.on{background:#111;color:#fff}\
.badge{display:inline-block;min-width:18px;padding:0 6px;border-radius:99px;background:#ff3b30;color:#fff;font-size:12px;text-align:center;margin-left:4px}\
.note{background:#fff4d6;border-radius:12px;padding:10px 14px;margin:10px 0}.ok{background:#dcf5e3}.demo{background:#e3f0ff}\
.top{display:flex;justify-content:space-between;align-items:center;gap:8px;flex-wrap:wrap}table{border-collapse:collapse;width:100%}td,th{text-align:left;padding:6px;border-bottom:1px solid #eee;vertical-align:top;font-size:14px}\
.scroll{overflow-x:auto}.row{padding:8px 0;border-bottom:1px solid #eee}.row:last-child{border:0}label{display:block;margin:8px 0 2px}\
@media (prefers-color-scheme:dark){body{background:#000;color:#eee}.card{background:#1c1c1e}.msg{background:#2c2c2e}.small{color:#aaa}button,nav a{background:#3a3a3c;color:#eee}nav a.on{background:#eee;color:#000}input,select{background:#1c1c1e;color:#eee;border-color:#444}.note{background:#3a3000}.ok{background:#0f3a1e}.demo{background:#0f2a4a}td,th,.row{border-color:#333}}";

pub fn shell(title: &str, inner: &str, demo: bool) -> String {
    let banner = if demo { "<div class='note demo'><b>연습판</b> · 예시 데이터예요. 진짜 사용자·신고가 아니에요. 눌러 봐도 진짜 서버에는 아무 일도 안 생겨요.</div>" } else { "" };
    format!("<!doctype html><html lang=ko><meta charset=utf-8><meta name=viewport content='width=device-width,initial-scale=1'><title>{}</title><style>{STYLE}</style><body>{banner}{inner}</body></html>", esc(title))
}

fn cookie_token(cookie: Option<&str>) -> Option<String> {
    cookie?.split(';').filter_map(|p| p.trim().strip_prefix("op=")).map(str::to_string).find(|v| v.len() == 64)
}

/// One thing an operator can do. Kept as JSON while waiting for approval.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Done { n: i64 },
    Hide { n: i64, event: String, room: String, sender: String },
    Unhide { event: String },
    /// `start` = 0 now, else when it begins (booked ahead).
    Suspend { user: String, days: u64, why: String, start: u64 },
    /// Everything the server keeps for the ID goes; ID held a year or for good.
    DeleteAccount { user: String, forever: bool, why: String },
    /// A public channel / group: address, search, web page gone; name and key blocked.
    Takedown { name: String, days: u64, why: String },
    AddrUnban { name: String },
    AppealAccept { user: String, answer: String },
    AppealReject { user: String, answer: String },
    AppealShorten { user: String, days: u64, answer: String },
    Unsuspend { user: String },
    AdminOff { name: String },
    AdminOn { name: String },
    AdminRole { name: String, role: String },
    LogoutAll { name: String },
    /// A setting (sign-ups open / per hour / per address).
    Set { k: String, v: String },
    /// The notice every app shows (empty text = take it down).
    Notice { text: String, kind: String, days: u64 },
    /// A police / court request written down, and its answer.
    LegalAdd { agency: String, case_ref: String, asked: String, basis: String },
    LegalClose { n: i64, state: String, note: String },
    /// Something on the trust service (`what` = t_…; fields from the form).
    Trust { what: String, f: std::collections::BTreeMap<String, String> },
}

/// Trust actions: (form what, service path, fields, big, helper may).
const TRUST_ACTS: &[(&str, &str, &[&str], bool, bool)] = &[
    ("t_badge", "badge", &["user", "name", "kind", "method"], true, false),
    ("t_unbadge", "badge", &["user"], true, false),
    ("t_flag", "flag", &["user", "state"], false, false),
    ("t_done", "done", &["kind", "item"], false, true),
    ("t_content", "content", &["event", "state"], false, true),
    ("t_step", "step", &["kind", "event", "user", "note"], false, true),
    ("t_reserve", "reserve", &["name"], false, false),
    ("t_unreserve", "reserve", &["name"], true, false),
    ("t_claim", "claim", &["name", "kind", "note", "item"], true, false),
    ("t_unclaim", "claim", &["code"], false, false),
    ("t_rules", "rules", &["links", "words"], false, false),
];

fn trust_spec(what: &str) -> Option<&'static (&'static str, &'static str, &'static [&'static str], bool, bool)> {
    TRUST_ACTS.iter().find(|t| t.0 == what)
}

impl Act {
    fn from_form(f: &[(String, String)]) -> Option<Act> {
        let g = |k: &str| f.iter().find(|(x, _)| x == k).map(|(_, v)| v.trim().to_string()).unwrap_or_default();
        Self::build(&g("what"), &g)
    }
    fn from_json(what: &str, v: &serde_json::Value) -> Option<Act> {
        let g = |k: &str| match &v[k] {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        Self::build(what, &g)
    }
    fn build(what: &str, g: &dyn Fn(&str) -> String) -> Option<Act> {
        let user_ok = |u: &str| !u.is_empty() && u.len() <= 128 && !u.contains('/') && !u.chars().any(char::is_control);
        Some(match what {
            "done" => Act::Done { n: g("n").parse().ok()? },
            "hide" => Act::Hide { n: g("n").parse().unwrap_or(0), event: g("event"), room: g("room"), sender: g("sender") },
            "unhide" => Act::Unhide { event: g("event") },
            "suspend" => {
                let user = g("user");
                // A typed number of days wins over the list.
                let custom = g("days_custom");
                let days: u64 = if custom.is_empty() { g("days").parse().ok()? } else { custom.parse().ok()? };
                let why: String = g("why").chars().take(300).collect();
                let start = match g("start").as_str() {
                    "" | "0" => 0,
                    s => s.parse::<u64>().ok().or_else(|| kst_to_secs(s))?,
                };
                let now = crate::now_secs();
                let start = if start <= now { 0 } else { start };
                if !user_ok(&user) || days > 3650 || start > now + 366 * 86400 || (!custom.is_empty() && days == 0) {
                    return None;
                }
                Act::Suspend { user, days, why, start }
            }
            "delete_account" => {
                let user = g("user");
                user_ok(&user).then_some(())?;
                Act::DeleteAccount { user, forever: g("forever") == "1", why: g("why").chars().take(300).collect() }
            }
            "takedown" => {
                let name = g("name");
                let days: u64 = g("days").parse().ok()?;
                (!name.is_empty() && name.len() <= 128 && days <= 3650).then_some(())?;
                Act::Takedown { name, days, why: g("why").chars().take(300).collect() }
            }
            "addr_unban" => Act::AddrUnban { name: g("name") },
            "set" => {
                let (k, v) = (g("k"), g("v"));
                crate::opstats::setting_ok(&k, &v).then_some(())?;
                Act::Set { k, v }
            }
            "notice" => {
                let days: u64 = g("days").parse().ok()?;
                let kind = g("kind");
                (days <= 30 && matches!(kind.as_str(), "info" | "maint")).then_some(())?;
                Act::Notice { text: g("text").chars().take(300).collect(), kind, days }
            }
            "legal_add" => {
                let t = |k: &str, n: usize| g(k).chars().take(n).collect::<String>();
                let a = Act::LegalAdd { agency: t("agency", 100), case_ref: t("case_ref", 100), asked: t("asked", 1000), basis: t("basis", 200) };
                let Act::LegalAdd { agency, asked, basis, .. } = &a else { return None };
                (!agency.is_empty() && !asked.is_empty() && !basis.is_empty()).then_some(())?;
                a
            }
            "legal_close" => {
                let state = g("state");
                crate::opstats::LEGAL_RESULTS.iter().any(|(k, _)| *k == state).then_some(())?;
                Act::LegalClose { n: g("n").parse().ok()?, state, note: g("note").chars().take(300).collect() }
            }
            "appeal_accept" => Act::AppealAccept { user: g("user"), answer: g("answer").chars().take(500).collect() },
            "appeal_reject" => Act::AppealReject { user: g("user"), answer: g("answer").chars().take(500).collect() },
            "appeal_shorten" => {
                let days: u64 = g("days").parse().ok()?;
                (1..=3650).contains(&days).then_some(())?;
                Act::AppealShorten { user: g("user"), days, answer: g("answer").chars().take(500).collect() }
            }
            "unsuspend" => {
                let user = g("user");
                user_ok(&user).then_some(())?;
                Act::Unsuspend { user }
            }
            "admin_off" => Act::AdminOff { name: g("name") },
            "admin_on" => Act::AdminOn { name: g("name") },
            "admin_role" => Act::AdminRole { name: g("name"), role: Role::parse(&g("role"))?.as_str().into() },
            "logout_all" => Act::LogoutAll { name: g("name") },
            w if trust_spec(w).is_some() => {
                let (_, _, fields, _, _) = trust_spec(w)?;
                let mut f = std::collections::BTreeMap::new();
                for k in *fields {
                    let v: String = g(k).chars().take(if *k == "links" || *k == "words" { 20_000 } else { 300 }).collect();
                    f.insert(k.to_string(), v);
                }
                // Checked here so a request can't carry anything else.
                let ok = match w {
                    "t_flag" => matches!(f["state"].as_str(), "fake" | "checking" | "ok"),
                    "t_content" => matches!(f["state"].as_str(), "removed" | "restored" | "hidden"),
                    "t_step" => matches!(f["kind"].as_str(), "banned" | "filed" | "store"),
                    "t_done" => matches!(f["kind"].as_str(), "application" | "report" | "rights" | "content" | "claim") && f["item"].parse::<u64>().is_ok(),
                    "t_claim" => !f["name"].trim().is_empty() && matches!(f["kind"].as_str(), "person" | "brand" | "channel"),
                    "t_badge" => f["user"].starts_with('@') && !f["name"].trim().is_empty(),
                    "t_unbadge" => f["user"].starts_with('@'),
                    "t_reserve" | "t_unreserve" => !f["name"].trim().is_empty(),
                    "t_unclaim" => !f["code"].is_empty(),
                    _ => true,
                };
                if !ok {
                    return None;
                }
                Act::Trust { what: w.to_string(), f }
            }
            _ => return None,
        })
    }
    fn what(&self) -> &'static str {
        match self {
            Act::Done { .. } => "done",
            Act::Hide { .. } => "hide",
            Act::Unhide { .. } => "unhide",
            Act::Suspend { .. } => "suspend",
            Act::DeleteAccount { .. } => "delete_account",
            Act::Takedown { .. } => "takedown",
            Act::AddrUnban { .. } => "addr_unban",
            Act::AppealAccept { .. } => "appeal_accept",
            Act::AppealReject { .. } => "appeal_reject",
            Act::AppealShorten { .. } => "appeal_shorten",
            Act::Unsuspend { .. } => "unsuspend",
            Act::AdminOff { .. } => "admin_off",
            Act::AdminOn { .. } => "admin_on",
            Act::AdminRole { .. } => "admin_role",
            Act::LogoutAll { .. } => "logout_all",
            Act::Set { .. } => "set",
            Act::Notice { .. } => "notice",
            Act::LegalAdd { .. } => "legal_add",
            Act::LegalClose { .. } => "legal_close",
            Act::Trust { what, .. } => trust_spec(what).map(|t| t.0).unwrap_or("t_?"),
        }
    }
    fn json(&self) -> serde_json::Value {
        use serde_json::json;
        match self {
            Act::Done { n } => json!({ "n": n }),
            Act::Hide { n, event, room, sender } => json!({ "n": n, "event": event, "room": room, "sender": sender }),
            Act::Unhide { event } => json!({ "event": event }),
            Act::Suspend { user, days, why, start } => json!({ "user": user, "days": days, "why": why, "start": start }),
            Act::DeleteAccount { user, forever, why } => json!({ "user": user, "forever": if *forever { "1" } else { "0" }, "why": why }),
            Act::Takedown { name, days, why } => json!({ "name": name, "days": days, "why": why }),
            Act::AddrUnban { name } => json!({ "name": name }),
            Act::Set { k, v } => json!({ "k": k, "v": v }),
            Act::Notice { text, kind, days } => json!({ "text": text, "kind": kind, "days": days }),
            Act::LegalAdd { agency, case_ref, asked, basis } => json!({ "agency": agency, "case_ref": case_ref, "asked": asked, "basis": basis }),
            Act::LegalClose { n, state, note } => json!({ "n": n, "state": state, "note": note }),
            Act::AppealAccept { user, answer } | Act::AppealReject { user, answer } => json!({ "user": user, "answer": answer }),
            Act::AppealShorten { user, days, answer } => json!({ "user": user, "days": days, "answer": answer }),
            Act::Unsuspend { user } => json!({ "user": user }),
            Act::AdminOff { name } | Act::AdminOn { name } | Act::LogoutAll { name } => json!({ "name": name }),
            Act::AdminRole { name, role } => json!({ "name": name, "role": role }),
            Act::Trust { f, .. } => json!(f),
        }
    }
    /// In plain Korean, for the request list and messages.
    pub fn korean(&self) -> String {
        match self {
            Act::Done { n } => format!("신고 #{n} 처리 끝"),
            Act::Hide { event, sender, .. } => format!("메시지 모두에게 가리기 ({} · 보낸 사람 {})", short(event), sender),
            Act::Unhide { event } => format!("가린 메시지 되돌리기 ({})", short(event)),
            Act::Suspend { user, days, why, start } => {
                let len = if *days == 0 { "영구 정지".to_string() } else { format!("{days}일 정지") };
                let from = if *start == 0 { String::new() } else { format!(" ({} 부터, 예약)", when_kst(*start)) };
                format!("{user} {len}{from} · 이유: {why}")
            }
            Act::DeleteAccount { user, forever, why } => format!("계정 {user} 삭제{} · 이유: {why}", if *forever { " + 아이디 영구 금지" } else { " (아이디 1년 잠금)" }),
            Act::Takedown { name, days, why } => format!("채널·그룹 주소 {name} 내리기 ({}) · 이유: {why}", if *days == 0 { "영구".to_string() } else { format!("{days}일 동안 이름 막음") }),
            Act::AddrUnban { name } => format!("내린 주소 {name} 다시 쓸 수 있게"),
            Act::AppealAccept { user, .. } => format!("{user} 이의신청 받아들이기 (정지 풀기)"),
            Act::AppealReject { user, .. } => format!("{user} 이의신청 거절"),
            Act::AppealShorten { user, days, .. } => format!("{user} 정지를 {days}일로 줄이기"),
            Act::Unsuspend { user } => format!("{user} 정지 풀기"),
            Act::AdminOff { name } => format!("관리자 {name} 끄기"),
            Act::AdminOn { name } => format!("관리자 {name} 다시 켜기"),
            Act::AdminRole { name, role } => format!("관리자 {name} 역할 → {}", Role::parse(role).map(|r| r.korean()).unwrap_or("?")),
            Act::LogoutAll { name } => format!("관리자 {name} 모든 곳에서 로그아웃"),
            Act::Set { k, v } => {
                let label = crate::opstats::SETTINGS.iter().find(|(x, _)| x == k).map(|(_, l)| *l).unwrap_or("설정");
                let v = match v.as_str() { "on" => "켜기", "off" => "끄기 (막기)", x => x };
                format!("설정 바꾸기: {label} → {v}")
            }
            Act::Notice { text, .. } if text.is_empty() => "전체 공지 내리기".to_string(),
            Act::Notice { text, kind, days } => format!("전체 공지 올리기 ({}, {}): {}", if kind == "maint" { "점검" } else { "안내" }, if *days == 0 { "내릴 때까지".to_string() } else { format!("{days}일") }, short(text)),
            Act::LegalAdd { agency, .. } => format!("법적 요청 적기: {agency}"),
            Act::LegalClose { n, state, .. } => format!("법적 요청 #{n} 답: {}", crate::opstats::LEGAL_RESULTS.iter().find(|(k, _)| k == state).map(|(_, v)| *v).unwrap_or("?")),
            Act::Trust { what, f } => {
                let g = |k: &str| f.get(k).cloned().unwrap_or_default();
                match what.as_str() {
                    "t_badge" => format!("{} 에게 공식 배지 ({})", g("user"), g("name")),
                    "t_unbadge" => format!("{} 공식 배지 빼기", g("user")),
                    "t_flag" => format!("{} 표시: {}", g("user"), match g("state").as_str() { "fake" => "가짜", "checking" => "확인 중", _ => "문제없음 (표시 지우기)" }),
                    "t_done" => format!("{} #{} 처리 끝", g("kind"), g("item")),
                    "t_content" => format!("신고된 메시지 {}: {}", short(&g("event")), match g("state").as_str() { "removed" => "삭제 확정", "restored" => "되돌리기 (다시 보이기)", _ => "지금 가리기" }),
                    "t_step" => format!("기록 남기기: {} ({})", match g("kind").as_str() { "banned" => "계정 정지함", "filed" => "기관에 신고함", _ => "앱스토어에 알림" }, g("user")),
                    "t_reserve" => format!("예약 아이디 추가: {}", g("name")),
                    "t_unreserve" => format!("예약 아이디 빼기: {}", g("name")),
                    "t_claim" => format!("예약 아이디 {} 주인 코드 만들기 ({})", g("name"), g("note")),
                    "t_unclaim" => format!("주인 코드 취소 {}", g("code")),
                    "t_rules" => "스팸 링크·단어 목록 바꾸기".into(),
                    _ => "?".into(),
                }
            }
        }
    }
}

pub(crate) fn short(s: &str) -> String {
    let c: String = s.chars().take(14).collect();
    if s.chars().count() > 14 { format!("{c}…") } else { c }
}

/// Needs a second person (an owner other than the one asking).
fn big(ds: &Ds, a: &Act) -> bool {
    match a {
        Act::Suspend { days, .. } => *days == 0 || *days > 30,
        Act::DeleteAccount { .. } | Act::AddrUnban { .. } => true,
        Act::Takedown { days, .. } => *days == 0 || *days > 30,
        Act::AppealAccept { user, .. } => ds.suspension(user).is_some_and(|(until, _)| until == 0),
        Act::AppealShorten { user, days, .. } => *days > 30 || ds.suspension(user).is_some_and(|(until, _)| until == 0),
        Act::Unsuspend { user } => ds.suspension(user).is_some_and(|(until, _)| until == 0),
        Act::AdminOff { .. } | Act::AdminOn { .. } | Act::AdminRole { .. } => true,
        Act::Unhide { .. } => true,
        // Handing anything to police / a court: two owners.
        Act::LegalClose { state, .. } => matches!(state.as_str(), "given" | "partial"),
        Act::Trust { what, f } => match what.as_str() {
            "t_flag" => f.get("state").is_some_and(|x| x == "fake"),
            "t_content" => f.get("state").is_some_and(|x| x == "restored"),
            w => trust_spec(w).is_some_and(|t| t.3),
        },
        _ => false,
    }
}

/// What a helper (도우미) may do without asking an owner.
fn helper_may(ds: &Ds, s: &OpSession, a: &Act) -> bool {
    match a {
        Act::Done { .. } | Act::Hide { .. } => true,
        Act::Suspend { .. } | Act::Takedown { .. } | Act::AppealReject { .. } | Act::AppealShorten { .. } | Act::AppealAccept { .. } => !big(ds, a),
        Act::LogoutAll { name } => *name == s.name,
        Act::Trust { what, f } => match what.as_str() {
            "t_flag" => f.get("state").is_some_and(|x| x == "checking"),
            "t_content" => f.get("state").is_some_and(|x| x != "restored"),
            w => trust_spec(w).is_some_and(|t| t.4),
        },
        _ => false,
    }
}

/// Messages after an action (fixed texts; nothing from the request goes
/// back into the address).
const MSGS: &[(&str, &str, bool)] = &[
    ("ok", "했어요.", true),
    ("asked", "요청을 올렸어요. 다른 주인 관리자가 승인하면 실행돼요.", true),
    ("approved", "승인해서 실행했어요.", true),
    ("rejected", "요청을 거절했어요.", true),
    ("cancelled", "요청을 취소했어요.", true),
    ("why", "정지 이유를 적어 주세요. 정지된 사람이 이의신청할 때 이 이유를 봐요.", false),
    ("last_owner", "주인 관리자가 최소 한 명은 켜져 있어야 해요.", false),
    ("own", "자기가 올린 요청은 자기가 승인할 수 없어요. 다른 주인 관리자가 승인해야 해요.", false),
    ("owner_only", "주인 관리자만 할 수 있어요.", false),
    ("gone", "이미 처리됐거나 없는 항목이에요.", false),
    ("bad", "입력이 이상해요. 다시 확인해 주세요.", false),
    ("not_paused", "정지된 계정이 아니에요.", false),
    ("full", "요청이 너무 많이 쌓였어요. 먼저 처리해 주세요.", false),
    ("no_user", "그런 아이디가 없어요.", false),
    ("answer", "거절 이유를 적어 주세요. 신청한 사람에게 보여요.", false),
    ("note", "무엇을 줬는지, 또는 왜 거부했는지 적어 주세요. 나중에 투명성 보고서와 법적 다툼에 필요해요.", false),
    ("trust_off", "신뢰 목록 서비스가 연결되지 않았어요 (TRUST_URL · TRUST_OPERATOR_KEY).", false),
    ("trust_fail", "신뢰 목록 서비스가 거절했거나 답이 없어요. 서비스가 켜져 있는지, 키가 맞는지 확인해 주세요.", false),
];

const TABS: &[(&str, &str)] = &[
    ("reports", "신고"),
    ("appeals", "이의신청"),
    ("addrs", "채널·그룹"),
    ("abuse", "불법·협박"),
    ("trust", "사칭·배지"),
    ("ids", "예약 아이디"),
    ("accounts", "계정"),
    ("stats", "통계"),
    ("settings", "설정·공지"),
    ("legal", "법적 요청"),
    ("requests", "승인 요청"),
    ("admins", "관리자"),
    ("log", "기록"),
];

pub fn handle(ds: &Ds, cfg: &OpCfg, r: &Req) -> Resp {
    if !cfg.hosts.is_empty() && !r.host.is_some_and(|h| cfg.hosts.iter().any(|x| x.eq_ignore_ascii_case(h))) {
        return Resp::code(421, "이 주소로는 열 수 없어요.");
    }
    let (path, query) = r.path.split_once('?').unwrap_or((r.path, ""));
    let token = cookie_token(r.cookie);
    let sess = token.as_deref().and_then(|t| ds.op_session(t, r.now));
    match (r.method, path) {
        ("GET", "/") => match &sess {
            Some(s) => page(ds, cfg, s, &form(query.as_bytes())),
            None => login_page(ds, cfg, &form(query.as_bytes())),
        },
        ("POST", "/login") => {
            let f = form(r.body);
            let g = |k: &str| f.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone()).unwrap_or_default();
            match ds.op_login(&g("name"), &g("key"), &g("code"), r.now) {
                Ok(t) => {
                    let mut x = Resp::go("/".into());
                    x.set_cookie = Some(format!("op={t}; HttpOnly; SameSite=Strict; Path=/; Max-Age={}", crate::ops::SESSION_MAX_SECS));
                    x
                }
                Err(LoginErr::Locked(u)) => Resp::go(format!("/?locked={u}")),
                Err(LoginErr::Wrong) => Resp::go("/?wrong=1".into()),
            }
        }
        ("POST", "/logout") => {
            if let (Some(t), Some(s)) = (&token, &sess) {
                if !csrf_ok(s, r.body) {
                    return Resp::code(403, "페이지가 오래됐어요. 새로 고침 후 다시 해 주세요.");
                }
                ds.op_logout(t, &s.name);
            }
            let mut x = Resp::go("/".into());
            x.set_cookie = Some("op=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0".into());
            x
        }
        ("POST", "/act") => {
            let Some(s) = &sess else { return Resp::code(403, "로그인이 끝났어요. 다시 로그인해 주세요.") };
            if !csrf_ok(s, r.body) {
                return Resp::code(403, "페이지가 오래됐어요. 새로 고침 후 다시 해 주세요.");
            }
            act(ds, cfg, s, &form(r.body))
        }
        _ => Resp::code(404, "없는 페이지예요."),
    }
}

fn csrf_ok(s: &OpSession, body: &[u8]) -> bool {
    form(body).iter().any(|(k, v)| k == "t" && crate::ct_eq(v.as_bytes(), s.csrf.as_bytes()))
}

/// A claim code from the trust service (letters and digits only) shown once.
fn code_back(tab: &str, code: &str) -> Resp {
    let c: String = code.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(40).collect();
    Resp::go(format!("/?tab={tab}&m=code&code={c}"))
}

fn back(tab: &str, m: &str) -> Resp {
    Resp::go(format!("/?tab={tab}&m={m}"))
}

fn tab_of(a: &Act) -> &'static str {
    match a {
        Act::Done { .. } | Act::Hide { .. } | Act::Unhide { .. } => "reports",
        Act::Suspend { .. } | Act::Unsuspend { .. } | Act::DeleteAccount { .. } => "accounts",
        Act::Takedown { .. } | Act::AddrUnban { .. } => "addrs",
        Act::Set { .. } | Act::Notice { .. } => "settings",
        Act::LegalAdd { .. } | Act::LegalClose { .. } => "legal",
        Act::AppealAccept { .. } | Act::AppealReject { .. } | Act::AppealShorten { .. } => "appeals",
        Act::Trust { what, f } => match (what.as_str(), f.get("kind").map(String::as_str)) {
            ("t_badge" | "t_unbadge" | "t_flag", _) | ("t_done", Some("application" | "report")) => "trust",
            ("t_reserve" | "t_unreserve" | "t_claim" | "t_unclaim", _) | ("t_done", Some("claim")) => "ids",
            _ => "abuse",
        },
        _ => "admins",
    }
}

fn act(ds: &Ds, cfg: &OpCfg, s: &OpSession, f: &[(String, String)]) -> Resp {
    let g = |k: &str| f.iter().find(|(x, _)| x == k).map(|(_, v)| v.trim().to_string()).unwrap_or_default();
    let back_tab = g("back");
    let tab = TABS.iter().find(|(k, _)| *k == back_tab).map(|(k, _)| *k);
    match g("what").as_str() {
        "approve" | "reject" | "cancel" => {
            let Ok(n) = g("n").parse::<i64>() else { return back("requests", "bad") };
            let Some(p) = ds.op_pending().unwrap_or_default().into_iter().find(|p| p.n == n) else { return back("requests", "gone") };
            match g("what").as_str() {
                "cancel" if p.by == s.name => {
                    let _ = ds.op_pending_take(n, &s.name, "request cancelled");
                    back("requests", "cancelled")
                }
                "cancel" => back("requests", "bad"),
                _ if s.role != Role::Owner => back("requests", "owner_only"),
                _ if p.by == s.name => back("requests", "own"),
                "reject" => {
                    let _ = ds.op_pending_take(n, &s.name, "request rejected");
                    back("requests", "rejected")
                }
                _ => approve(ds, cfg, s, p),
            }
        }
        _ => {
            let Some(a) = Act::from_form(f) else { return back(tab.unwrap_or("reports"), "bad") };
            let tab = tab.unwrap_or(tab_of(&a));
            if let Act::Suspend { why, .. } = &a
                && why.trim().is_empty()
            {
                return back(tab, "why");
            }
            if let Err(m) = precheck(ds, &a) {
                return back(tab, m);
            }
            let ask = match s.role {
                Role::Helper => !helper_may(ds, s, &a),
                Role::Owner => big(ds, &a) && ds.op_owners_on() >= 2,
            };
            if ask {
                let why = g("note");
                return match ds.op_request(a.what(), &a.json(), &why, &s.name) {
                    Ok(_) => back(tab, "asked"),
                    Err(_) => back(tab, "full"),
                };
            }
            match run(ds, cfg, &a, &s.name) {
                Ok(Some(code)) => code_back(tab, &code),
                Ok(None) => back(tab, "ok"),
                Err(m) => back(tab, m),
            }
        }
    }
}

fn approve(ds: &Ds, cfg: &OpCfg, s: &OpSession, p: Pending) -> Resp {
    let Some(a) = Act::from_json(&p.what, &p.args) else {
        let _ = ds.op_pending_take(p.n, &s.name, "request dropped (broken)");
        return back("requests", "bad");
    };
    // Still makes sense now? (e.g. someone already un-paused the account)
    if let Err(m) = precheck(ds, &a) {
        let _ = ds.op_pending_take(p.n, &s.name, "request dropped");
        return back("requests", m);
    }
    if ds.op_pending_take(p.n, &s.name, "request approved").is_err() {
        return back("requests", "gone");
    }
    match run(ds, cfg, &a, &format!("{} (요청 {})", s.name, p.by)) {
        Ok(Some(code)) => code_back("requests", &code),
        Ok(None) => back("requests", "approved"),
        Err(m) => back("requests", m),
    }
}

/// Refuse what can't be right before asking anyone.
fn precheck(ds: &Ds, a: &Act) -> Result<(), &'static str> {
    let admins = ds.op_admins().unwrap_or_default();
    let owner_on = |n: &str| admins.iter().any(|x| x.name == n && x.role == Role::Owner && !x.off);
    let exists = |n: &str| admins.iter().any(|x| x.name == n);
    match a {
        Act::Unsuspend { user } if ds.suspension_any(user).is_none() => Err("not_paused"),
        Act::Suspend { why, .. } | Act::DeleteAccount { why, .. } | Act::Takedown { why, .. } if why.trim().is_empty() => Err("why"),
        Act::DeleteAccount { user, .. } if ds.uik_of(user).is_none() => Err("no_user"),
        Act::Takedown { name, .. } if ds.op_addrs("", 1_000_000).map(|l| !l.iter().any(|x| x.name == *name)).unwrap_or(true) => Err("gone"),
        Act::AppealAccept { user, .. } | Act::AppealReject { user, .. } | Act::AppealShorten { user, .. } if !ds.appeal_open(user) => Err("gone"),
        Act::AppealReject { answer, .. } if answer.trim().is_empty() => Err("answer"),
        Act::AdminOff { name } | Act::AdminOn { name } | Act::AdminRole { name, .. } | Act::LogoutAll { name } if !exists(name) => Err("gone"),
        Act::AdminOff { name } if owner_on(name) && ds.op_owners_on() <= 1 => Err("last_owner"),
        Act::AdminRole { name, role } if role == "helper" && owner_on(name) && ds.op_owners_on() <= 1 => Err("last_owner"),
        Act::Hide { event, .. } | Act::Unhide { event } if event.is_empty() || event.len() > 256 => Err("bad"),
        Act::LegalClose { n, .. } if !ds.legal_open(*n) => Err("gone"),
        Act::LegalClose { state, note, .. } if state != "withdrawn" && note.trim().is_empty() => Err("note"),
        _ => Ok(()),
    }
}

fn run(ds: &Ds, cfg: &OpCfg, a: &Act, who: &str) -> Result<Option<String>, &'static str> {
    if let Act::Trust { what, f } = a {
        let Some(t) = &cfg.trust else { return Err("trust_off") };
        let (_, path, _, _, _) = trust_spec(what).ok_or("bad")?;
        let mut body = serde_json::Map::new();
        for (k, v) in f {
            let v = if k == "item" { serde_json::json!(v.parse::<u64>().unwrap_or(0)) } else { serde_json::json!(v) };
            body.insert(k.clone(), v);
        }
        if matches!(what.as_str(), "t_unbadge" | "t_unreserve" | "t_unclaim") {
            body.insert("remove".into(), serde_json::json!(true));
        }
        if what == "t_flag" && f.get("state").is_some_and(|x| x == "ok") {
            body.insert("state".into(), serde_json::json!(""));
        }
        let v = t.post(&format!("/_burumy/admin/trust/{path}"), &serde_json::Value::Object(body)).map_err(|_| "trust_fail")?;
        let _ = ds.note_op_by(who, what, &a.korean());
        return Ok(v["code"].as_str().map(str::to_string));
    }
    if let Act::Unhide { event } = a
        && let Some(t) = &cfg.trust
    {
        t.post("/_burumy/admin/trust/content", &serde_json::json!({ "event": event, "state": "restored" })).map_err(|_| "trust_fail")?;
    }
    if let Act::Hide { n, event, room, sender } = a
        && let Some(t) = &cfg.trust
    {
        // The public hidden list every app reads.
        t.post("/_burumy/admin/trust/hide", &serde_json::json!({ "event": event, "room": room, "sender": sender, "note": format!("v3 report #{n}") })).map_err(|_| "trust_fail")?;
    }
    let r = match a {
        Act::Done { n } => ds.report_done_by(*n, who),
        Act::Hide { n, event, room, sender } => ds.op_hide(event, room, sender, &format!("신고 #{n}"), who),
        Act::Unhide { event } => ds.op_unhide(event, who),
        Act::Suspend { user, days, why, start } => {
            let now = crate::now_secs();
            let begin = if *start > now { *start } else { 0 };
            let until = if *days == 0 { 0 } else { begin.max(now) + days * 86400 };
            ds.suspend_from(user, begin, until, why, who)
        }
        Act::DeleteAccount { user, forever, why } => ds.op_delete_account(user, *forever, why, who),
        Act::Takedown { name, days, why } => ds.op_addr_takedown(name, *days, why, who),
        Act::AddrUnban { name } => ds.op_addr_unban(name, who),
        Act::AppealAccept { user, answer } => ds.unsuspend_by(user, who).and_then(|_| ds.appeal_decide(user, "accepted", answer, who)),
        Act::AppealReject { user, answer } => ds.appeal_decide(user, "rejected", answer, who),
        Act::AppealShorten { user, days, answer } => {
            let why = ds.suspension(user).map(|(_, w)| w).unwrap_or_default();
            ds.suspend_by(user, crate::now_secs() + days * 86400, &why, who).and_then(|_| ds.appeal_decide(user, "shortened", answer, who))
        }
        Act::Unsuspend { user } => ds.unsuspend_by(user, who),
        Act::AdminOff { name } => ds.op_admin_set_off(name, true, who),
        Act::AdminOn { name } => ds.op_admin_set_off(name, false, who),
        Act::AdminRole { name, role } => ds.op_admin_set_role(name, Role::parse(role).unwrap_or(Role::Helper), who),
        Act::LogoutAll { name } => ds.op_logout_all(name, who),
        Act::Set { k, v } => ds.op_set(k, v, who),
        Act::Notice { text, kind, days } => ds.op_notice(text, kind, *days, who),
        Act::LegalAdd { agency, case_ref, asked, basis } => ds.legal_add(agency, case_ref, asked, basis, who).map(|_| ()),
        Act::LegalClose { n, state, note } => ds.legal_close(*n, state, note, who),
        Act::Trust { .. } => Ok(()),
    };
    r.map(|_| None).map_err(|_| "gone")
}

fn login_page(ds: &Ds, cfg: &OpCfg, q: &[(String, String)]) -> Resp {
    let g = |k: &str| q.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone()).unwrap_or_default();
    let mut note = String::new();
    if ds.op_admins().unwrap_or_default().is_empty() {
        note.push_str("<div class=note>아직 관리자가 없어요. 서버에서 <code>burumy-reports admin-add 이름 owner</code> 로 첫 관리자를 만들어 주세요.</div>");
    }
    if !g("wrong").is_empty() {
        note.push_str("<div class=note>이름, 운영자 키, 6자리 코드 중 하나가 맞지 않아요. 5번 틀리면 15분 동안 잠겨요.</div>");
    }
    if let Ok(u) = g("locked").parse::<u64>() {
        note.push_str(&format!("<div class=note>잘못된 시도가 많아서 잠겼어요. {} (한국 시간) 이후에 다시 해 주세요.</div>", esc(&when_kst(u))));
    }
    let body = format!(
        "<h1>부루미 운영자 관리</h1>{note}<div class=card><form method=post action=/login style='display:block'>\
<label for=name>관리자 이름</label><input id=name name=name autocomplete=username autocapitalize=off required>\
<label for=key>운영자 키</label><input id=key type=password name=key autocomplete=current-password required>\
<label for=code>휴대폰 인증 앱 6자리 코드</label><input id=code name=code inputmode=numeric autocomplete=one-time-code maxlength=7 required>\
<div><button class=go>열기</button></div></form></div>\
<p class=small>여기서는 대화 내용을 볼 수 없어요. 신고한 사람이 보여 준 메시지만 보여요. 들어오고 본 것은 모두 기록돼요.</p>"
    );
    Resp::page(shell("운영자 관리", &body, cfg.demo))
}

pub(crate) fn hidden(s: &OpSession) -> String {
    format!("<input type=hidden name=t value='{}'>", esc(&s.csrf))
}

pub(crate) fn btn(s: &OpSession, back_tab: &str, fields: &[(&str, &str)], label: &str, class: &str) -> String {
    let mut o = format!("<form method=post action=/act>{}<input type=hidden name=back value='{back_tab}'>", hidden(s));
    for (k, v) in fields {
        o.push_str(&format!("<input type=hidden name={k} value='{}'>", esc(v)));
    }
    o.push_str(&format!("<button class='{class}'>{}</button></form>", esc(label)));
    o
}

fn page(ds: &Ds, cfg: &OpCfg, s: &OpSession, q: &[(String, String)]) -> Resp {
    let g = |k: &str| q.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone()).unwrap_or_default();
    let tab = TABS.iter().find(|(k, _)| *k == g("tab")).map(|(k, _)| *k).unwrap_or("reports");
    let pending = ds.op_pending().unwrap_or_default();
    let reports_n = ds.reports().map(|r| r.len()).unwrap_or(0);
    let mut o = format!(
        "<div class=top><h1>부루미 운영자 관리</h1><div class=small>{} ({}) · <form method=post action=/logout>{}<button>로그아웃</button></form></div></div>",
        esc(&s.name),
        s.role.korean(),
        hidden(s)
    );
    if g("m") == "code" {
        o.push_str(&format!("<div class='note ok'>주인 코드를 만들었어요: <b>{}</b><br>이 코드는 다시 안 보여요. 본인 확인한 연락처로만 보내 주세요. 15분 안에 앱 가입 화면에서 쓰면 그 아이디가 열려요.</div>", esc(&g("code"))));
    }
    if let Some((_, text, good)) = MSGS.iter().find(|(k, _, _)| *k == g("m")) {
        o.push_str(&format!("<div class='note{}'>{}</div>", if *good { " ok" } else { "" }, text));
    }
    o.push_str("<nav>");
    for (k, label) in TABS {
        let count = match *k {
            "reports" if reports_n > 0 => format!("<span class=badge>{reports_n}</span>"),
            "requests" if !pending.is_empty() => format!("<span class=badge>{}</span>", pending.len()),
            _ => String::new(),
        };
        o.push_str(&format!("<a href='/?tab={k}' class='{}'>{label}{count}</a>", if *k == tab { "on" } else { "" }));
    }
    o.push_str("</nav>");
    let seen = match tab {
        "reports" => tab_reports(ds, cfg, s, &mut o),
        "accounts" => crate::opmore::tab_accounts(ds, s, &g("q"), &mut o),
        "requests" => tab_requests(s, &pending, &mut o),
        "admins" => tab_admins(ds, s, &mut o),
        "abuse" | "trust" | "ids" => crate::optrust::tab(cfg, s, tab, &mut o),
        "appeals" => crate::opmore::tab_appeals(ds, s, &mut o),
        "addrs" => crate::opmore::tab_addrs(ds, s, &g("q"), &mut o),
        "stats" => crate::opstats::tab_stats(ds, &mut o),
        "settings" => crate::opstats::tab_settings(ds, s, &mut o),
        "legal" => crate::opstats::tab_legal(ds, s, &mut o),
        _ => tab_log(ds, &mut o),
    };
    ds.op_view(&s.name, &seen);
    Resp::page(shell("운영자 관리", &o, cfg.demo))
}

fn tab_reports(ds: &Ds, cfg: &OpCfg, s: &OpSession, o: &mut String) -> String {
    let reports = ds.reports().unwrap_or_default();
    o.push_str(&format!(
        "<h2>신고 {}건</h2><p class=small>대화 내용은 신고한 사람이 보여 준 메시지만 보여요. '모두에게 가리기'는 모든 앱이 그 메시지를 가리게 해요. 정지 7일·30일은 바로, 영구 정지는 다른 주인 관리자 승인 후 돼요.</p>",
        reports.len()
    ));
    let Some(key) = &cfg.report_key else {
        o.push_str("<div class=card>신고 열쇠(BURUMY_REPORT_KEY_FILE)가 없어서 신고를 열 수 없어요.</div>");
        return "신고 (열쇠 없음)".into();
    };
    let mut seen = Vec::new();
    for (n, blob, at) in &reports {
        seen.push(format!("#{n}"));
        let v = report_line(ds, key, *n, blob, *at);
        o.push_str("<div class=card>");
        if let Some(e) = v["error"].as_str() {
            o.push_str(&format!("<b>#{n}</b> {} · 열 수 없음: {}", when_kst(*at), esc(e)));
        } else {
            let r = &v["report"];
            let reporter = r["reporter"].as_str().unwrap_or_default();
            let signed = if v["signed_by_reporter"] == true { "✓ 서명 확인" } else { "✗ 서명 안 맞음 (믿지 마세요)" };
            let from = r["msg"]["from"].as_str().unwrap_or_default();
            let sender = from.split('/').next().unwrap_or_default();
            let text = r["msg"]["text"].as_str().map(|t| t.chars().take(2000).collect::<String>()).unwrap_or_else(|| "(글이 아닌 메시지이거나, 신고한 폰에 메시지가 없어요)".into());
            let kind = r["msg"]["kind"].as_str().unwrap_or_default();
            let chat = r["chat"].as_str().unwrap_or_default();
            let paused = ds.suspension(sender).map(|(u, _)| if u == 0 { " · <b>영구 정지 중</b>".to_string() } else { format!(" · <b>{}까지 정지 중</b>", when_kst(u)) }).unwrap_or_default();
            o.push_str(&format!(
                "<b>#{n}</b> <span class=small>{} · 신고: {} ({signed}) · 대화 {}</span><div class=small>보낸 사람: <b>{}</b>{paused} · 종류 {}</div><div class=msg>{}</div><div class=small>메모: {}</div>",
                when_kst(*at),
                esc(reporter),
                esc(&short(chat)),
                esc(sender),
                esc(kind),
                esc(&text),
                esc(r["note"].as_str().unwrap_or_default()),
            ));
            let msg_id = r["msg"]["id"].as_str().unwrap_or_default();
            let ns = n.to_string();
            if !msg_id.is_empty() {
                // Apps name messages "$<id>" (same as the v2 hidden list).
                let ev = format!("${msg_id}");
                o.push_str(&btn(s, "reports", &[("what", "hide"), ("n", &ns), ("event", &ev), ("room", chat), ("sender", sender)], "모두에게 가리기", "red"));
            }
            if !sender.is_empty() {
                o.push_str(&format!(
                    "<form method=post action=/act>{}<input type=hidden name=back value=reports><input type=hidden name=what value=suspend><input type=hidden name=user value='{}'>\
<select name=days aria-label='정지 기간'><option value=7>7일</option><option value=30>30일</option><option value=0>영구 (승인 필요)</option></select> \
<input name=why value='신고 #{n}: ' aria-label='정지 이유' size=22> <button>보낸 사람 정지</button></form>",
                    hidden(s),
                    esc(sender)
                ));
            }
        }
        o.push_str(&btn(s, "reports", &[("what", "done"), ("n", &n.to_string())], "처리 끝", "go"));
        o.push_str("</div>");
    }
    let hid = ds.op_hidden_list(50).unwrap_or_default();
    if !hid.is_empty() {
        o.push_str("<h2>가린 메시지 (최근 50개)</h2><div class=card>");
        for (event, sender, note, at, who) in hid {
            o.push_str(&format!("<div class='row small'>{} · {} · 보낸 사람 {} · {} · {}<br>", when_kst(at), esc(&short(&event)), esc(&sender), esc(&note), esc(&who)));
            o.push_str(&btn(s, "reports", &[("what", "unhide"), ("event", &event)], "되돌리기 (승인 필요)", ""));
            o.push_str("</div>");
        }
        o.push_str("</div>");
    }
    if seen.is_empty() { "신고 (0건)".into() } else { format!("신고 {}", seen.join(",")) }
}

fn tab_requests(s: &OpSession, pending: &[Pending], o: &mut String) -> String {
    o.push_str("<h2>승인 요청</h2><p class=small>큰일(영구 정지, 90일 정지, 영구 정지 풀기, 가린 메시지 되돌리기, 관리자 끄기·역할 바꾸기)은 주인 관리자가 두 명 이상이면 다른 주인이 승인해야 실행돼요. 도우미가 올린 요청도 주인이 승인해요. 7일 동안 아무도 안 보면 사라져요.</p>");
    if pending.is_empty() {
        o.push_str("<div class=card><span class=small>기다리는 요청이 없어요.</span></div>");
    }
    for p in pending {
        let text = Act::from_json(&p.what, &p.args).map(|a| a.korean()).unwrap_or_else(|| "(알 수 없는 요청)".into());
        o.push_str(&format!("<div class=card><b>#{}</b> {}<div class=small>요청: {} · {}{}</div>", p.n, esc(&text), esc(&p.by), when_kst(p.at), if p.why.is_empty() { String::new() } else { format!(" · 메모: {}", esc(&p.why)) }));
        let ns = p.n.to_string();
        if p.by == s.name {
            o.push_str(&btn(s, "requests", &[("what", "cancel"), ("n", &ns)], "내 요청 취소", ""));
        } else if s.role == Role::Owner {
            o.push_str(&btn(s, "requests", &[("what", "approve"), ("n", &ns)], "승인하고 실행", "go"));
            o.push_str(&btn(s, "requests", &[("what", "reject"), ("n", &ns)], "거절", "red"));
        } else {
            o.push_str("<div class=small>주인 관리자가 승인할 수 있어요.</div>");
        }
        o.push_str("</div>");
    }
    format!("승인 요청 ({}건)", pending.len())
}

fn tab_admins(ds: &Ds, s: &OpSession, o: &mut String) -> String {
    let admins = ds.op_admins().unwrap_or_default();
    o.push_str("<h2>관리자</h2><p class=small>주인: 모든 일 · 도우미: 신고 처리, 가리기, 30일까지 정지. 새 관리자는 서버에서만 만들 수 있어요 (<code>burumy-reports admin-add 이름 helper</code>). 휴대폰을 잃어버리면 서버에서 <code>burumy-reports admin-reset 이름</code>.</p><div class='card scroll'><table><tr><th>이름</th><th>역할</th><th>상태</th><th>마지막 로그인</th><th></th></tr>");
    for a in &admins {
        o.push_str(&format!(
            "<tr><td>{}{}</td><td>{}</td><td>{}</td><td class=small>{}</td><td>",
            esc(&a.name),
            if a.name == s.name { " (나)" } else { "" },
            a.role.korean(),
            if a.off { "꺼짐" } else { "켜짐" },
            if a.last_login == 0 { "-".into() } else { when_kst(a.last_login) }
        ));
        if a.name == s.name {
            o.push_str(&btn(s, "admins", &[("what", "logout_all"), ("name", &a.name)], "모든 곳에서 로그아웃", ""));
        } else if s.role == Role::Owner {
            if a.off {
                o.push_str(&btn(s, "admins", &[("what", "admin_on"), ("name", &a.name)], "다시 켜기", ""));
            } else {
                o.push_str(&btn(s, "admins", &[("what", "admin_off"), ("name", &a.name)], "끄기", "red"));
            }
            let other = if a.role == Role::Owner { "helper" } else { "owner" };
            let label = if a.role == Role::Owner { "도우미로 바꾸기" } else { "주인으로 바꾸기" };
            o.push_str(&btn(s, "admins", &[("what", "admin_role"), ("name", &a.name), ("role", other)], label, ""));
            o.push_str(&btn(s, "admins", &[("what", "logout_all"), ("name", &a.name)], "로그아웃 시키기", ""));
        }
        o.push_str("</td></tr>");
    }
    o.push_str("</table></div>");
    let owners = ds.op_owners_on();
    if owners < 2 {
        o.push_str("<div class=note>주인 관리자가 한 명뿐이라 큰일도 혼자 바로 실행돼요. 오픈 전에 주인을 한 명 더 두는 걸 추천해요 (영구 정지를 한 사람이 실수로 못 하게).</div>");
    }
    "관리자 목록".into()
}

fn tab_log(ds: &Ds, o: &mut String) -> String {
    o.push_str("<h2>처리 기록 (최근 200개)</h2><p class=small>누가 언제 무엇을 했는지. 대화 내용은 없어요. 지워지지 않아요.</p><div class='card scroll'><table><tr><th>언제 (한국)</th><th>누가</th><th>무엇</th><th>대상</th></tr>");
    for (at, who, what, target) in ds.op_log_full(200).unwrap_or_default() {
        o.push_str(&format!("<tr><td class=small>{}</td><td>{}</td><td>{}</td><td class=small>{}</td></tr>", when_kst(at), esc(if who.is_empty() { "서버" } else { &who }), esc(&what), esc(&target)));
    }
    o.push_str("</table></div><h2>본 기록 (최근 200개)</h2><p class=small>누가 언제 어떤 화면을 봤는지, 로그인 성공·실패. 400일 보관.</p><div class='card scroll'><table><tr><th>언제 (한국)</th><th>누가</th><th>무엇</th></tr>");
    for (at, who, what) in ds.op_views(200).unwrap_or_default() {
        o.push_str(&format!("<tr><td class=small>{}</td><td>{}</td><td class=small>{}</td></tr>", when_kst(at), esc(&who), esc(&what)));
    }
    o.push_str("</table></div>");
    "기록".into()
}
