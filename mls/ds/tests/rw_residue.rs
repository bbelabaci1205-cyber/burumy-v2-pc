// 실전 시험 (2026-12-02): what a deleted public group/profile leaves in the server file.
mod common;
use std::sync::Arc;
use burumy_ds::Ds;
use burumy_mls::{Device, joins::JoinLink};
use burumy_mls_proto::*;
use common::{Local, mem};

#[tokio::test]
async fn deleted_listing_text_is_gone_from_the_file() {
    let dir = std::env::temp_dir().join(format!("rw-residue-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("ds.db");
    let server = Arc::new(Ds::open(&path).unwrap());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    let info = AddrInfo { name: "SECRETCLUBNAME-XYZ".into(), about: "ABOUT-TEXT-QQQ".into(), members: 1, ..Default::default() };
    a.set_join_link(&chat, "club_xyz", &JoinLink::default(), Some(info)).await.unwrap();
    a.end_join_link(&chat, "club_xyz").await.unwrap();
    drop(a);
    drop(ds);
    drop(server); // close the file (WAL checkpoint)
    let mut bytes = std::fs::read(&path).unwrap();
    if let Ok(w) = std::fs::read(dir.join("ds.db-wal")) {
        bytes.extend(w);
    }
    let left = String::from_utf8_lossy(&bytes).matches("SECRETCLUBNAME-XYZ").count();
    eprintln!("RESIDUE: deleted listing name found {left} times in the server file");
    assert_eq!(left, 0, "a deleted group's public name stays readable in the server file");
}
