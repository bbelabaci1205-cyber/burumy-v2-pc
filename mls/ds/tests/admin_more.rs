// 운영자 페이지 추가 기능 (Eric 2026-12-04): 날수 정해서 / 미리 예약해서
// 정지, 계정(아이디) 삭제, 공개 채널·그룹 내리기, 이의신청.
mod common;
use std::sync::Arc;

use burumy_ds::ops::{NewOp, Role};
use burumy_ds::oppage::{self, OpCfg, Req, Resp};
use burumy_ds::{Ds, now_secs, totp};
use burumy_mls::{Device, joins::JoinLink};
use burumy_mls_proto::*;
use common::{Local, mem};

fn code(n: &NewOp, now: u64) -> String {
    format!("{:06}", totp::code_at(&n.totp_secret, now / totp::STEP))
}

fn req(ds: &Ds, cfg: &OpCfg, method: &str, path: &str, cookie: &str, body: &str, now: u64) -> Resp {
    oppage::handle(ds, cfg, &Req { method, path, host: Some("127.0.0.1:8096"), cookie: Some(cookie), body: body.as_bytes(), now })
}

struct Op<'a> {
    ds: &'a Ds,
    cfg: &'a OpCfg,
    cookie: String,
    csrf: String,
}

fn login<'a>(ds: &'a Ds, cfg: &'a OpCfg, name: &str, n: &NewOp, now: u64) -> Op<'a> {
    let r = req(ds, cfg, "POST", "/login", "", &format!("name={name}&key={}&code={}", n.key, code(n, now)), now);
    let cookie = r.set_cookie.expect("signed in").split(';').next().unwrap().to_string();
    let page = req(ds, cfg, "GET", "/", &cookie, "", now).body;
    let csrf = page.split("name=t value='").nth(1).unwrap().split('\'').next().unwrap().to_string();
    Op { ds, cfg, cookie, csrf }
}

impl Op<'_> {
    fn get(&self, path: &str) -> String {
        req(self.ds, self.cfg, "GET", path, &self.cookie, "", now_secs()).body
    }
    fn act(&self, body: &str) -> String {
        let r = req(self.ds, self.cfg, "POST", "/act", &self.cookie, &format!("t={}&{body}", self.csrf), now_secs());
        assert_eq!(r.status, 303, "{}", r.body);
        r.location.unwrap().split("m=").nth(1).unwrap_or_default().to_string()
    }
    fn approve_last(&self) -> String {
        let n = self.ds.op_pending().unwrap().last().expect("a request").n;
        self.act(&format!("what=approve&n={n}"))
    }
}

fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[tokio::test]
async fn suspend_days_and_booked() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let _b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let s: &Ds = &server;
    let cfg = OpCfg { report_key: None, trust: None, hosts: vec!["127.0.0.1:8096".into()], demo: false };
    let eric = s.op_admin_add("eric", Role::Owner).unwrap();
    let mina = s.op_admin_add("mina", Role::Helper).unwrap();
    let now = now_secs();
    let e = login(s, &cfg, "eric", &eric, now);
    let m = login(s, &cfg, "mina", &mina, now);

    // Any number of days (typed box wins over the list).
    assert_eq!(m.act("what=suspend&user=bob&days=7&days_custom=3&why=spam"), "ok");
    let (st, until, _) = s.suspension_any("bob").unwrap();
    assert_eq!(st, 0);
    assert!(until.abs_diff(now + 3 * 86400) < 5, "3 days, not 7");
    assert_eq!(m.act("what=suspend&user=bob&days=7&days_custom=45&why=spam"), "asked", "over 30 days = owner");
    assert_eq!(m.act("what=suspend&user=bob&days=7&days_custom=0&why=spam"), "bad", "typed 0 isn't 'forever'");
    assert_eq!(m.act("what=suspend&user=bob&days=7&days_custom=abc&why=spam"), "bad");
    assert_eq!(m.act("what=suspend&user=bob&days=99999&why=spam"), "bad");
    assert_eq!(e.act("what=unsuspend&user=bob"), "ok");

    // Booked ahead (Korean time on the form): not paused until then.
    let later = oppage::when_kst(now + 2 * 86400).replace(' ', "T");
    assert_eq!(m.act(&format!("what=suspend&user=carol&days=5&why=%EC%98%88%EC%95%BD&start={}", enc(&later))), "ok");
    let (st, until, why) = s.suspension_any("carol").unwrap();
    assert!(st.abs_diff(now + 2 * 86400) < 61, "start {st}");
    assert_eq!(until, st + 5 * 86400);
    assert_eq!(why, "예약");
    assert!(s.suspension("carol").is_none(), "booked, not yet");
    assert!(s.suspended_full().unwrap().is_empty());
    let g = c.create_chat().await.unwrap();
    c.add(&g, &["bob"]).await.unwrap();
    let page = e.get("/?tab=accounts");
    assert!(page.contains("carol") && page.contains("예약"), "the booked list shows it");
    // Look up an ID: what the server knows, no chats.
    let facts = e.get("/?tab=accounts&q=carol");
    assert!(facts.contains("carol") && facts.contains("기기"));
    // Start in the past = starts now; more than a year ahead = refused.
    assert_eq!(m.act("what=suspend&user=carol&days=5&why=x&start=2025-01-01T09:00"), "ok");
    assert!(s.suspension("carol").is_some());
    let far = oppage::when_kst(now + 400 * 86400).replace(' ', "T");
    assert_eq!(m.act(&format!("what=suspend&user=carol&days=5&why=x&start={}", enc(&far))), "bad");
    // Un-pausing a booked one works too.
    assert_eq!(m.act(&format!("what=suspend&user=bob&days=2&why=x&start={}", enc(&later))), "ok");
    assert_eq!(e.act("what=unsuspend&user=bob"), "ok");
    assert!(s.suspension_any("bob").is_none());

    assert_eq!(oppage::kst_to_secs("2026-12-04T02:16"), Some(1_796_318_160));
    assert_eq!(oppage::kst_to_secs("2026-13-04T02:16"), None);
    assert_eq!(oppage::kst_to_secs("nonsense"), None);
}

#[tokio::test]
async fn delete_account_and_take_down() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bobby", "phone", ds.clone(), mem()).await.unwrap();
    let _z = Device::create("zed99", "phone", ds.clone(), mem()).await.unwrap();
    let s: &Ds = &server;
    let cfg = OpCfg { report_key: None, trust: None, hosts: vec!["127.0.0.1:8096".into()], demo: false };
    let eric = s.op_admin_add("eric", Role::Owner).unwrap();
    let jiho = s.op_admin_add("jiho", Role::Owner).unwrap();
    let mina = s.op_admin_add("mina", Role::Helper).unwrap();
    let now = now_secs();
    let e = login(s, &cfg, "eric", &eric, now);
    let j = login(s, &cfg, "jiho", &jiho, now);
    let m = login(s, &cfg, "mina", &mina, now);

    // Account delete: always two people; a helper only asks.
    assert_eq!(m.act("what=delete_account&user=bobby&why="), "why");
    assert_eq!(e.act("what=delete_account&user=nobody&why=x"), "no_user");
    assert_eq!(m.act("what=delete_account&user=bobby&why=%EC%82%AC%EA%B8%B0"), "asked");
    assert_eq!(m.approve_last(), "owner_only");
    assert!(e.get("/?tab=requests").contains("계정 bobby 삭제"));
    assert_eq!(e.approve_last(), "approved");
    assert!(s.uik_of("bobby").is_none());
    assert!(!a.user_exists("bobby").await.unwrap());
    assert!(b.sync().await.is_err(), "the old phone is out");
    // The ID is held a year: nobody can take it.
    assert!(Device::create("bobby", "phone", ds.clone(), mem()).await.is_err());
    assert!(s.op_user_facts("bobby").held_until > now + 300 * 86400);
    // For good: held forever, and look-alikes too.
    assert_eq!(e.act("what=delete_account&user=zed99&why=x&forever=1"), "asked");
    assert_eq!(j.approve_last(), "approved");
    assert!(s.id_banned_for_good("zed99"));
    assert!(Device::create("zed99", "phone", ds.clone(), mem()).await.is_err());
    assert!(e.get("/?tab=accounts&q=zed99").contains("영구"));

    // A public channel: listed, searchable; taken down = gone + name blocked.
    let ch = a.create_chat().await.unwrap();
    let info = AddrInfo { name: "코인 리딩방".into(), about: "<b>수익 보장</b>".into(), members: 1, channel: true, ..Default::default() };
    a.set_join_link(&ch, "coin_room", &JoinLink::default(), Some(info.clone())).await.unwrap();
    let page = e.get("/?tab=addrs&q=%EB%A6%AC%EB%94%A9");
    assert!(page.contains("coin_room") && page.contains("&lt;b&gt;수익") && !page.contains("<b>수익"));
    assert_eq!(m.act("what=takedown&name=coin_room&days=7&why=%EC%82%AC%EA%B8%B0"), "ok", "7 days: a helper can");
    assert!(a.search_addresses("리딩", 10).await.unwrap().is_empty());
    assert!(a.peek_address("coin_room").await.ok().flatten().is_none());
    // Same name again, or the same chat under a new name: refused.
    assert!(a.set_join_link(&ch, "coin_room", &JoinLink::default(), Some(info.clone())).await.is_err());
    assert!(a.set_join_link(&ch, "coin_room2", &JoinLink::default(), Some(info.clone())).await.is_err());
    assert!(e.get("/?tab=addrs").contains("coin_room"), "on the blocked list");
    assert_eq!(e.act("what=takedown&name=coin_room&days=0&why=x"), "gone", "already down");
    // A group, for good: needs the other owner.
    let gr = a.create_chat().await.unwrap();
    a.set_join_link(&gr, "bad_group", &JoinLink::default(), Some(AddrInfo { name: "g".into(), ..Default::default() })).await.unwrap();
    assert_eq!(e.act("what=takedown&name=bad_group&days=0&why=x"), "asked");
    assert_eq!(j.approve_last(), "approved");
    assert!(a.peek_address("bad_group").await.ok().flatten().is_none());
    // Unban = two people; then the name can be used again.
    assert_eq!(e.act("what=addr_unban&name=coin_room"), "asked");
    assert_eq!(j.approve_last(), "approved");
    a.set_join_link(&ch, "coin_room", &JoinLink::default(), Some(info)).await.unwrap();
    // A different, untouched chat keeps working.
    let ok = a.create_chat().await.unwrap();
    a.set_join_link(&ok, "cats_club", &JoinLink::default(), None).await.unwrap();

    let log = s.op_log_full(50).unwrap();
    assert!(log.iter().any(|(_, who, what, t)| who.contains("eric") && what == "account delete" && t.contains("bobby")));
    assert!(log.iter().any(|(_, who, what, _)| who == "mina" && what == "address takedown"));
}

#[tokio::test]
async fn appeals() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let d = Device::create("dave", "phone", ds.clone(), mem()).await.unwrap();
    let s: &Ds = &server;
    let cfg = OpCfg { report_key: None, trust: None, hosts: vec!["127.0.0.1:8096".into()], demo: false };
    let eric = s.op_admin_add("eric", Role::Owner).unwrap();
    let jiho = s.op_admin_add("jiho", Role::Owner).unwrap();
    let mina = s.op_admin_add("mina", Role::Helper).unwrap();
    let now = now_secs();
    let e = login(s, &cfg, "eric", &eric, now);
    let j = login(s, &cfg, "jiho", &jiho, now);
    let m = login(s, &cfg, "mina", &mina, now);

    // Not paused: nothing to appeal.
    let st = b.standing().await.unwrap();
    assert!(!st.paused);
    assert!(b.appeal("이건 오해예요, 확인 부탁드려요").await.is_err());

    // Paused: the phone sees why and until when, and can appeal once.
    assert_eq!(m.act("what=suspend&user=bob&days=30&why=%EC%8A%A4%ED%8C%B8+%EC%8B%A0%EA%B3%A0"), "ok");
    let st = b.standing().await.unwrap();
    assert!(st.paused && st.why == "스팸 신고" && st.until > now);
    assert!(b.appeal("짧아요").await.is_err(), "10+ characters");
    assert!(b.appeal(&"가".repeat(1001)).await.is_err());
    let st = b.appeal("친구에게 링크를 보낸 거예요. <script>").await.unwrap();
    assert_eq!(st.appeal, "open");
    assert!(b.appeal("한 번 더 보내 볼게요 제발요").await.is_err(), "one open appeal at a time");
    // Someone else can't appeal for bob (signed by bob's key).
    assert!(c.appeal("bob 대신 이의신청할게요 ㅎㅎ").await.is_err());

    let page = m.get("/?tab=appeals");
    assert!(page.contains("bob") && page.contains("친구에게 링크") && page.contains("&lt;script&gt;") && !page.contains("<script>"));
    // Reject needs an answer; then 7 days before asking again.
    assert_eq!(m.act("what=appeal_reject&user=bob&answer="), "answer");
    assert_eq!(m.act("what=appeal_reject&user=bob&answer=%EC%A6%9D%EA%B1%B0%EA%B0%80+%EB%B6%84%EB%AA%85%ED%95%B4%EC%9A%94"), "ok");
    let st = b.standing().await.unwrap();
    assert_eq!((st.appeal.as_str(), st.answer.as_str()), ("rejected", "증거가 분명해요"));
    assert!(st.appeal_after > now + 6 * 86400);
    assert!(b.appeal("다시 한 번 봐 주세요 부탁드려요").await.is_err());
    assert_eq!(m.act("what=appeal_reject&user=bob&answer=x"), "gone", "already answered");

    // Shorten: carol's 30 days -> 3.
    assert_eq!(m.act("what=suspend&user=carol&days=30&why=x"), "ok");
    c.appeal("처음이라서 몰랐어요 죄송합니다").await.unwrap();
    assert_eq!(m.act("what=appeal_shorten&user=carol&days=3&answer=%EC%B2%98%EC%9D%8C%EC%9D%B4%EB%8B%88%EA%B9%8C%EC%9A%94"), "ok");
    let (until, why) = s.suspension("carol").unwrap();
    assert!(until.abs_diff(now + 3 * 86400) < 5 && why == "x");
    assert_eq!(c.standing().await.unwrap().appeal, "shortened");

    // Accept a forever pause: two owners.
    assert_eq!(e.act("what=suspend&user=dave&days=0&why=x"), "asked");
    assert_eq!(j.approve_last(), "approved");
    d.appeal("계정을 도용당했어요, 지금은 되찾았어요").await.unwrap();
    assert_eq!(m.act("what=appeal_accept&user=dave&answer=ok"), "asked");
    assert_eq!(e.approve_last(), "approved");
    assert!(s.suspension("dave").is_none());
    let st = d.standing().await.unwrap();
    assert!(!st.paused && st.appeal == "accepted");
    assert!(s.op_log_full(50).unwrap().iter().any(|(_, _, what, t)| what == "appeal" && t == "dave -> accepted"));
}

#[tokio::test]
async fn stats_settings_notice_legal() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let _b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let s: &Ds = &server;
    let cfg = OpCfg { report_key: None, trust: None, hosts: vec!["127.0.0.1:8096".into()], demo: false };
    let eric = s.op_admin_add("eric", Role::Owner).unwrap();
    let jiho = s.op_admin_add("jiho", Role::Owner).unwrap();
    let mina = s.op_admin_add("mina", Role::Helper).unwrap();
    let now = now_secs();
    let e = login(s, &cfg, "eric", &eric, now);
    let j = login(s, &cfg, "jiho", &jiho, now);
    let m = login(s, &cfg, "mina", &mina, now);

    // Numbers only.
    let page = e.get("/?tab=stats");
    assert!(page.contains("가입한 아이디") && page.contains("<b>1</b>"));
    assert!(!page.contains("bob"), "no IDs on the numbers page");

    // Settings: owner at once, helper asks; nonsense refused.
    assert_eq!(e.act("what=set&k=signups_per_hour&v=40"), "ok");
    assert_eq!(s.setting("signups_per_hour").as_deref(), Some("40"));
    assert!(e.get("/?tab=settings").contains("value='40'"));
    assert_eq!(m.act("what=set&k=signups_open&v=off"), "asked");
    assert_eq!(e.approve_last(), "approved");
    assert_eq!(s.setting("signups_open").as_deref(), Some("off"));
    assert_eq!(e.act("what=set&k=signups_per_hour&v=-1"), "bad");
    assert_eq!(e.act("what=set&k=media_limit&v=1"), "bad", "only the listed settings");

    // A notice: every app reads it; empty = down.
    assert_eq!(e.act("what=notice&text=%EC%98%A4%EB%8A%98+%EB%B0%A4+2%EC%8B%9C+%EC%A0%90%EA%B2%80+%3Cb%3E&kind=maint&days=1"), "ok");
    let n = s.notice_now();
    assert_eq!((n.text.as_str(), n.kind.as_str()), ("오늘 밤 2시 점검 <b>", "maint"));
    assert!(n.until > now + 86000);
    assert!(e.get("/?tab=settings").contains("점검 &lt;b&gt;"));
    let app = burumy_ds::http::router(server.clone());
    use tower::ServiceExt;
    let res = app
        .oneshot(axum::http::Request::builder().uri("/v0/notice").body(axum::body::Body::empty()).unwrap())
        .await
        .unwrap();
    let body = axum::body::to_bytes(res.into_body(), 10_000).await.unwrap();
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["kind"], "maint");
    assert_eq!(e.act("what=notice&text=&kind=info&days=0"), "ok");
    assert!(s.notice_now().text.is_empty());
    assert_eq!(m.act("what=notice&text=hi&kind=info&days=1"), "asked", "helpers ask");
    assert_eq!(e.act("what=notice&text=x&kind=evil&days=1"), "bad");

    // Legal requests: written down; handing data over = two owners.
    assert_eq!(e.act("what=legal_add&agency=&asked=x&basis=y"), "bad");
    assert_eq!(
        e.act("what=legal_add&agency=%EC%84%9C%EC%9A%B8%EA%B2%BD%EC%B0%B0%EC%84%9C&case_ref=2027-1&asked=bob+%EA%B0%80%EC%9E%85%EC%9D%BC&basis=%EC%98%81%EC%9E%A5"),
        "ok"
    );
    let r = s.legal_list();
    assert_eq!((r.len(), r[0].state.as_str(), r[0].who.as_str()), (1, "open", "eric"));
    assert!(e.get("/?tab=legal").contains("서울경찰서"));
    let n = r[0].n;
    assert_eq!(e.act(&format!("what=legal_close&n={n}&state=given&note=")), "note");
    assert_eq!(e.act(&format!("what=legal_close&n={n}&state=given&note=%EC%95%84%EC%9D%B4%EB%94%94+%EC%9E%88%EC%9D%8C")), "asked");
    assert_eq!(e.approve_last(), "own");
    assert_eq!(j.approve_last(), "approved");
    assert_eq!(s.legal_list()[0].state, "given");
    assert_eq!(e.act(&format!("what=legal_close&n={n}&state=refused&note=x")), "gone");
    let st = e.get("/?tab=stats");
    assert!(st.contains("법적 요청 (올해)"));
    let log = s.op_log_full(50).unwrap();
    assert!(log.iter().any(|(_, w, what, t)| w.contains("jiho") && what == "legal answer" && t.contains("given")));
    assert!(log.iter().any(|(_, _, what, t)| what == "setting" && t.starts_with("signups_open")));
}
