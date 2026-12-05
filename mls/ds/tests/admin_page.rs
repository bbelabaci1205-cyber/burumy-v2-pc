// 운영자 관리 페이지 (new engine): sealed reports opened for the operator,
// pause / un-pause an account, 처리 끝, hide for everyone, and a log.
// Sign-in = name + key + phone code; big actions need a second owner;
// every look and action is written down with who did it (2026-12-04).
mod common;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use burumy_ds::ops::{LoginErr, NewOp, Role};
use burumy_ds::oppage::{self, OpCfg, Req, Resp};
use burumy_ds::{Ds, admin, now_secs, opkey::OpKey, totp};
use burumy_mls::Device;
use common::{Local, mem};
use tower::ServiceExt;

fn code(n: &NewOp, now: u64) -> String {
    format!("{:06}", totp::code_at(&n.totp_secret, now / totp::STEP))
}

struct Op<'a> {
    ds: &'a Ds,
    cfg: &'a OpCfg,
    cookie: String,
    csrf: String,
}

fn req(ds: &Ds, cfg: &OpCfg, method: &str, path: &str, cookie: &str, body: &str, now: u64) -> Resp {
    oppage::handle(ds, cfg, &Req { method, path, host: Some("127.0.0.1:8096"), cookie: Some(cookie), body: body.as_bytes(), now })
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
    /// Does it; returns the message code the page shows next.
    fn act(&self, body: &str) -> String {
        let r = req(self.ds, self.cfg, "POST", "/act", &self.cookie, &format!("t={}&{body}", self.csrf), now_secs());
        assert_eq!(r.status, 303, "{}", r.body);
        r.location.unwrap().split("m=").nth(1).unwrap_or_default().to_string()
    }
}

#[tokio::test]
async fn operator_page() {
    let (_, key) = OpKey::generate();
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    b.sync().await.unwrap();
    let id = b.send(&chat, "text", "<script>alert(1)</script> 코인 리딩방".as_bytes()).await.unwrap();
    a.sync().await.unwrap();
    a.report(&chat, &id, "스팸이에요 <b>", &key.public).await.unwrap();

    let cfg = OpCfg { report_key: Some(key), trust: None, hosts: vec!["127.0.0.1:8096".into()], demo: false };
    let s: &Ds = &server;
    let now = now_secs();

    // Nobody yet: the page says how to make the first one.
    assert!(req(s, &cfg, "GET", "/", "", "", now).body.contains("admin-add"));
    let eric = s.op_admin_add("eric", Role::Owner).unwrap();
    let mina = s.op_admin_add("mina", Role::Helper).unwrap();
    assert!(s.op_admin_add("eric", Role::Owner).is_err(), "name taken");
    assert!(s.op_admin_add("Bad Name", Role::Owner).is_err());
    assert_eq!(eric.key.len(), 39, "32 letters in groups of four");
    assert!(eric.link.starts_with("otpauth://totp/Burumy%20admin:eric?secret="));

    // Locked without signing in.
    let page = req(s, &cfg, "GET", "/", "", "", now).body;
    assert!(page.contains("6자리") && !page.contains("리딩방"));
    assert_eq!(req(s, &cfg, "POST", "/act", "", "what=suspend&user=bob&days=7&why=x", now).status, 403);
    // Wrong host (DNS tricks from a web page elsewhere).
    let r = oppage::handle(s, &cfg, &Req { method: "GET", path: "/", host: Some("evil.example:8096"), cookie: None, body: b"", now });
    assert_eq!(r.status, 421);

    // Wrong key, wrong code, right both.
    assert_eq!(s.op_login("eric", "AAAA-BBBB", &code(&eric, now), now), Err(LoginErr::Wrong));
    assert_eq!(s.op_login("eric", &eric.key, "000000", now), Err(LoginErr::Wrong));
    assert_eq!(s.op_login("eric", &eric.key, &code(&mina, now), now), Err(LoginErr::Wrong), "someone else's code");
    let t = s.op_login("eric", &eric.key, &code(&eric, now), now).unwrap();
    // The same code can't be used twice (someone looking over a shoulder).
    assert_eq!(s.op_login("eric", &eric.key, &code(&eric, now), now), Err(LoginErr::Wrong));
    // Session: idle 30 minutes or 12 hours = signed out.
    assert!(s.op_session(&t, now + 29 * 60).is_some());
    assert!(s.op_session(&t, now + 29 * 60 + 31 * 60).is_none());

    // 5 wrong for a name -> 15 minutes locked, even with the right code.
    for _ in 0..5 {
        let _ = s.op_login("mina", "nope", "123456", now);
    }
    assert!(matches!(s.op_login("mina", &mina.key, &code(&mina, now + 60), now + 60), Err(LoginErr::Locked(_))));
    let later = now + 16 * 60;
    assert!(s.op_login("mina", &mina.key, &code(&mina, later), later).is_ok());
    // Unknown names lock the same way (no telling which names exist).
    for _ in 0..5 {
        let _ = s.op_login("ghost", "nope", "123456", later);
    }
    assert!(matches!(s.op_login("ghost", "nope", "123456", later), Err(LoginErr::Locked(_))));

    let e = login(s, &cfg, "eric", &eric, now + 60);
    let m = login(s, &cfg, "mina", &mina, later + 60);

    // The report, opened and checked; words escaped; the look written down.
    let page = e.get("/");
    assert!(page.contains("신고 1건"));
    assert!(page.contains("리딩방") && page.contains("&lt;script&gt;") && !page.contains("<script>"));
    assert!(page.contains("✓ 서명 확인") && page.contains("<b>bob</b>"));
    assert!(page.contains("스팸이에요 &lt;b&gt;"));
    assert!(s.op_views(5).unwrap().iter().any(|(_, who, what)| who == "eric" && what.starts_with("신고 #")));

    // A form from another site (no page token) does nothing.
    let r = req(s, &cfg, "POST", "/act", &e.cookie, "what=suspend&user=bob&days=7&why=x", now_secs());
    assert_eq!(r.status, 403);
    assert!(s.suspended().unwrap().is_empty());

    // A reason is required.
    assert_eq!(m.act("what=suspend&user=bob&days=7&why="), "why");
    // Helper: 7 days at once.
    assert_eq!(m.act("what=suspend&user=bob&days=7&why=%EC%8B%A0%EA%B3%A0+%231"), "ok");
    assert_eq!(s.suspension("bob").unwrap().1, "신고 #1");
    let g = c.create_chat().await.unwrap();
    assert!(c.add(&g, &["bob"]).await.is_err());
    assert!(!c.user_exists("bob").await.unwrap());
    let bg = b.create_chat().await.unwrap();
    assert!(b.add(&bg, &["carol"]).await.is_err(), "no invites while paused");
    b.send(&chat, "text", b"still here").await.unwrap();

    // Helper: forever = a request; a helper can't approve.
    assert_eq!(m.act("what=suspend&user=bob&days=0&why=repeat"), "asked");
    assert_eq!(m.act("what=suspend&user=bob&days=0&why=repeat"), "asked", "same request = one request");
    let p = s.op_pending().unwrap();
    assert_eq!(p.len(), 1);
    assert_eq!(m.act(&format!("what=approve&n={}", p[0].n)), "owner_only");
    assert!(e.get("/?tab=requests").contains("bob 영구 정지"));
    assert_eq!(e.act(&format!("what=approve&n={}", p[0].n)), "approved");
    assert_eq!(s.suspension("bob").unwrap().0, 0);

    // Second owner: now big things need the other owner.
    let kim = s.op_admin_add("kim", Role::Owner).unwrap();
    let k = login(s, &cfg, "kim", &kim, now_secs());
    assert_eq!(e.act("what=unsuspend&user=bob"), "asked", "forever -> needs the other owner");
    let n = s.op_pending().unwrap()[0].n;
    assert_eq!(e.act(&format!("what=approve&n={n}")), "own");
    assert_eq!(k.act(&format!("what=approve&n={n}")), "approved");
    assert!(s.suspension("bob").is_none());
    c.add(&g, &["bob"]).await.unwrap();
    // Approving something that no longer makes sense drops it.
    assert_eq!(e.act("what=suspend&user=carol&days=0&why=x"), "asked");
    assert_eq!(e.act("what=suspend&user=carol&days=7&why=x"), "ok");
    assert_eq!(e.act("what=unsuspend&user=carol"), "ok", "7 days: no approval needed");
    let n = s.op_pending().unwrap()[0].n;
    assert_eq!(e.act(&format!("what=cancel&n={n}")), "cancelled");

    // Owners: can't switch off the last owner; switching off ends sessions.
    assert_eq!(e.act("what=admin_off&name=kim"), "asked");
    let n = s.op_pending().unwrap()[0].n;
    assert_eq!(k.act(&format!("what=reject&n={n}")), "rejected");
    assert_eq!(m.act("what=admin_off&name=kim"), "asked", "helpers only ask");
    let n = s.op_pending().unwrap()[0].n;
    assert_eq!(e.act(&format!("what=approve&n={n}")), "approved");
    assert!(k.get("/").contains("관리자 이름"), "kim signed out");
    assert_eq!(e.act("what=admin_off&name=eric"), "last_owner");
    assert_eq!(e.act("what=admin_role&name=eric&role=helper"), "last_owner");
    // Helper can't turn the page into owner powers by sending fields.
    assert_eq!(m.act("what=admin_role&name=mina&role=owner"), "asked");

    // Hide for everyone (the public list carries only the id).
    let ev = format!("${id}");
    assert_eq!(m.act(&format!("what=hide&n=1&event={}&room=x&sender=bob", urlenc(&ev))), "ok");
    assert_eq!(s.hidden_events().unwrap(), vec![ev.clone()]);
    assert_eq!(m.act(&format!("what=unhide&event={}", urlenc(&ev))), "asked", "undo hide = owner");

    // Dealt with, and everything is in the log with who did it.
    let n = s.reports().unwrap()[0].0;
    assert_eq!(m.act(&format!("what=done&n={n}")), "ok");
    assert!(s.reports().unwrap().is_empty());
    let log = s.op_log_full(50).unwrap();
    assert!(log.iter().any(|(_, who, what, _)| who == "mina" && what == "report done"));
    assert!(log.iter().any(|(_, who, what, t)| who == "kim (요청 eric)" && what == "unsuspend" && t == "bob"));
    assert!(log.iter().any(|(_, who, what, _)| who == "server shell" && what == "admin add"));
    let logpage = e.get("/?tab=log");
    assert!(logpage.contains("로그인 실패") && logpage.contains("mina"));
    assert!(!logpage.contains("리딩방"), "no chat words in the log");

    // Log out: the cookie stops working.
    let r = req(s, &cfg, "POST", "/logout", &m.cookie, &format!("t={}", m.csrf), now_secs());
    assert_eq!(r.status, 303);
    assert!(m.get("/").contains("관리자 이름"));
    // Reset (lost phone): old key and old sessions stop working.
    let e2 = s.op_admin_reset("eric").unwrap();
    assert!(e.get("/").contains("관리자 이름"));
    let t2 = now_secs() + 90;
    assert_eq!(s.op_login("eric", &eric.key, &code(&e2, t2), t2), Err(LoginErr::Wrong));
    assert!(s.op_login("eric", &e2.key, &code(&e2, t2), t2).is_ok());

    assert_eq!(admin::esc("<a href='x'>&"), "&lt;a href=&#39;x&#39;&gt;&amp;");
    assert_eq!(admin::when(0), "1970-01-01 00:00 UTC");
    assert_eq!(admin::when(1_796_318_186), "2026-12-03 17:16 UTC");
    assert_eq!(oppage::when_kst(1_796_318_186), "2026-12-04 02:16");
}

fn urlenc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// The web server around the page: headers, slow wrong log-ins, size cap.
#[tokio::test]
async fn admin_http() {
    let server = Arc::new(Ds::new());
    let eric = server.op_admin_add("eric", Role::Owner).unwrap();
    let cfg = OpCfg { report_key: None, trust: None, hosts: vec!["127.0.0.1:8096".into()], demo: false };
    let app = admin::router(server.clone(), Arc::new(cfg));
    let call = |method: &str, body: String, host: &str| {
        Request::builder()
            .method(method)
            .uri(if method == "GET" { "/" } else { "/login" })
            .header(header::HOST, host)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(body))
            .unwrap()
    };
    let res = app.clone().oneshot(call("GET", String::new(), "127.0.0.1:8096")).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let h = res.headers();
    assert!(h["content-security-policy"].to_str().unwrap().contains("default-src 'none'"));
    assert_eq!(h["x-frame-options"], "DENY");
    assert_eq!(h["cache-control"], "no-store");
    assert_eq!(app.clone().oneshot(call("GET", String::new(), "attacker.example")).await.unwrap().status(), StatusCode::MISDIRECTED_REQUEST);
    let t0 = std::time::Instant::now();
    let res = app.clone().oneshot(call("POST", "name=eric&key=x&code=1".into(), "127.0.0.1:8096")).await.unwrap();
    assert!(t0.elapsed().as_millis() >= 900 && res.headers().get(header::SET_COOKIE).is_none());
    let now = now_secs();
    let res = app.clone().oneshot(call("POST", format!("name=eric&key={}&code={}", eric.key, code(&eric, now)), "127.0.0.1:8096")).await.unwrap();
    let ck = res.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(ck.contains("HttpOnly") && ck.contains("SameSite=Strict"));
    let big = "x".repeat(200 * 1024);
    assert_eq!(app.oneshot(call("POST", big, "127.0.0.1:8096")).await.unwrap().status(), StatusCode::PAYLOAD_TOO_LARGE);
}
