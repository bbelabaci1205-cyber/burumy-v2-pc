// 비밀번호 로그인 (Eric 2026-12-02): a new device with ID + password, on
// the new engine, kept in step with the three-password lock.
use std::sync::Arc;

use crate::Engine;
use crate::lock::Role;

async fn server() -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(burumy_ds::http::serve(l, Arc::new(burumy_ds::Ds::new())));
    base
}

async fn device(base: &str, name: &str) -> Engine {
    let d = std::env::temp_dir().join(format!("burumy-loginpw-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    Engine::open(base, &d, "pass").await.unwrap()
}

async fn sync(es: &[&Engine]) {
    for _ in 0..4 {
        for e in es {
            e.sync_once().await.unwrap();
        }
    }
}

fn names(e: &Engine) -> Vec<String> {
    let mut v: Vec<String> = e.joined_room_ids().iter().map(|r| r.to_string()).collect();
    v.sort();
    v
}

#[tokio::test]
async fn sign_up_then_log_in_elsewhere_with_id_and_password() {
    let base = server().await;
    let a = device(&base, "lpa").await;
    a.register("lpalice", "burumy12", None).await.unwrap();
    let b = device(&base, "lpb").await;
    b.register("lpbobby", "burumy34", None).await.unwrap();
    let dm = a.create_dm(&b.user_id().unwrap()).await.unwrap();
    sync(&[&a, &b]).await;
    b.join(&dm).await.ok();
    sync(&[&a, &b]).await;
    assert_eq!(a.login_password_is("burumy12").await, Some(true));
    assert_eq!(a.login_password_is("burumy13").await, Some(false));

    let w = device(&base, "lpw").await;
    let e = w.login("lpalice", "burumy99", "web").await.unwrap_err().to_string();
    assert!(e.contains("wrong password (9 tries left)"), "{e}");
    let w = device(&base, "lpw2").await;
    w.login("LPAlice", "burumy12", "web").await.unwrap();
    sync(&[&a, &b, &w]).await;
    // My phone was told (the 새 로그인 card checks right away).
    assert_eq!(a.take_new_phones().len(), 1);
    assert!(names(&w).contains(&dm.to_string()));
    w.send_text(&dm, "hello from the web").await.unwrap();
    sync(&[&a, &b, &w]).await;

    // Password change on my phone: the old one no longer logs in.
    a.change_password("burumy12", "newpass77").await.unwrap();
    let x = device(&base, "lpx").await;
    assert!(x.login("lpalice", "burumy12", "x").await.is_err());
    let y = device(&base, "lpy").await;
    y.login("lpalice", "newpass77", "y").await.unwrap();
}

#[tokio::test]
async fn each_password_gives_what_it_gives_on_the_phone() {
    let base = server().await;
    let a = device(&base, "lqa").await;
    a.register("lqalice", "burumy12", None).await.unwrap();
    let b = device(&base, "lqb").await;
    b.register("lqbobby", "burumy34", None).await.unwrap();
    let c = device(&base, "lqc").await;
    c.register("lqcarol", "burumy56", None).await.unwrap();
    let with_b = a.create_dm(&b.user_id().unwrap()).await.unwrap();
    let with_c = a.create_dm(&c.user_id().unwrap()).await.unwrap();
    sync(&[&a, &b, &c]).await;
    b.join(&with_b).await.ok();
    c.join(&with_c).await.ok();
    sync(&[&a, &b, &c]).await;
    // Bob is hidden (hiding switched on by a hide session), Carol is on
    // the delete list.
    a.set_quiet_lists(vec![b.user_id().unwrap().to_string()], vec![c.user_id().unwrap().to_string()]).await.unwrap();
    a.start_session(Role::Hide).await.unwrap();
    a.start_session(Role::Normal).await.unwrap();
    a.set_login_password(1, Some("hidepw11")).await.unwrap();
    a.set_login_password(2, Some("delpw222")).await.unwrap();
    // A lock password may not be the log-in password (one slot each).
    assert!(a.set_login_password(1, Some("burumy12")).await.is_err());
    sync(&[&a]).await;

    // Normal password: without the hidden chat.
    let n = device(&base, "lqn").await;
    n.login("lqalice", "burumy12", "n").await.unwrap();
    sync(&[&a, &b, &c, &n]).await;
    assert!(!names(&n).contains(&with_b.to_string()), "hidden chat reached the normal log-in");
    assert!(names(&n).contains(&with_c.to_string()));
    // Hide password: with it.
    let h = device(&base, "lqh").await;
    h.login("lqalice", "hidepw11", "h").await.unwrap();
    sync(&[&a, &b, &c, &h]).await;
    assert!(names(&h).contains(&with_b.to_string()));
    // Delete password: without hidden or chosen ones, and my phone erases
    // the chosen ones as if the delete password had opened it.
    let d = device(&base, "lqd").await;
    d.login("lqalice", "delpw222", "d").await.unwrap();
    sync(&[&a, &b, &c, &d]).await;
    assert!(!names(&d).contains(&with_b.to_string()));
    assert!(!names(&d).contains(&with_c.to_string()));
    let q = a.quiet_state().await.unwrap();
    assert!(q.erased.contains(&with_c.to_string()), "delete-password log-in did not erase on my phone");
}
