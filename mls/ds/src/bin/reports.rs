// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Operator tool: read reports (core/src/report.rs).
//!
//! burumy-reports keygen /etc/burumy/report.key   (prints BURUMY_REPORT_PUB for the app build)
//! BURUMY_DS_DB=… BURUMY_REPORT_KEY_FILE=… burumy-reports list     (one JSON line per report)
//! BURUMY_DS_DB=… burumy-reports done <n>                         (dealt with: delete)
//!
//! 운영자 관리 페이지 (web): BURUMY_DS_DB=… BURUMY_REPORT_KEY_FILE=…
//!   BURUMY_ADMIN_KEY=<24+ chars> [TRUST_URL=… TRUST_OPERATOR_KEY=…]
//!   [ADMIN_LISTEN=127.0.0.1:8096] burumy-reports serve
//! Open it through an SSH tunnel (ssh -L 8096:127.0.0.1:8096 server); never
//! put it on a public address. Keys come from the environment only.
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
        _ => eprintln!("usage: burumy-reports keygen <file> | list | done <n> | serve"),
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
    let cfg = admin::AdminCfg {
        key: std::env::var("BURUMY_ADMIN_KEY").unwrap_or_default(),
        report_key,
        trust_url: std::env::var("TRUST_URL").ok().filter(|s| !s.is_empty()),
        trust_key: std::env::var("TRUST_OPERATOR_KEY").ok().filter(|s| !s.is_empty()),
    };
    if cfg.key.len() < 24 {
        eprintln!("BURUMY_ADMIN_KEY must be 24+ characters");
        std::process::exit(2);
    }
    let addr = std::env::var("ADMIN_LISTEN").unwrap_or_else(|_| "127.0.0.1:8096".into());
    let app = admin::router(std::sync::Arc::new(open_ds()), std::sync::Arc::new(cfg));
    tokio::runtime::Runtime::new().expect("runtime").block_on(async move {
        let l = tokio::net::TcpListener::bind(&addr).await.expect("listen");
        eprintln!("admin page on http://{addr}");
        axum::serve(l, app).await.expect("serve");
    });
}
