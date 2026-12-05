// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Admin page tabs (2026-12-04, Eric: "채널 삭제, 아이디 삭제, 정지(날수
//! 설정/예약), 그룹 삭제"): 계정 (look up an ID: only what the server keeps;
//! pause for any number of days, now or booked ahead; delete), 채널·그룹
//! (public addresses: take down, blocked names), 이의신청 (appeals).
use crate::Ds;
use crate::ops::OpSession;
use crate::oppage::{btn, esc, hidden, when_kst};

fn days_select(name: &str) -> String {
    format!(
        "<select id={name} name=days><option value=1>1일</option><option value=3>3일</option><option value=7 selected>7일</option><option value=14>14일</option><option value=30>30일</option>\
<option value=90>90일 (승인 필요)</option><option value=365>1년 (승인 필요)</option><option value=0>영구 (승인 필요)</option></select>"
    )
}

pub(crate) fn tab_accounts(ds: &Ds, s: &OpSession, q: &str, o: &mut String) -> String {
    let q = q.trim();
    o.push_str(&format!(
        "<h2>아이디 찾아보기</h2><div class=card><form method=get action=/ style='display:block'><input type=hidden name=tab value=accounts><input name=q value='{}' placeholder='아이디' autocapitalize=off aria-label=아이디> <button>찾기</button></form>\
<p class=small>서버가 아는 것만 보여요: 있는지, 연결된 기기 수, 프로필 바꾼 날, 정지·이의신청 상태. 대화·연락처·누구와 이야기하는지는 서버에 없어요.</p>",
        esc(q)
    ));
    let mut seen = "계정".to_string();
    if !q.is_empty() {
        seen = format!("계정 찾아봄: {q}");
        let f = ds.op_user_facts(q);
        if !f.exists {
            let held = if f.banned_for_good {
                "아이디 영구 금지".to_string()
            } else if f.held_until > crate::now_secs() {
                format!("지운 계정 · {}까지 아무도 못 씀", when_kst(f.held_until))
            } else {
                "없는 아이디".to_string()
            };
            o.push_str(&format!("<div class=row><b>{}</b> · {held}</div>", esc(q)));
        } else {
            let pause = match &f.pause {
                Some((st, u, w)) if *st > crate::now_secs() => format!("<b>정지 예약</b> {} 부터 {} · {}", when_kst(*st), if *u == 0 { "영구".into() } else { format!("{}까지", when_kst(*u)) }, esc(w)),
                Some((_, 0, w)) => format!("<b>영구 정지 중</b> · {}", esc(w)),
                Some((_, u, w)) => format!("<b>{}까지 정지 중</b> · {}", when_kst(*u), esc(w)),
                None => "정지 아님".into(),
            };
            o.push_str(&format!(
                "<div class=row><b>{}</b><div class=small>기기 {}대 · 프로필 바꾼 날 {} · {}{}{} · {pause}{}</div></div>",
                esc(q),
                f.devices,
                if f.profile_day == 0 { "-".into() } else { when_kst(f.profile_day)[..10].to_string() },
                if f.hidden_id { "아이디 검색 숨김 · " } else { "" },
                if f.closing_at > 0 { format!("조용한 탈퇴 예약 {} · ", &when_kst(f.closing_at)[..10]) } else { String::new() },
                "",
                if f.appeal.is_empty() { String::new() } else { format!(" · 이의신청: {}", esc(&f.appeal)) }
            ));
            if f.pause.is_some() {
                o.push_str(&btn(s, "accounts", &[("what", "unsuspend"), ("user", q)], "정지 풀기 / 예약 취소", ""));
            }
        }
    }
    o.push_str("</div>");
    o.push_str(&format!(
        "<h2>정지하기</h2><div class=card><form method=post action=/act style='display:block'>{}<input type=hidden name=back value=accounts><input type=hidden name=what value=suspend>\
<label for=su>아이디</label><input id=su name=user required autocapitalize=off value='{}'>\
<label for=sd>기간</label>{} <span class=small>또는 직접</span> <input name=days_custom inputmode=numeric size=5 placeholder='일 수' aria-label='직접 입력 일 수'> <span class=small>일 (1~3650, 30일 넘으면 승인 필요)</span>\
<label for=st>시작 (비우면 지금, 한국 시간)</label><input id=st type=datetime-local name=start>\
<label for=sw>이유 (정지된 사람에게 보여요)</label><input id=sw name=why required size=40 maxlength=300>\
<label for=sn>승인 요청 메모 (선택)</label><input id=sn name=note size=40 maxlength=300>\
<div><button class=red>정지</button></div></form></div>",
        hidden(s),
        esc(q),
        days_select("sd")
    ));
    let all = ds.suspended_all().unwrap_or_default();
    let now = crate::now_secs();
    o.push_str(&format!("<h2>정지된 계정 · 예약 {}개</h2><p class=small>정지되면: 새로 찾거나 초대할 수 없고, 새 폰 로그인·프로필 바꾸기·초대가 막혀요. 이미 있는 대화는 끝까지 암호화라 우리가 손댈 수 없어요.</p><div class=card>", all.len()));
    if all.is_empty() {
        o.push_str("<span class=small>없어요.</span>");
    }
    for (u, st, until, why) in &all {
        let till = if *until == 0 { "영구".to_string() } else { format!("{}까지", when_kst(*until)) };
        let booked = if *st > now { format!("<b>예약</b> {} 부터 · ", when_kst(*st)) } else { String::new() };
        let label = if *until == 0 && *st <= now { "풀기 (승인 필요)" } else if *st > now { "예약 취소" } else { "풀기" };
        o.push_str(&format!("<div class=row><b>{}</b> <span class=small>{booked}{till} · 이유: {}</span><br>", esc(u), esc(why)));
        o.push_str(&btn(s, "accounts", &[("what", "unsuspend"), ("user", u)], label, ""));
        o.push_str("</div>");
    }
    o.push_str(&format!(
        "</div><h2>계정 삭제</h2><div class=card><p class=small>서버에 있는 그 아이디의 모든 것(기기 연결, 프로필, 로그인 사본, 받을 메시지 함)이 지워져요. 다른 사람 폰에 있는 대화는 그 사람 것이라 남아요. 아이디는 1년 동안 아무도 못 쓰고, '영구 금지'를 고르면 다시는 못 써요. 항상 다른 주인 관리자 승인이 필요해요.</p>\
<form method=post action=/act style='display:block'>{}<input type=hidden name=back value=accounts><input type=hidden name=what value=delete_account>\
<label for=du>아이디</label><input id=du name=user required autocapitalize=off>\
<label><input type=checkbox name=forever value=1> 아이디 영구 금지</label>\
<label for=dw>이유</label><input id=dw name=why required size=40 maxlength=300><label for=dn>승인 요청 메모 (선택)</label><input id=dn name=note size=40>\
<div><button class=red>계정 삭제 (승인 필요)</button></div></form></div>",
        hidden(s)
    ));
    seen
}

pub(crate) fn tab_addrs(ds: &Ds, s: &OpSession, q: &str, o: &mut String) -> String {
    let q = q.trim();
    o.push_str(&format!(
        "<h2>공개 채널 · 공개 그룹</h2><p class=small>서버는 공개 주소가 있는 채널·그룹만 알아요 (이름, 소개, 인원 수). <b>내리기</b>를 하면: 주소·검색·웹 페이지가 없어지고 새로 아무도 찾거나 들어올 수 없어요. 그 이름과 주소 열쇠도 막혀서 같은 주인이 다시 못 만들어요. 이미 들어와 있는 사람들의 대화는 끝까지 암호화라 지울 수 없어요 (텔레그램 비밀 대화·시그널과 같아요). 운영자에게는 그 사람들을 정지하고 신고된 메시지를 가리는 방법이 있어요. 비공개 그룹은 서버가 있는지조차 몰라요 (설계).</p>\
<div class=card><form method=get action=/ style='display:block'><input type=hidden name=tab value=addrs><input name=q value='{}' placeholder='주소·이름·소개 검색' aria-label=검색> <button>찾기</button></form></div>",
        esc(q)
    ));
    let list = ds.op_addrs(q, 100).unwrap_or_default();
    // One card per address (fits a phone; a table squeezed the names).
    for a in &list {
        o.push_str(&format!(
            "<div class=card><b>{}</b> <span class=small>{} · {}명</span><div>{}</div><div class=small>{}</div>\
<form method=post action=/act style='display:block'>{}<input type=hidden name=back value=addrs><input type=hidden name=what value=takedown><input type=hidden name=name value='{}'>\
<select name=days aria-label='이름 막는 기간'><option value=7>7일 막기</option><option value=30 selected>30일 막기</option><option value=365>1년 막기 (승인)</option><option value=0>영구 (승인)</option></select> \
<input name=why placeholder='이유' required size=14 aria-label=이유> <button class=red>내리기</button></form></div>",
            esc(&a.name),
            if a.channel { "채널" } else { "그룹" },
            a.members,
            esc(&a.title),
            esc(&a.about.chars().take(80).collect::<String>()),
            hidden(s),
            esc(&a.name)
        ));
    }
    if list.is_empty() {
        o.push_str("<div class=card><span class=small>없어요.</span></div>");
    }
    o.push_str("<h2>내린 주소 (막힌 이름)</h2><div class=card>");
    let banned = ds.op_addr_banned().unwrap_or_default();
    if banned.is_empty() {
        o.push_str("<span class=small>없어요.</span>");
    }
    for (name, until, why, at, who) in &banned {
        o.push_str(&format!(
            "<div class=row><b>{}</b> <span class=small>{} · {} · {} · {}</span><br>",
            esc(name),
            when_kst(*at),
            if *until == 0 { "영구".into() } else { format!("{}까지 막음", when_kst(*until)) },
            esc(why),
            esc(who)
        ));
        o.push_str(&btn(s, "addrs", &[("what", "addr_unban"), ("name", name)], "다시 쓸 수 있게 (승인 필요)", ""));
        o.push_str("</div>");
    }
    o.push_str("</div>");
    if q.is_empty() { format!("채널·그룹 ({}개)", list.len()) } else { format!("채널·그룹 검색: {q}") }
}

pub(crate) fn tab_appeals(ds: &Ds, s: &OpSession, o: &mut String) -> String {
    let list = ds.appeals().unwrap_or_default();
    let open = list.iter().filter(|a| a.state == "open").count();
    o.push_str(&format!(
        "<h2>이의신청 {open}건</h2><p class=small>정지된 사람이 앱에서 정지 이유를 보고 '다시 봐 주세요'를 보낸 거예요 (한 번에 하나, 거절되면 7일 뒤 다시). 받아들이면 정지가 풀리고, 줄이면 남은 기간이 바뀌고, 거절하면 이유가 그 사람에게 보여요. 결정은 90일 뒤 지워져요.</p>"
    ));
    for a in &list {
        let pause = ds.suspension(&a.user);
        o.push_str(&format!(
            "<div class=card><b>{}</b> <span class=small>{} · {}</span><div class=small>정지: {}</div><div class=msg>{}</div>",
            esc(&a.user),
            when_kst(a.at),
            match a.state.as_str() {
                "open" => "<b>기다리는 중</b>".to_string(),
                "accepted" => format!("받아들임 ({})", esc(&a.who)),
                "shortened" => format!("줄임 ({})", esc(&a.who)),
                _ => format!("거절 ({})", esc(&a.who)),
            },
            match &pause {
                Some((0, w)) => format!("영구 · {}", esc(w)),
                Some((u, w)) => format!("{}까지 · {}", when_kst(*u), esc(w)),
                None => "지금은 정지 아님".into(),
            },
            esc(&a.text)
        ));
        if a.state == "open" {
            o.push_str(&format!(
                "<form method=post action=/act style='display:block'>{0}<input type=hidden name=back value=appeals><input type=hidden name=user value='{1}'>\
<label>신청한 사람에게 보일 답</label><input name=answer size=40 maxlength=500 aria-label='답'>\
<div><button name=what value=appeal_accept class=go>받아들이기 (정지 풀기)</button>\
<button name=what value=appeal_reject class=red>거절</button> \
<input name=days inputmode=numeric size=4 placeholder='일' aria-label='줄일 일 수'><button name=what value=appeal_shorten>일로 줄이기</button></div></form>",
                hidden(s),
                esc(&a.user)
            ));
        } else if !a.answer.is_empty() {
            o.push_str(&format!("<div class=small>답: {}</div>", esc(&a.answer)));
        }
        o.push_str("</div>");
    }
    if list.is_empty() {
        o.push_str("<div class=card><span class=small>없어요.</span></div>");
    }
    format!("이의신청 ({open}건 기다림)")
}
