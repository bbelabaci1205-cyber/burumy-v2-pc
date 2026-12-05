// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Operator tool: read reports (core/src/report.rs).
//!
//! burumy-reports keygen /etc/burumy/report.key   (prints BURUMY_REPORT_PUB for the app build)
//! BURUMY_DS_DB=… BURUMY_REPORT_KEY_FILE=… burumy-reports list     (one JSON line per report)
//! BURUMY_DS_DB=… burumy-reports done <n>                         (dealt with: delete)
//!
//! 운영자 관리 페이지 (web): BURUMY_DS_DB=… BURUMY_REPORT_KEY_FILE=…
//!   [ADMIN_LISTEN=127.0.0.1:8096] [ADMIN_HOSTS=100.x.y.z:8096,…] burumy-reports serve
//! Open it through an SSH tunnel (ssh -L 8096:127.0.0.1:8096 server) or a
//! private network (Tailscale; then ADMIN_LISTEN=<tailscale ip>:8096 and
//! that address in ADMIN_HOSTS); never put it on a public address.
//!
//!   [TRUST_URL=http://127.0.0.1:8093 TRUST_OPERATOR_KEY=…]  (trust tabs + hide for everyone)
//! Operators (sign-in = name + key + phone 6-digit code):
//!   burumy-reports admin-add <name> [owner|helper]   (prints key + phone setup, once)
//!   burumy-reports admin-reset <name>                (lost phone / leaked key)
//!   burumy-reports admin-list
//!   burumy-reports admin-off <name> | admin-on <name>
use burumy_ds::{Ds, admin, opkey};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("keygen") => opkey::keygen(args.get(2).expect("usage: burumy-reports keygen <file>")),
        Some("list") => {
            let ds = open_ds();
            let file = std::env::var("BURUMY_REPORT_KEY_FILE").expect("BURUMY_REPORT_KEY_FILE");
            let key = opkey::OpKey::from_file_text(&std::fs::read_to_string(file).expect("read key")).expect("bad key file");
            for (n, blob, at) in ds.reports().expect("reports") {
                println!("{}", burumy_ds::report_line(&ds, &key, n, &blob, at));
            }
        }
        Some("done") => {
            let n: i64 = args.get(2).and_then(|x| x.parse().ok()).expect("usage: burumy-reports done <n>");
            open_ds().report_done(n).expect("delete");
        }
        Some("serve") => serve(),
        Some("admin-add") => {
            let name = args.get(2).expect("usage: burumy-reports admin-add <name> [owner|helper]");
            let role = burumy_ds::ops::Role::parse(args.get(3).map(String::as_str).unwrap_or("owner")).expect("role: owner or helper");
            match open_ds().op_admin_add(name, role) {
                Ok(n) => print_new(name, &n),
                Err(e) => eprintln!("{e}"),
            }
        }
        Some("admin-reset") => {
            let name = args.get(2).expect("usage: burumy-reports admin-reset <name>");
            match open_ds().op_admin_reset(name) {
                Ok(n) => print_new(name, &n),
                Err(e) => eprintln!("{e}"),
            }
        }
        Some("admin-list") => {
            for a in open_ds().op_admins().expect("admins") {
                println!("{}\t{}\t{}\tlast login {}", a.name, a.role.as_str(), if a.off { "off" } else { "on" }, a.last_login);
            }
        }
        Some(x @ ("admin-off" | "admin-on")) => {
            let name = args.get(2).expect("usage: burumy-reports admin-off <name>");
            if let Err(e) = open_ds().op_admin_set_off(name, x == "admin-off", "server shell") {
                eprintln!("{e}");
            }
        }
        _ => eprintln!("usage: burumy-reports keygen <file> | list | done <n> | serve | admin-add <name> [owner|helper] | admin-reset <name> | admin-list | admin-off <name> | admin-on <name>"),
    }
}

fn open_ds() -> Ds {
    let path = std::env::var("BURUMY_DS_DB").expect("BURUMY_DS_DB");
    Ds::open(std::path::Path::new(&path)).expect("database")
}

fn serve() {
    let report_key = std::env::var("BURUMY_REPORT_KEY_FILE")
        .ok()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| opkey::OpKey::from_file_text(&t));
    let addr = std::env::var("ADMIN_LISTEN").unwrap_or_else(|_| "127.0.0.1:8096".into());
    // Only these host names (stops DNS tricks from a web page elsewhere).
    let port = addr.rsplit(':').next().unwrap_or("8096").to_string();
    let mut hosts = vec![addr.clone(), format!("localhost:{port}"), format!("127.0.0.1:{port}")];
    hosts.extend(std::env::var("ADMIN_HOSTS").unwrap_or_default().split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string));
    let ds = open_ds();
    if ds.op_admins().map(|a| a.is_empty()).unwrap_or(true) {
        eprintln!("no operators yet: burumy-reports admin-add <name> owner");
    }
    let trust_url = std::env::var("TRUST_URL").ok().filter(|s| !s.is_empty());
    let trust_key = std::env::var("TRUST_OPERATOR_KEY").ok().filter(|s| !s.is_empty());
    tokio::runtime::Runtime::new().expect("runtime").block_on(async move {
        let trust = match (trust_url, trust_key) {
            (Some(u), Some(k)) => Some(std::sync::Arc::new(admin::HttpTrust::new(&u, &k)) as std::sync::Arc<dyn burumy_ds::oppage::TrustLink>),
            _ => {
                eprintln!("TRUST_URL / TRUST_OPERATOR_KEY not set: trust tabs and 'hide for everyone' are off");
                None
            }
        };
        let cfg = admin::AdminCfg { report_key, trust, hosts, demo: false };
        let app = admin::router(std::sync::Arc::new(ds), std::sync::Arc::new(cfg));
        let l = tokio::net::TcpListener::bind(&addr).await.expect("listen");
        eprintln!("admin page on http://{addr}");
        axum::serve(l, app).await.expect("serve");
    });
}

fn print_new(name: &str, n: &burumy_ds::ops::NewOp) {
    println!("관리자 {name}");
    println!("운영자 키 (한 번만 보여요, 비밀번호 관리 앱에 저장): {}", n.key);
    println!("휴대폰 인증 앱(Google Authenticator 등)에 추가:");
    println!("  링크: {}", n.link);
    println!("  직접 입력할 비밀 값: {}", burumy_ds::totp::base32(&n.totp_secret));
}
