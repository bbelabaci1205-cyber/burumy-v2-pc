// 운영자 관리 페이지 + 신뢰 목록 서비스 (2026-12-04): 불법·협박, 사칭·배지,
// 예약 아이디 tabs through the trust service's operator API; helpers vs
// owners, two-person approval for '가짜', badges, owner codes, undo.
use std::sync::{Arc, Mutex};

use burumy_ds::opdemo::FakeTrust;
use burumy_ds::oppage::{self, OpCfg, Req, TrustLink};
use burumy_ds::ops::{NewOp, Role};
use burumy_ds::{Ds, now_secs, totp};

struct Op {
    cookie: String,
    csrf: String,
}

fn req(ds: &Ds, cfg: &OpCfg, method: &str, path: &str, cookie: &str, body: &str) -> oppage::Resp {
    oppage::handle(ds, cfg, &Req { method, path, host: None, cookie: Some(cookie), body: body.as_bytes(), now: now_secs() })
}

fn login(ds: &Ds, cfg: &OpCfg, name: &str, n: &NewOp) -> Op {
    let now = now_secs();
    let code = format!("{:06}", totp::code_at(&n.totp_secret, now / 30));
    let t = ds.op_login(name, &n.key, &code, now).unwrap();
    let cookie = format!("op={t}");
    let page = req(ds, cfg, "GET", "/", &cookie, "").body;
    let csrf = page.split("name=t value='").nth(1).unwrap().split('\'').next().unwrap().to_string();
    Op { cookie, csrf }
}

fn act(ds: &Ds, cfg: &OpCfg, o: &Op, body: &str) -> String {
    let r = req(ds, cfg, "POST", "/act", &o.cookie, &format!("t={}&{body}", o.csrf));
    assert_eq!(r.status, 303, "{}", r.body);
    r.location.unwrap()
}

/// Records what reached the service.
struct Spy {
    inner: FakeTrust,
    calls: Mutex<Vec<(String, serde_json::Value)>>,
}
impl TrustLink for Spy {
    fn get(&self, p: &str) -> Result<serde_json::Value, String> {
        self.inner.get(p)
    }
    fn post(&self, p: &str, b: &serde_json::Value) -> Result<serde_json::Value, String> {
        self.calls.lock().unwrap().push((p.to_string(), b.clone()));
        self.inner.post(p, b)
    }
}

/// A service whose data tries to inject page code.
struct Hostile;
impl TrustLink for Hostile {
    fn get(&self, _: &str) -> Result<serde_json::Value, String> {
        let x = "<img src=x onerror=alert(1)>";
        Ok(serde_json::json!({
            "content": [{ "event": x, "sender": x, "state": "", "counted": 1, "auto": x, "reports": [{ "id": 1, "reason": x, "note": x, "at": 1 }] }],
            "takedowns": { "reports": x }, "rights": [{ "id": 2, "who": x, "contact": x, "target": x, "detail": x }],
            "reports": [{ "target": x, "name": x, "flag": "", "counted": 1, "reports": [{ "id": 3, "victim": x, "note": x }] }],
            "applications": [{ "id": 4, "user": x, "name": x, "kind": x, "proof": x, "code": x }],
            "badges": { x: { "name": x, "kind": x } }, "flags": { x: "fake" },
            "claim_requests": [{ "id": 5, "name": x, "who": x, "contact": x, "proof": x, "kind": x, "claim": "owner", "group": x }],
            "claims": [{ "code": x, "name": x, "note": x }], "spam_links": x, "spam_words": "</textarea><script>alert(1)</script>",
        }))
    }
    fn post(&self, _: &str, _: &serde_json::Value) -> Result<serde_json::Value, String> {
        Err("no".into())
    }
}

#[test]
fn trust_tabs() {
    let ds = Ds::new();
    let spy = Arc::new(Spy { inner: FakeTrust::new(), calls: Mutex::new(vec![]) });
    let cfg = OpCfg { report_key: None, trust: Some(spy.clone()), hosts: vec![], demo: false };
    let eric = ds.op_admin_add("eric", Role::Owner).unwrap();
    let jiho = ds.op_admin_add("jiho", Role::Owner).unwrap();
    let mina = ds.op_admin_add("mina", Role::Helper).unwrap();
    let (e, j, m) = (login(&ds, &cfg, "eric", &eric), login(&ds, &cfg, "jiho", &jiho), login(&ds, &cfg, "mina", &mina));

    let page = req(&ds, &cfg, "GET", "/?tab=abuse", &m.cookie, "").body;
    assert!(page.contains("불법 촬영물 · 협박 신고 2건") && page.contains("협박") && page.contains("dark_user77"));
    let page = req(&ds, &cfg, "GET", "/?tab=trust", &m.cookie, "").body;
    assert!(page.contains("하늘별") && page.contains("배지 주인 본인 신고") && page.contains("공식 배지 신청 1건"));
    let page = req(&ds, &cfg, "GET", "/?tab=ids", &m.cookie, "").body;
    assert!(page.contains("samsung") && page.contains("4891"));

    // Helper: hide now and keep records; undo / '가짜' / badge = requests.
    assert!(act(&ds, &cfg, &m, "what=t_content&event=%24demo_ex1&state=hidden").ends_with("m=ok"));
    assert!(act(&ds, &cfg, &m, "what=t_step&kind=filed&event=%24demo_ex1&user=%40dark_user77%3Aburumy&note=").ends_with("m=ok"));
    assert!(act(&ds, &cfg, &m, "what=t_content&event=%24demo_il2&state=restored").ends_with("m=asked"));
    assert!(act(&ds, &cfg, &m, "what=t_flag&user=%40haneul_star_official%3Aburumy&state=fake").ends_with("m=asked"));
    assert!(act(&ds, &cfg, &m, "what=t_flag&user=%40x%3Aburumy&state=checking").ends_with("m=ok"));
    assert!(act(&ds, &cfg, &m, "what=t_reserve&name=newbrand").ends_with("m=asked"), "helper: reserve = owner job");
    // Values outside the list never reach the service.
    assert!(act(&ds, &cfg, &e, "what=t_flag&user=%40x%3Aburumy&state=admin").ends_with("m=bad"));
    assert!(act(&ds, &cfg, &e, "what=t_content&event=%24e&state=deleted_forever").ends_with("m=bad"));

    // Owner (two owners on): '가짜' needs the other owner.
    assert!(act(&ds, &cfg, &e, "what=t_flag&user=%40y%3Aburumy&state=fake").ends_with("m=asked"));
    assert!(act(&ds, &cfg, &e, "what=t_reserve&name=newbrand").ends_with("m=ok"), "adding a reserved name: owner alone");
    // Owner code for samsung: request, other owner approves, code shown once.
    assert!(act(&ds, &cfg, &e, "what=t_claim&name=samsung&kind=brand&note=pr&item=41").ends_with("m=asked"));
    let n = ds.op_pending().unwrap().iter().find(|p| p.what == "t_claim").unwrap().n;
    let loc = act(&ds, &cfg, &j, &format!("what=approve&n={n}"));
    assert!(loc.contains("m=code&code=BRM-DEMO-"), "{loc}");
    let page = req(&ds, &cfg, "GET", &loc, &j.cookie, "").body;
    assert!(page.contains("주인 코드를 만들었어요"));
    // The '가짜' request from mina, approved by eric, reached the service.
    let n = ds.op_pending().unwrap().iter().find(|p| p.what == "t_flag" && p.by == "mina").unwrap().n;
    assert!(act(&ds, &cfg, &e, &format!("what=approve&n={n}")).ends_with("m=approved"));
    let calls = spy.calls.lock().unwrap().clone();
    assert!(calls.iter().any(|(p, b)| p.ends_with("/flag") && b["state"] == "fake" && b["user"] == "@haneul_star_official:burumy"));
    assert!(calls.iter().any(|(p, b)| p.ends_with("/reserve") && b["name"] == "newbrand" && b.get("remove").is_none()));
    // Everything in the log with who did it (and nothing else in it).
    let log = ds.op_log_full(50).unwrap();
    assert!(log.iter().any(|(_, who, what, _)| who == "mina" && what == "t_content"));
    assert!(log.iter().any(|(_, who, what, _)| who == "eric (요청 mina)" && what == "t_flag"));

    // Not connected: the tabs say so and actions refuse.
    let cfg2 = OpCfg { report_key: None, trust: None, hosts: vec![], demo: false };
    assert!(req(&ds, &cfg2, "GET", "/?tab=trust", &e.cookie, "").body.contains("연결되지 않았어요"));
    assert!(act(&ds, &cfg2, &e, "what=t_flag&user=%40z%3Aburumy&state=checking").ends_with("m=trust_off"));

    // Hostile data from the service is shown as text, never as page code.
    let cfg3 = OpCfg { report_key: None, trust: Some(Arc::new(Hostile)), hosts: vec![], demo: false };
    for tab in ["abuse", "trust", "ids"] {
        let page = req(&ds, &cfg3, "GET", &format!("/?tab={tab}"), &e.cookie, "").body;
        for bad in ["<img", "<script>", "</textarea><script>"] {
            if let Some(i) = page.find(bad) { panic!("{tab}: {}", page[i..].chars().take(60).collect::<String>()); }
        }
        assert!(page.contains("&lt;img"), "{tab}");
    }
    assert!(act(&ds, &cfg3, &e, "what=t_flag&user=%40z%3Aburumy&state=checking").ends_with("m=trust_fail"));
}
