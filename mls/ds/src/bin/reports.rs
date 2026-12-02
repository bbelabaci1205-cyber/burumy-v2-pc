// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Operator tool: read reports (core/src/report.rs).
//!
//! burumy-reports keygen /etc/burumy/report.key   (prints BURUMY_REPORT_PUB for the app build)
//! BURUMY_DS_DB=… BURUMY_REPORT_KEY_FILE=… burumy-reports list     (one JSON line per report)
//! BURUMY_DS_DB=… burumy-reports done <n>                         (dealt with: delete)
use burumy_ds::{Ds, opkey};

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
        _ => eprintln!("usage: burumy-reports keygen <file> | list | done <n>"),
    }
}

fn open_ds() -> Ds {
    let path = std::env::var("BURUMY_DS_DB").expect("BURUMY_DS_DB");
    Ds::open(std::path::Path::new(&path)).expect("database")
}
