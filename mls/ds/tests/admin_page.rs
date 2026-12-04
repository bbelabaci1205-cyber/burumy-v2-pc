// 운영자 관리 페이지 (new engine): sealed reports opened for the operator,
// pause / un-pause an account, 처리 끝, and a log. Locked by the
// operator key; report words are shown as text, never as page code.
mod common;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use burumy_ds::{Ds, admin, opkey::OpKey};
use burumy_mls::Device;
use common::{Local, mem};
use tower::ServiceExt;

const KEY: &str = "operator-key-for-the-test-0123";

async fn call(app: &axum::Router, method: &str, path: &str, cookie: Option<&str>, body: &str) -> (StatusCode, String, Option<String>) {
    let mut r = Request::builder().method(method).uri(path).header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(c) = cookie {
        r = r.header(header::COOKIE, c);
    }
    let res = app.clone().oneshot(r.body(Body::from(body.to_string())).unwrap()).await.unwrap();
    let status = res.status();
    let set = res.headers().get(header::SET_COOKIE).and_then(|v| v.to_str().ok()).map(|v| v.split(';').next().unwrap().to_string());
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned(), set)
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

    let cfg = admin::AdminCfg { key: KEY.into(), report_key: Some(key), trust_url: None, trust_key: None };
    let app = admin::router(server.clone(), Arc::new(cfg));

    // Locked: no report words without the key.
    let (s, page, _) = call(&app, "GET", "/", None, "").await;
    assert_eq!(s, StatusCode::OK);
    assert!(page.contains("운영자 키") && !page.contains("리딩방"));
    let (_, _, none) = call(&app, "POST", "/login", None, "key=wrong-key-wrong-key-wrong-key").await;
    assert!(none.is_none());
    assert_eq!(call(&app, "POST", "/act", None, "what=suspend&user=bob&days=7").await.0, StatusCode::FORBIDDEN);
    let (_, _, cookie) = call(&app, "POST", "/login", None, &format!("key={KEY}")).await;
    let cookie = cookie.expect("cookie");

    // The report, opened and checked; words escaped.
    let (_, page, _) = call(&app, "GET", "/", Some(&cookie), "").await;
    assert!(page.contains("신고 1건"));
    assert!(page.contains("리딩방") && page.contains("&lt;script&gt;") && !page.contains("<script>"));
    assert!(page.contains("✓ 서명 확인") && page.contains("<b>bob</b>"));
    assert!(page.contains("스팸이에요 &lt;b&gt;"));

    // Pause bob for 7 days: nobody new can add him, he can't invite.
    call(&app, "POST", "/act", Some(&cookie), "what=suspend&user=bob&days=7").await;
    assert_eq!(server.suspended().unwrap().len(), 1);
    let g = c.create_chat().await.unwrap();
    assert!(c.add(&g, &["bob"]).await.is_err());
    assert!(!c.user_exists("bob").await.unwrap());
    let bg = b.create_chat().await.unwrap();
    assert!(b.add(&bg, &["carol"]).await.is_err(), "no invites while paused");
    // The chat he is already in still works (end-to-end: out of our reach).
    b.send(&chat, "text", b"still here").await.unwrap();
    let (_, page, _) = call(&app, "GET", "/", Some(&cookie), "").await;
    assert!(page.contains("정지된 계정") && page.contains("까지"));

    // Un-pause: carol can add him again.
    call(&app, "POST", "/act", Some(&cookie), "what=unsuspend&user=bob").await;
    c.add(&g, &["bob"]).await.unwrap();

    // Dealt with: gone from the list, and it's all in the log.
    let n = server.reports().unwrap()[0].0;
    call(&app, "POST", "/act", Some(&cookie), &format!("what=done&n={n}")).await;
    assert!(server.reports().unwrap().is_empty());
    let log: Vec<String> = server.op_log(10).unwrap().into_iter().map(|(_, w, _)| w).collect();
    assert_eq!(log, vec!["report done", "unsuspend", "suspend"]);
    assert_eq!(admin::esc("<a href='x'>&"), "&lt;a href=&#39;x&#39;&gt;&amp;");
    assert_eq!(admin::when(0), "1970-01-01 00:00 UTC");
    assert_eq!(admin::when(1_796_318_186), "2026-12-03 17:16 UTC");
}
