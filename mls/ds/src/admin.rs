// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! 운영자 관리 페이지 (new engine). v2's operator saw reports and paused
//! accounts on the Matrix server; here reports arrive sealed to the
//! operator's report key (core/src/report.rs), so this page opens them and
//! lets the operator act:
//! - 처리 끝: the report is dealt with (deleted);
//! - 모두에게 가리기: the message id goes on the trust service's public
//!   hidden list, so every app hides it (the server can't touch chats);
//! - 보낸 사람 정지 7일 / 30일 / 영구 and 풀기 (see `Ds::suspend`);
//! - 처리 기록: what was done and when (no chat words).
//!
//! Run: `burumy-reports serve` (README in ds/src/bin/reports.rs). It
//! listens on 127.0.0.1 only by default; reach it through an SSH tunnel.
use std::sync::Arc;

use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};

use crate::{Ds, ct_eq, now_secs, opkey::OpKey, report_line};

pub struct AdminCfg {
    /// The operator's page key (BURUMY_ADMIN_KEY, 24+ characters).
    pub key: String,
    /// Opens the sealed reports (BURUMY_REPORT_KEY_FILE).
    pub report_key: Option<OpKey>,
    /// Trust service and its operator key, for "hide for everyone".
    pub trust_url: Option<String>,
    pub trust_key: Option<String>,
}

type St = State<(Arc<Ds>, Arc<AdminCfg>)>;

pub fn router(ds: Arc<Ds>, cfg: Arc<AdminCfg>) -> Router {
    Router::new().route("/", get(page)).route("/login", post(login)).route("/act", post(act)).with_state((ds, cfg))
}

fn cookie_value(ds: &Ds, cfg: &AdminCfg) -> String {
    let h = ds.sha256(format!("burumy admin v0\0{}", cfg.key).as_bytes());
    h.iter().map(|b| format!("{b:02x}")).collect()
}

fn authed(ds: &Ds, h: &HeaderMap, cfg: &AdminCfg) -> bool {
    if cfg.key.len() < 24 {
        return false;
    }
    let want = cookie_value(ds, cfg);
    h.get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|p| p.trim().strip_prefix("op="))
        .any(|v| ct_eq(v.as_bytes(), want.as_bytes()))
}

fn html(body: String) -> Response {
    let mut r = (StatusCode::OK, body).into_response();
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert(
        "content-security-policy",
        HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; frame-ancestors 'none'"),
    );
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    r
}

fn back() -> Response {
    let mut r = StatusCode::SEE_OTHER.into_response();
    r.headers_mut().insert(header::LOCATION, HeaderValue::from_static("/"));
    r
}

/// &, <, >, " and ' as entities (report words are written by anyone).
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

/// `application/x-www-form-urlencoded` pairs.
fn form(body: &[u8]) -> Vec<(String, String)> {
    fn dec(s: &str) -> String {
        let b = s.as_bytes();
        let mut out = vec![];
        let mut i = 0;
        while i < b.len() {
            let hex = |x: u8| (x as char).to_digit(16).map(|d| d as u8);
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
    String::from_utf8_lossy(body)
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (dec(k), dec(v))
        })
        .collect()
}

/// "2026-12-03 19:20 UTC".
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

const STYLE: &str = "body{font:15px/1.5 -apple-system,system-ui,sans-serif;margin:0 auto;max-width:860px;padding:16px;background:#f2f2f7;color:#111}\
h1{font-size:22px}h2{font-size:17px;margin-top:28px}.card{background:#fff;border-radius:12px;padding:12px 14px;margin:10px 0}\
.msg{white-space:pre-wrap;background:#f6f6f8;border-radius:8px;padding:8px;margin:6px 0;word-break:break-word}\
.small{color:#666;font-size:13px}form{display:inline}button{font:inherit;border:0;border-radius:8px;padding:6px 10px;margin:4px 4px 0 0;background:#e5e5ea;cursor:pointer}\
button.red{background:#ff3b30;color:#fff}button.go{background:#34c759;color:#fff}input{font:inherit;padding:6px;border:1px solid #ccc;border-radius:8px}\
@media (prefers-color-scheme:dark){body{background:#000;color:#eee}.card{background:#1c1c1e}.msg{background:#2c2c2e}.small{color:#aaa}button{background:#3a3a3c;color:#eee}}";

fn shell(title: &str, inner: &str) -> String {
    format!("<!doctype html><html lang=ko><meta charset=utf-8><meta name=viewport content='width=device-width,initial-scale=1'><title>{title}</title><style>{STYLE}</style><body>{inner}</body></html>")
}

async fn page(State((ds, cfg)): St, h: HeaderMap) -> Response {
    if !authed(&ds, &h, &cfg) {
        let note = if cfg.key.len() < 24 { "<p>BURUMY_ADMIN_KEY(24자 이상)가 설정되지 않아 열 수 없어요.</p>" } else { "" };
        return html(shell(
            "운영자 관리",
            &format!("<h1>부루미 운영자 관리</h1>{note}<form method=post action=/login><input type=password name=key placeholder='운영자 키' autocomplete=current-password> <button class=go>열기</button></form>"),
        ));
    }
    let mut o = String::from("<h1>부루미 운영자 관리</h1><p class=small>새 엔진(v3) 신고 · 정지 · 처리 기록. 대화 내용은 신고한 사람이 보여 준 메시지만 보여요.</p>");
    // Reports.
    let reports = ds.reports().unwrap_or_default();
    o.push_str(&format!("<h2>신고 {}건</h2>", reports.len()));
    let Some(key) = &cfg.report_key else {
        o.push_str("<div class=card>신고 열쇠(BURUMY_REPORT_KEY_FILE)가 없어서 신고를 열 수 없어요.</div>");
        return html(shell("운영자 관리", &o));
    };
    let can_hide = cfg.trust_url.is_some() && cfg.trust_key.is_some();
    for (n, blob, at) in reports {
        let v = report_line(&ds, key, n, &blob, at);
        o.push_str("<div class=card>");
        if let Some(e) = v["error"].as_str() {
            o.push_str(&format!("<b>#{n}</b> {} · 열 수 없음: {}", when(at), esc(e)));
        } else {
            let r = &v["report"];
            let reporter = r["reporter"].as_str().unwrap_or_default();
            let signed = if v["signed_by_reporter"] == true { "✓ 서명 확인" } else { "✗ 서명 안 맞음 (믿지 마세요)" };
            let from = r["msg"]["from"].as_str().unwrap_or_default();
            let sender = from.split('/').next().unwrap_or_default();
            let text = r["msg"]["text"].as_str().map(|t| t.chars().take(2000).collect::<String>()).unwrap_or_else(|| "(글이 아닌 메시지이거나, 신고한 폰에 메시지가 없어요)".into());
            let kind = r["msg"]["kind"].as_str().unwrap_or_default();
            o.push_str(&format!(
                "<b>#{n}</b> <span class=small>{} · 신고: {} ({signed}) · 대화 {}</span><div class=small>보낸 사람: <b>{}</b> · 종류 {}</div><div class=msg>{}</div><div class=small>메모: {}</div>",
                when(at),
                esc(reporter),
                esc(&r["chat"].as_str().unwrap_or_default().chars().take(12).collect::<String>()),
                esc(sender),
                esc(kind),
                esc(&text),
                esc(r["note"].as_str().unwrap_or_default()),
            ));
            let msg_id = r["msg"]["id"].as_str().unwrap_or_default();
            if can_hide && !msg_id.is_empty() {
                o.push_str(&format!(
                    "<form method=post action=/act><input type=hidden name=what value=hide><input type=hidden name=n value={n}><input type=hidden name=event value='${}'><input type=hidden name=room value='{}'><input type=hidden name=sender value='{}'><button class=red>모두에게 가리기</button></form>",
                    esc(msg_id),
                    esc(r["chat"].as_str().unwrap_or_default()),
                    esc(sender)
                ));
            }
            if !sender.is_empty() {
                for (days, label) in [(7, "7일 정지"), (30, "30일 정지"), (0, "영구 정지")] {
                    o.push_str(&format!(
                        "<form method=post action=/act><input type=hidden name=what value=suspend><input type=hidden name=user value='{}'><input type=hidden name=days value={days}><button>보낸 사람 {label}</button></form>",
                        esc(sender)
                    ));
                }
            }
        }
        o.push_str(&format!("<form method=post action=/act><input type=hidden name=what value=done><input type=hidden name=n value={n}><button class=go>처리 끝</button></form></div>"));
    }
    if !can_hide {
        o.push_str("<p class=small>'모두에게 가리기'는 TRUST_URL · TRUST_OPERATOR_KEY를 넣으면 나와요.</p>");
    }
    // Paused accounts.
    o.push_str("<h2>정지된 계정</h2><div class=card>");
    let list = ds.suspended().unwrap_or_default();
    if list.is_empty() {
        o.push_str("<span class=small>없어요.</span>");
    }
    for (u, until) in list {
        let till = if until == 0 { "영구".to_string() } else { format!("{}까지", when(until)) };
        o.push_str(&format!(
            "<div><b>{}</b> <span class=small>{till}</span> <form method=post action=/act><input type=hidden name=what value=unsuspend><input type=hidden name=user value='{}'><button>풀기</button></form></div>",
            esc(&u),
            esc(&u)
        ));
    }
    o.push_str("<div style='margin-top:10px'><form method=post action=/act><input type=hidden name=what value=suspend><input name=user placeholder='아이디'> <input name=days placeholder='일 (0 = 영구)' size=8> <button>정지</button></form></div></div>");
    // Log.
    o.push_str("<h2>처리 기록 (최근 100개)</h2><div class=card>");
    for (at, what, target) in ds.op_log(100).unwrap_or_default() {
        o.push_str(&format!("<div class=small>{} · {} · {}</div>", when(at), esc(&what), esc(&target)));
    }
    o.push_str("</div>");
    html(shell("운영자 관리", &o))
}

async fn login(State((ds, cfg)): St, body: Bytes) -> Response {
    let f = form(&body);
    let given = f.iter().find(|(k, _)| k == "key").map(|(_, v)| v.as_str()).unwrap_or_default();
    if cfg.key.len() < 24 || !ct_eq(given.as_bytes(), cfg.key.as_bytes()) {
        // Slow wrong keys down.
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        return back();
    }
    let mut r = back();
    if let Ok(v) = HeaderValue::from_str(&format!("op={}; HttpOnly; SameSite=Strict; Path=/; Max-Age=43200", cookie_value(&ds, &cfg))) {
        r.headers_mut().insert(header::SET_COOKIE, v);
    }
    r
}

async fn act(State((ds, cfg)): St, h: HeaderMap, body: Bytes) -> Response {
    if !authed(&ds, &h, &cfg) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let f = form(&body);
    let get = |k: &str| f.iter().find(|(x, _)| x == k).map(|(_, v)| v.trim().to_string()).unwrap_or_default();
    let user = get("user");
    let ok_user = !user.is_empty() && user.len() <= 128 && !user.contains('/');
    match get("what").as_str() {
        "done" => {
            if let Ok(n) = get("n").parse() {
                let _ = ds.report_done(n);
            }
        }
        "suspend" if ok_user => {
            let days: u64 = get("days").parse().unwrap_or(7);
            let until = if days == 0 { 0 } else { now_secs() + days.min(3650) * 86400 };
            let _ = ds.suspend(&user, until);
        }
        "unsuspend" if ok_user => {
            let _ = ds.unsuspend(&user);
        }
        "hide" => {
            let (Some(url), Some(key)) = (&cfg.trust_url, &cfg.trust_key) else { return back() };
            let body = serde_json::json!({ "event": get("event"), "room": get("room"), "sender": get("sender"), "note": format!("v3 report #{}", get("n")) });
            let sent = reqwest::Client::new()
                .post(format!("{}/_burumy/admin/trust/hide", url.trim_end_matches('/')))
                .header("x-operator-key", key)
                .json(&body)
                .timeout(std::time::Duration::from_secs(10))
                .send()
                .await
                .is_ok_and(|r| r.status().is_success());
            if !sent {
                return html(shell("운영자 관리", "<p>신뢰 목록 서비스에 가리기를 못 보냈어요. 서비스가 켜져 있는지, 키가 맞는지 확인해 주세요.</p><p><a href=/>돌아가기</a></p>"));
            }
            let _ = ds.note_op("hide", &get("event"));
        }
        _ => return StatusCode::BAD_REQUEST.into_response(),
    }
    back()
}
