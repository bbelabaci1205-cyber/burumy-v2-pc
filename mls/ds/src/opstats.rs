// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Admin page, part 6 (2026-12-04, Eric: "꼭 필요한 기능 점검해서 다
//! 업데이트"): 통계 (numbers only, never who), 설정 (sign-ups open / per
//! hour / per address, changed without restarting the server), 공지 (one
//! notice every app shows, e.g. maintenance), 법적 요청 (every police /
//! court request written down: what was asked, on what basis, what we
//! gave; handing anything over needs two owners).
use rusqlite::{OptionalExtension, params};

use crate::ops::OpSession;
use crate::oppage::{esc, hidden, when_kst};
use crate::{Ds, DsError, Lk, dberr, now_secs};

pub(crate) const STATS_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS op_settings (k TEXT PRIMARY KEY, v TEXT NOT NULL, at INTEGER NOT NULL, who TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS op_counts (day INTEGER NOT NULL, k TEXT NOT NULL, n INTEGER NOT NULL, PRIMARY KEY (day, k));
CREATE TABLE IF NOT EXISTS legal_reqs (n INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, agency TEXT NOT NULL, case_ref TEXT NOT NULL, asked TEXT NOT NULL, basis TEXT NOT NULL, state TEXT NOT NULL DEFAULT 'open', note TEXT NOT NULL DEFAULT '', closed INTEGER NOT NULL DEFAULT 0, who TEXT NOT NULL);
";

/// Settings an operator may change: (key, Korean label, check).
pub(crate) const SETTINGS: &[(&str, &str)] = &[
    ("signups_open", "새 가입 받기"),
    ("signups_per_hour", "1시간에 새 가입 (전체)"),
    ("signups_per_address", "1시간에 새 가입 (같은 인터넷 주소)"),
];

pub(crate) fn setting_ok(k: &str, v: &str) -> bool {
    match k {
        "signups_open" => matches!(v, "on" | "off"),
        "signups_per_hour" => v.parse::<u32>().is_ok_and(|n| (1..=100_000).contains(&n)),
        "signups_per_address" => v.parse::<u32>().is_ok_and(|n| (1..=100).contains(&n)),
        _ => false,
    }
}

/// Legal request outcomes. Anything handed over = two owners.
pub(crate) const LEGAL_RESULTS: &[(&str, &str)] = &[
    ("given", "자료 제공"),
    ("partial", "일부 제공"),
    ("none", "가진 자료 없음"),
    ("refused", "거부 (근거 부족)"),
    ("withdrawn", "요청 철회"),
];

#[derive(Clone, Debug)]
pub struct LegalReq {
    pub n: i64,
    pub at: u64,
    pub agency: String,
    pub case_ref: String,
    pub asked: String,
    pub basis: String,
    pub state: String,
    pub note: String,
    pub closed: u64,
    pub who: String,
}

/// The notice every app shows (kind = info / maint), until when.
pub type Notice = burumy_mls_proto::NoticeOk;

pub(crate) fn setting_in(c: &rusqlite::Connection, k: &str) -> Option<String> {
    c.query_row("SELECT v FROM op_settings WHERE k = ?1", params![k], |x| x.get(0)).optional().ok().flatten()
}

/// Count something for today (a number only; never who).
pub(crate) fn count_bump_in(c: &rusqlite::Connection, k: &str) {
    let day = (now_secs() / 86400) as i64;
    let _ = c.execute("INSERT INTO op_counts (day, k, n) VALUES (?1, ?2, 1) ON CONFLICT (day, k) DO UPDATE SET n = n + 1", params![day, k]);
}

impl Ds {
    pub fn setting(&self, k: &str) -> Option<String> {
        setting_in(&self.db.lk(), k)
    }
    pub(crate) fn setting_u32(&self, k: &str) -> Option<u32> {
        self.setting(k).and_then(|v| v.parse().ok())
    }

    /// Operator: change a setting (checked; written to the log).
    pub fn op_set(&self, k: &str, v: &str, who: &str) -> Result<(), DsError> {
        if !setting_ok(k, v) && !k.starts_with("notice") {
            return Err(DsError::Bad("setting"));
        }
        let c = self.db.lk();
        c.execute(
            "INSERT INTO op_settings (k, v, at, who) VALUES (?1, ?2, ?3, ?4) ON CONFLICT (k) DO UPDATE SET v = excluded.v, at = excluded.at, who = excluded.who",
            params![k, v, now_secs() as i64, who],
        )
        .map_err(dberr)?;
        Self::log_op_by(&c, who, "setting", &format!("{k} = {}", v.chars().take(60).collect::<String>()))
    }

    pub(crate) fn count_bump(&self, k: &str) {
        count_bump_in(&self.db.lk(), k);
    }
    fn count_since(&self, k: &str, days: u64) -> u64 {
        let from = (now_secs() / 86400).saturating_sub(days.saturating_sub(1)) as i64;
        self.db
            .lk()
            .query_row("SELECT COALESCE(SUM(n), 0) FROM op_counts WHERE k = ?1 AND day >= ?2", params![k, from], |x| x.get::<_, i64>(0))
            .unwrap_or(0) as u64
    }

    /// The notice apps show now (empty when none or past).
    pub fn notice_now(&self) -> Notice {
        let text = self.setting("notice_text").unwrap_or_default();
        let until = self.setting("notice_until").and_then(|v| v.parse().ok()).unwrap_or(0u64);
        if text.is_empty() || (until != 0 && until < now_secs()) {
            return Notice::default();
        }
        Notice {
            text,
            kind: self.setting("notice_kind").unwrap_or_else(|| "info".into()),
            until,
            at: self.db.lk().query_row("SELECT at FROM op_settings WHERE k = 'notice_text'", [], |x| x.get::<_, i64>(0)).unwrap_or(0) as u64,
        }
    }
    /// Phones: the notice (same for everyone; nothing about who asks).
    pub fn notice(&self, _r: burumy_mls_proto::NoticeGet) -> Result<Notice, DsError> {
        Ok(self.notice_now())
    }
    /// Operator: put up a notice (empty text = take it down).
    pub fn op_notice(&self, text: &str, kind: &str, days: u64, who: &str) -> Result<(), DsError> {
        if text.chars().count() > 300 || !matches!(kind, "info" | "maint") || text.chars().any(|c| c.is_control() && c != '\n') {
            return Err(DsError::Bad("notice"));
        }
        let until = if days == 0 || text.is_empty() { 0 } else { now_secs() + days * 86400 };
        self.op_set("notice_kind", kind, who)?;
        self.op_set("notice_until", &until.to_string(), who)?;
        self.op_set("notice_text", text, who)
    }

    /// Operator: numbers for the page (and a transparency report). Label, value.
    pub fn op_stats(&self) -> Vec<(&'static str, String)> {
        let one = |sql: &str| self.db.lk().query_row(sql, [], |x| x.get::<_, i64>(0)).unwrap_or(0).max(0) as u64;
        let now = now_secs() as i64;
        let week = now - 7 * 86400;
        let log7 = |what: &str| {
            self.db
                .lk()
                .query_row("SELECT COUNT(*) FROM op_log WHERE what = ?1 AND at >= ?2", params![what, week], |x| x.get::<_, i64>(0))
                .unwrap_or(0) as u64
        };
        let paused = self.suspended_all().unwrap_or_default();
        let booked = paused.iter().filter(|(_, st, _, _)| *st > now as u64).count();
        vec![
            ("가입한 아이디", one("SELECT COUNT(*) FROM users").to_string()),
            ("연결된 기기", one("SELECT COUNT(*) FROM book").to_string()),
            ("새 가입 (오늘)", self.count_since("signup", 1).to_string()),
            ("새 가입 (7일)", self.count_since("signup", 7).to_string()),
            ("가입 막힘 (7일, 한도 넘음)", self.count_since("signup_refused", 7).to_string()),
            ("공개 채널·그룹", one("SELECT COUNT(*) FROM addrs").to_string()),
            ("기다리는 신고", one("SELECT COUNT(*) FROM reports").to_string()),
            ("들어온 신고 (7일)", self.count_since("report", 7).to_string()),
            ("처리한 신고 (7일)", log7("report done").to_string()),
            ("지금 정지 중", (paused.len() - booked).to_string()),
            ("예약된 정지", booked.to_string()),
            ("기다리는 이의신청", one("SELECT COUNT(*) FROM appeals WHERE state = 'open'").to_string()),
            ("모두에게 가린 메시지", one("SELECT COUNT(*) FROM op_hidden").to_string()),
            ("내린 채널·그룹 (7일)", log7("address takedown").to_string()),
            ("관리자가 지운 계정 (7일)", log7("account delete").to_string()),
            ("법적 요청 (올해)", self.legal_year_count(false).to_string()),
            ("그중 자료 제공 (올해)", self.legal_year_count(true).to_string()),
            ("암호화 백업 조각", one("SELECT COUNT(*) FROM backups").to_string()),
            ("암호화 백업 크기", mb(one("SELECT COALESCE(SUM(length(blob)), 0) FROM backups"))),
        ]
    }

    fn legal_year_count(&self, given: bool) -> u64 {
        // From 1 January (UTC) this year.
        let days = now_secs() / 86400;
        let (y, _, _) = civil(days as i64);
        let jan1 = days_from_civil(y, 1, 1) * 86400;
        let sql = if given {
            "SELECT COUNT(*) FROM legal_reqs WHERE at >= ?1 AND state IN ('given', 'partial')"
        } else {
            "SELECT COUNT(*) FROM legal_reqs WHERE at >= ?1"
        };
        self.db.lk().query_row(sql, params![jan1], |x| x.get::<_, i64>(0)).unwrap_or(0) as u64
    }

    pub fn legal_add(&self, agency: &str, case_ref: &str, asked: &str, basis: &str, who: &str) -> Result<i64, DsError> {
        let c = self.db.lk();
        if c.query_row("SELECT COUNT(*) FROM legal_reqs WHERE state = 'open'", [], |x| x.get::<_, i64>(0)).map_err(dberr)? >= 10_000 {
            return Err(DsError::Full);
        }
        c.execute(
            "INSERT INTO legal_reqs (at, agency, case_ref, asked, basis, who) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![now_secs() as i64, agency, case_ref, asked, basis, who],
        )
        .map_err(dberr)?;
        let n = c.last_insert_rowid();
        Self::log_op_by(&c, who, "legal request", &format!("#{n} {agency}"))?;
        Ok(n)
    }
    pub fn legal_close(&self, n: i64, state: &str, note: &str, who: &str) -> Result<(), DsError> {
        if !LEGAL_RESULTS.iter().any(|(k, _)| *k == state) {
            return Err(DsError::Bad("state"));
        }
        let c = self.db.lk();
        let k = c
            .execute(
                "UPDATE legal_reqs SET state = ?2, note = ?3, closed = ?4 WHERE n = ?1 AND state = 'open'",
                params![n, state, note, now_secs() as i64],
            )
            .map_err(dberr)?;
        if k == 0 {
            return Err(DsError::NotFound);
        }
        Self::log_op_by(&c, who, "legal answer", &format!("#{n} -> {state}"))
    }
    pub fn legal_open(&self, n: i64) -> bool {
        self.db.lk().query_row("SELECT 1 FROM legal_reqs WHERE n = ?1 AND state = 'open'", params![n], |_| Ok(())).optional().ok().flatten().is_some()
    }
    pub fn legal_list(&self) -> Vec<LegalReq> {
        let c = self.db.lk();
        let Ok(mut q) = c.prepare(
            "SELECT n, at, agency, case_ref, asked, basis, state, note, closed, who FROM legal_reqs ORDER BY (state = 'open') DESC, n DESC LIMIT 200",
        ) else {
            return vec![];
        };
        q.query_map([], |x| {
            Ok(LegalReq {
                n: x.get(0)?,
                at: x.get::<_, i64>(1)? as u64,
                agency: x.get(2)?,
                case_ref: x.get(3)?,
                asked: x.get(4)?,
                basis: x.get(5)?,
                state: x.get(6)?,
                note: x.get(7)?,
                closed: x.get::<_, i64>(8)? as u64,
                who: x.get(9)?,
            })
        })
        .map(|r| r.filter_map(Result::ok).collect())
        .unwrap_or_default()
    }
}

fn mb(bytes: u64) -> String {
    if bytes < 1024 * 1024 { format!("{} KB", bytes / 1024) } else { format!("{:.1} MB", bytes as f64 / 1048576.0) }
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, d)
}

// ---- page tabs ----

pub(crate) fn tab_stats(ds: &Ds, o: &mut String) -> String {
    o.push_str("<h2>통계</h2><p class=small>숫자만 있어요. 누가 누구와 이야기하는지, 누가 언제 가입했는지는 서버가 몰라요. 투명성 보고서(1년에 한 번 공개)에 이 숫자를 써요.</p><div class=card><table>");
    for (k, v) in ds.op_stats() {
        o.push_str(&format!("<tr><td>{}</td><td style='text-align:right'><b>{}</b></td></tr>", esc(k), esc(&v)));
    }
    o.push_str("</table></div>");
    "통계".into()
}

pub(crate) fn tab_settings(ds: &Ds, s: &OpSession, o: &mut String) -> String {
    let open = ds.setting("signups_open").unwrap_or_else(|| "on".into());
    let per_hour = ds.setting_u32("signups_per_hour").unwrap_or(ds.signups_per_hour_default());
    let per_addr = ds.setting_u32("signups_per_address").unwrap_or(crate::SIGNUPS_PER_ADDRESS);
    o.push_str(&format!(
        "<h2>설정</h2><p class=small>서버를 다시 켜지 않아도 바로 바뀌어요. 바꾼 사람과 시간은 기록에 남아요. 도우미가 바꾸면 주인 관리자 승인 요청이 돼요.</p>\
<div class=card><b>새 가입</b> <span class=small>지금: {}</span>\
<form method=post action=/act>{h}<input type=hidden name=back value=settings><input type=hidden name=what value=set><input type=hidden name=k value=signups_open>\
<button name=v value=on class=go>가입 받기</button> <button name=v value=off class=red>가입 잠시 막기 (점검·공격 때)</button></form></div>\
<div class=card><form method=post action=/act>{h}<input type=hidden name=back value=settings><input type=hidden name=what value=set><input type=hidden name=k value=signups_per_hour>\
<label for=sph>1시간에 새 가입 (전체, 1~100000)</label><input id=sph name=v inputmode=numeric size=7 value='{per_hour}'> <button>바꾸기</button></form>\
<form method=post action=/act>{h}<input type=hidden name=back value=settings><input type=hidden name=what value=set><input type=hidden name=k value=signups_per_address>\
<label for=spa>1시간에 새 가입 (같은 인터넷 주소, 1~100)</label><input id=spa name=v inputmode=numeric size=4 value='{per_addr}'> <button>바꾸기</button></form>\
<p class=small>추천: 출시 첫날 전체 60, 같은 주소 5. 공격이 보이면 줄이고, 잘 되면 늘려요.</p></div>",
        if open == "off" { "<b style='color:#d33'>막힘</b>" } else { "받는 중" },
        h = hidden(s),
    ));
    let n = ds.notice_now();
    o.push_str(&format!(
        "<h2>전체 공지</h2><p class=small>모든 앱 맨 위에 한 줄로 보여요 (최대 300자). '점검'은 노란색, '안내'는 회색. 빈칸으로 올리면 내려가요.</p>\
<div class=card><div class=small>지금: {}</div><form method=post action=/act style='display:block'>{h}<input type=hidden name=back value=settings><input type=hidden name=what value=notice>\
<label for=nt>공지 내용</label><textarea id=nt name=text maxlength=300 rows=3 style='width:100%'>{}</textarea>\
<label for=nk>종류</label><select id=nk name=kind><option value=info>안내</option><option value=maint{}>점검</option></select> \
<label for=nd>며칠 동안</label><select id=nd name=days><option value=1>1일</option><option value=3>3일</option><option value=7>7일</option><option value=0>내릴 때까지</option></select> \
<button class=go>올리기</button></form></div>",
        if n.text.is_empty() {
            "공지 없음".to_string()
        } else {
            format!("{} · {}", if n.kind == "maint" { "점검" } else { "안내" }, if n.until == 0 { "내릴 때까지".to_string() } else { format!("{}까지", when_kst(n.until)) })
        },
        esc(&n.text),
        if n.kind == "maint" { " selected" } else { "" },
        h = hidden(s),
    ));
    "설정".into()
}

pub(crate) fn tab_legal(ds: &Ds, s: &OpSession, o: &mut String) -> String {
    let list = ds.legal_list();
    let open = list.iter().filter(|r| r.state == "open").count();
    o.push_str(&format!(
        "<h2>법적 요청 {open}건</h2><p class=small>경찰·법원 등의 자료 요청을 모두 여기 적어요. 서버엔 대화 내용·친구 목록이 없어서 줄 수 있는 건 '계정' 탭에서 보이는 것(아이디 있음, 기기 수, 정지 기록 등)뿐이에요. 자료를 주는 결정은 주인 관리자 2명이 해야 해요. 올해 숫자는 '통계'에 나오고 투명성 보고서에 써요.</p>\
<div class=card><b>새 요청 적기</b><form method=post action=/act style='display:block'>{h}<input type=hidden name=back value=legal><input type=hidden name=what value=legal_add>\
<label for=la>기관</label><input id=la name=agency maxlength=100 required placeholder='예: 서울OO경찰서'>\
<label for=lc>문서 번호</label><input id=lc name=case_ref maxlength=100 placeholder='예: 2027-영장-123'>\
<label for=lq>요청한 것</label><textarea id=lq name=asked maxlength=1000 rows=2 style='width:100%' required placeholder='예: 아이디 abc의 가입일, 접속 기록'></textarea>\
<label for=lb>법적 근거</label><input id=lb name=basis maxlength=200 required placeholder='예: 압수수색영장 / 통신자료 제공 요청'> <button class=go>적기</button></form></div>",
        h = hidden(s),
    ));
    for r in &list {
        let state = LEGAL_RESULTS.iter().find(|(k, _)| *k == r.state).map(|(_, v)| *v).unwrap_or("<b>답 기다림</b>");
        o.push_str(&format!(
            "<div class=card><b>#{} {}</b> <span class=small>{} · {} · 적은 사람 {}</span><div class=small>문서: {} · 근거: {}</div><div class=msg>{}</div><div class=small>결과: {state}{}</div>",
            r.n,
            esc(&r.agency),
            when_kst(r.at),
            if r.closed > 0 { format!("{} 답함", when_kst(r.closed)) } else { "열림".into() },
            esc(&r.who),
            esc(&r.case_ref),
            esc(&r.basis),
            esc(&r.asked),
            if r.note.is_empty() { String::new() } else { format!(" · {}", esc(&r.note)) },
        ));
        if r.state == "open" {
            let opts: String = LEGAL_RESULTS.iter().map(|(k, v)| format!("<option value={k}>{v}</option>")).collect();
            o.push_str(&format!(
                "<form method=post action=/act>{}<input type=hidden name=back value=legal><input type=hidden name=what value=legal_close><input type=hidden name=n value={}>\
<select name=state aria-label='결과'>{opts}</select> <input name=note maxlength=300 size=24 placeholder='준 것 / 거부 이유' aria-label='메모'> <button>답 적기</button></form>",
                hidden(s),
                r.n
            ));
        }
        o.push_str("</div>");
    }
    format!("법적 요청 {}건", list.len())
}
