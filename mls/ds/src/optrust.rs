// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Admin page tabs for the trust service (2026-12-04): 불법·협박 (illegal
//! and extortion reports, rights-holder requests, takedown numbers, spam
//! rules), 사칭·배지 (impersonation reports, badge applications, badges and
//! labels), 예약 아이디 (owner requests, hand-over codes, extra reserved
//! names). The service keeps the data; this page reads its queue with the
//! operator key the page server holds (operators never see that key).
use serde_json::Value;

use crate::ops::OpSession;
use crate::oppage::{OpCfg, btn, esc, hidden, short, when_kst};

fn s_(v: &Value, k: &str) -> String {
    match &v[k] {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}
fn at(v: &Value) -> String {
    v["at"].as_u64().map(when_kst).unwrap_or_default()
}

pub(crate) fn tab(cfg: &OpCfg, s: &OpSession, tab: &str, o: &mut String) -> String {
    let Some(t) = &cfg.trust else {
        o.push_str("<div class=note>신뢰 목록 서비스가 연결되지 않았어요. 서버에서 TRUST_URL 과 TRUST_OPERATOR_KEY 를 넣고 다시 켜 주세요.</div>");
        return format!("{tab} (연결 안 됨)");
    };
    let q = match t.get("/_burumy/admin/trust/queue") {
        Ok(q) => q,
        Err(_) => {
            o.push_str("<div class=note>신뢰 목록 서비스가 답이 없어요. 서비스가 켜져 있는지, 키가 맞는지 확인해 주세요.</div>");
            return format!("{tab} (답 없음)");
        }
    };
    match tab {
        "abuse" => abuse(s, &q, o),
        "trust" => trust(s, &q, o),
        _ => ids(s, &q, o),
    }
}

fn abuse(s: &OpSession, q: &Value, o: &mut String) -> String {
    let items = q["content"].as_array().cloned().unwrap_or_default();
    let sum = &q["takedowns"];
    o.push_str(&format!(
        "<h2>불법 촬영물 · 협박 신고 {}건</h2><p class=small>앱에서 '불법 촬영물' 또는 '협박받았어요'로 신고된 메시지예요. 서로 다른 가입 3일 넘은 계정 3명이 신고하면 모든 앱에서 바로 가려져요. 여기서: 지금 가리기 · 삭제 확정 · 되돌리기(승인 필요), 그리고 계정 정지·기관 신고·앱스토어 알림을 했다는 기록을 남겨요. 메시지 내용은 여기 오지 않아요.</p>\
<div class=card small>지금까지: 불법 신고 {} · 협박 신고 {} · 자동 감시(해시) {} · 가린 메시지 {} · 삭제 확정 {}</div>",
        items.len(),
        esc(&s_(sum, "reports")),
        esc(&s_(sum, "extortion")),
        esc(&s_(sum, "guard_hash")),
        esc(&s_(sum, "hidden")),
        esc(&s_(sum, "removed"))
    ));
    for c in &items {
        let ev = s_(c, "event");
        let sender = s_(c, "sender");
        let mut tags = Vec::new();
        if c["hash"] == true {
            tags.push("<b style='color:#ff3b30'>알려진 불법 촬영물과 같음</b>".to_string());
        }
        if c["extortion"] == true {
            tags.push("<b style='color:#ff9500'>협박</b>".to_string());
        }
        let state = match s_(c, "state").as_str() {
            "hidden" => "가려짐",
            "removed" => "삭제 확정",
            "restored" => "되돌림",
            _ => "아직 안 가려짐",
        };
        o.push_str(&format!(
            "<div class=card>{} 메시지 {} · 보낸 사람 <b>{}</b> · 신고 {}명 (센 것) · 상태: <b>{state}</b>",
            tags.join(" "),
            esc(&short(&ev)),
            esc(&sender),
            esc(&s_(c, "counted"))
        ));
        let auto = s_(c, "auto");
        if !auto.is_empty() {
            o.push_str(&format!("<div class=small>자동 감시: {}</div>", esc(&auto)));
        }
        for r in c["reports"].as_array().cloned().unwrap_or_default() {
            let why = match s_(&r, "reason").as_str() {
                "illegal" => "불법 촬영물".to_string(),
                "extortion" => "협박".to_string(),
                "hash" => "자동 감시 (해시)".to_string(),
                "spam" => "자동 감시 (스팸)".to_string(),
                x => x.to_string(),
            };
            o.push_str(&format!("<div class=small>· {} · {} · {}</div>", at(&r), esc(&why), esc(&s_(&r, "note"))));
        }
        o.push_str("<div>");
        o.push_str(&btn(s, "abuse", &[("what", "t_content"), ("event", &ev), ("state", "hidden")], "지금 가리기", "red"));
        o.push_str(&btn(s, "abuse", &[("what", "t_content"), ("event", &ev), ("state", "removed")], "삭제 확정", "red"));
        o.push_str(&btn(s, "abuse", &[("what", "t_content"), ("event", &ev), ("state", "restored")], "되돌리기 (승인 필요)", ""));
        for (k, label) in [("banned", "계정 정지함 기록"), ("filed", "기관 신고함 기록"), ("store", "앱스토어 알림 기록")] {
            o.push_str(&btn(s, "abuse", &[("what", "t_step"), ("kind", k), ("event", &ev), ("user", &sender), ("note", "")], label, ""));
        }
        if let Some(first) = c["reports"].as_array().and_then(|a| a.first()) {
            o.push_str(&btn(s, "abuse", &[("what", "t_done"), ("kind", "content"), ("item", &s_(first, "id"))], "처리 끝", "go"));
        }
        o.push_str("</div></div>");
    }
    let rights = q["rights"].as_array().cloned().unwrap_or_default();
    o.push_str(&format!("<h2>권리자 요청 (웹 양식) {}건</h2><p class=small>앱 없이 웹에서 들어온 임시조치 요청이에요 (정보통신망법 제44조의2).</p>", rights.len()));
    for r in &rights {
        o.push_str(&format!(
            "<div class=card><b>#{}</b> {} · {} · 연락처 {}<div class=msg>대상: {}\n{}</div>",
            esc(&s_(r, "id")),
            at(r),
            esc(&s_(r, "who")),
            esc(&s_(r, "contact")),
            esc(&s_(r, "target")),
            esc(&s_(r, "detail"))
        ));
        o.push_str(&btn(s, "abuse", &[("what", "t_done"), ("kind", "rights"), ("item", &s_(r, "id"))], "처리 끝", "go"));
        o.push_str("</div>");
    }
    o.push_str(&format!(
        "<h2>스팸 링크 · 단어</h2><p class=small>공개 그룹·채널 자동 감시가 쓰는 목록이에요. 한 줄에 하나.</p><div class=card><form method=post action=/act style='display:block'>{}<input type=hidden name=back value=abuse><input type=hidden name=what value=t_rules>\
<label for=rl>링크 (도메인)</label><textarea id=rl name=links rows=4 style='width:100%'>{}</textarea><label for=rw>단어</label><textarea id=rw name=words rows=4 style='width:100%'>{}</textarea><div><button class=go>저장</button></div></form></div>",
        hidden(s),
        esc(&s_(q, "spam_links")),
        esc(&s_(q, "spam_words"))
    ));
    format!("불법·협박 ({}건)", items.len())
}

fn trust(s: &OpSession, q: &Value, o: &mut String) -> String {
    let groups = q["reports"].as_array().cloned().unwrap_or_default();
    o.push_str(&format!("<h2>사칭 신고 {}명</h2><p class=small>'이 사람이 나인 척해요' 신고를 대상별로 모았어요. 3명(가입 3일 넘은 서로 다른 계정)이 신고하면 자동으로 '확인 중'이 붙어요. '가짜'는 승인 필요: 이름 옆 빨간 '가짜', 새 1:1 대화 자동 거절.</p>", groups.len()));
    for g in &groups {
        let target = s_(g, "target");
        let flag = match s_(g, "flag").as_str() {
            "fake" => " · <b style='color:#ff3b30'>가짜</b>",
            "checking" => " · <b style='color:#ff9500'>확인 중</b>",
            _ => "",
        };
        o.push_str(&format!(
            "<div class=card>{}<b>{}</b> ({}){flag} · 신고 {}명",
            if g["priority"] == true { "<b style='color:#ff3b30'>배지 주인 본인 신고 · </b>" } else { "" },
            esc(&target),
            esc(&s_(g, "name")),
            esc(&s_(g, "counted"))
        ));
        for r in g["reports"].as_array().cloned().unwrap_or_default() {
            o.push_str(&format!("<div class=small>· {} · 피해자: {} · {}</div>", at(&r), esc(&s_(&r, "victim")), esc(&s_(&r, "note"))));
        }
        o.push_str("<div>");
        o.push_str(&btn(s, "trust", &[("what", "t_flag"), ("user", &target), ("state", "checking")], "확인 중", ""));
        o.push_str(&btn(s, "trust", &[("what", "t_flag"), ("user", &target), ("state", "fake")], "가짜 (승인 필요)", "red"));
        o.push_str(&btn(s, "trust", &[("what", "t_flag"), ("user", &target), ("state", "ok")], "문제없음", "go"));
        for r in g["reports"].as_array().cloned().unwrap_or_default() {
            o.push_str(&btn(s, "trust", &[("what", "t_done"), ("kind", "report"), ("item", &s_(&r, "id"))], &format!("신고 #{} 처리 끝", s_(&r, "id")), ""));
        }
        o.push_str("</div></div>");
    }
    let apps = q["applications"].as_array().cloned().unwrap_or_default();
    o.push_str(&format!("<h2>공식 배지 신청 {}건</h2><p class=small>신청자가 공식 SNS·홈페이지·회사 메일에 확인 코드를 올렸는지 직접 보고 주세요. 배지는 승인 필요.</p>", apps.len()));
    for a in &apps {
        let user = s_(a, "user");
        o.push_str(&format!(
            "<div class=card><b>{}</b> → '{}' ({}) · {}<div class=small>확인 코드 {} · 올린 곳: {}</div>",
            esc(&user),
            esc(&s_(a, "name")),
            esc(&s_(a, "kind")),
            at(a),
            esc(&s_(a, "code")),
            esc(&s_(a, "proof"))
        ));
        o.push_str(&btn(s, "trust", &[("what", "t_badge"), ("user", &user), ("name", &s_(a, "name")), ("kind", &s_(a, "kind")), ("method", "sns")], "배지 주기 (승인 필요)", "go"));
        o.push_str(&btn(s, "trust", &[("what", "t_done"), ("kind", "application"), ("item", &s_(a, "id"))], "거절 · 처리 끝", ""));
        o.push_str("</div>");
    }
    o.push_str("<h2>공식 배지 · 표시된 계정</h2><div class='card scroll'><table><tr><th>계정</th><th>배지 이름</th><th>종류</th><th></th></tr>");
    let empty = serde_json::Map::new();
    for (user, b) in q["badges"].as_object().unwrap_or(&empty) {
        o.push_str(&format!("<tr><td>{}</td><td>{}</td><td class=small>{}</td><td>", esc(user), esc(&s_(b, "name")), esc(&s_(b, "kind"))));
        o.push_str(&btn(s, "trust", &[("what", "t_unbadge"), ("user", user)], "배지 빼기 (승인 필요)", ""));
        o.push_str("</td></tr>");
    }
    for (user, st) in q["flags"].as_object().unwrap_or(&empty) {
        o.push_str(&format!("<tr><td>{}</td><td colspan=2><b>{}</b></td><td>", esc(user), if st == "fake" { "가짜" } else { "확인 중" }));
        o.push_str(&btn(s, "trust", &[("what", "t_flag"), ("user", user), ("state", "ok")], "표시 지우기", ""));
        o.push_str("</td></tr>");
    }
    o.push_str(&format!(
        "</table></div><h2>배지 직접 주기</h2><div class=card><form method=post action=/act style='display:block'>{}<input type=hidden name=back value=trust><input type=hidden name=what value=t_badge>\
<label for=bu>계정 (@아이디:서버)</label><input id=bu name=user required><label for=bn>배지 이름</label><input id=bn name=name required>\
<label for=bk>종류</label><select id=bk name=kind><option value=person>사람</option><option value=brand>회사·브랜드</option><option value=channel>채널</option></select>\
<label for=bm>확인 방법</label><select id=bm name=method><option value=sns>공식 SNS</option><option value=site>홈페이지</option><option value=mail>회사 메일</option><option value=partner>제휴</option></select>\
<label for=bnote>승인 요청 메모</label><input id=bnote name=note><div><button class=go>배지 주기 (승인 필요)</button></div></form></div>",
        hidden(s)
    ));
    format!("사칭·배지 (사칭 {}명, 신청 {}건)", groups.len(), apps.len())
}

fn ids(s: &OpSession, q: &Value, o: &mut String) -> String {
    let reqs = q["claim_requests"].as_array().cloned().unwrap_or_default();
    o.push_str(&format!(
        "<h2>예약 아이디 · 주인 신청 {}건</h2><p class=small>예약된 아이디(유명인·회사·기관 등 약 {}개)는 아무나 가입할 수 없어요. 진짜 주인이 웹 양식으로 신청하면, 연락처·증거를 확인하고 '주인 코드'를 만들어 보내요. 코드는 15분 동안 그 아이디 가입을 한 번 열어 줘요. 코드 만들기는 승인 필요.</p>",
        reqs.len(),
        esc(&s_(q, "reserved_count"))
    ));
    for r in &reqs {
        let name = s_(r, "name");
        o.push_str(&format!(
            "<div class=card><b>{}</b> <span class=small>({} · {})</span> · {}<div class=small>신청: {} · 연락처 {} · 종류 {}</div><div class=msg>{}</div>",
            esc(&name),
            esc(&s_(r, "group")),
            match s_(r, "claim").as_str() {
                "sale" => "판매 가능",
                "system" => "우리 단어 (못 줌)",
                _ => "주인에게만",
            },
            at(r),
            esc(&s_(r, "who")),
            esc(&s_(r, "contact")),
            esc(&s_(r, "kind")),
            esc(&s_(r, "proof"))
        ));
        if s_(r, "claim") != "system" {
            let k = s_(r, "kind");
            let k = if matches!(k.as_str(), "person" | "brand" | "channel") { k } else { "brand".into() };
            o.push_str(&btn(s, "ids", &[("what", "t_claim"), ("name", &name), ("kind", &k), ("note", &s_(r, "contact")), ("item", &s_(r, "id"))], "주인 코드 만들기 (승인 필요)", "go"));
        }
        o.push_str(&btn(s, "ids", &[("what", "t_done"), ("kind", "claim"), ("item", &s_(r, "id"))], "거절 · 처리 끝", ""));
        o.push_str("</div>");
    }
    let claims = q["claims"].as_array().cloned().unwrap_or_default();
    o.push_str("<h2>만든 주인 코드</h2><div class='card scroll'><table><tr><th>아이디</th><th>메모</th><th>만료</th><th>쓴 사람</th><th></th></tr>");
    for c in &claims {
        let used = s_(c, "used_by");
        o.push_str(&format!(
            "<tr><td>{}</td><td class=small>{}</td><td class=small>{}</td><td>{}</td><td>",
            esc(&s_(c, "name")),
            esc(&s_(c, "note")),
            c["expires"].as_u64().map(when_kst).unwrap_or_default(),
            if used.is_empty() { "-".into() } else { esc(&used) }
        ));
        if used.is_empty() {
            o.push_str(&btn(s, "ids", &[("what", "t_unclaim"), ("code", &s_(c, "code"))], "취소", ""));
        }
        o.push_str("</td></tr>");
    }
    o.push_str(&format!(
        "</table></div><h2>예약 아이디 더하기 · 빼기</h2><div class=card><form method=post action=/act style='display:block'>{0}<input type=hidden name=back value=ids><input type=hidden name=what value=t_reserve>\
<label for=rn>더할 아이디</label><input id=rn name=name required autocapitalize=off> <button>더하기</button></form>\
<form method=post action=/act style='display:block;margin-top:10px'>{0}<input type=hidden name=back value=ids><input type=hidden name=what value=t_unreserve>\
<label for=rx>뺄 아이디 (운영자가 더한 것만, 승인 필요)</label><input id=rx name=name required autocapitalize=off> <button class=red>빼기</button></form></div>",
        hidden(s)
    ));
    format!("예약 아이디 (신청 {}건)", reqs.len())
}
