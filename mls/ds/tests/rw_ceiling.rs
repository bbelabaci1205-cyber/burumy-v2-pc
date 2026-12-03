// 실전 시험 (2026-12-02): biggest group size where new people still get in
// (today ~62: the welcome letter passes the server size limit). Run with
// --ignored; STEP=1 or 5.
mod common;
use std::sync::Arc;
use burumy_ds::Ds;
use burumy_mls::Device;
use common::{Local, mem};

#[tokio::test]
#[ignore]
async fn group_size_ceiling() {
    let ds = Local(Arc::new(Ds::new()));
    ds.0.test_world();
    let step: usize = std::env::var("STEP").ok().and_then(|v| v.parse().ok()).unwrap_or(5);
    let mut devs = vec![];
    for i in 0..300 {
        devs.push(Device::create(&format!("p{i:03}"), "phone", ds.clone(), mem()).await.unwrap());
    }
    let c = devs[0].create_chat().await.unwrap();
    let mut size = 1;
    while size < 300 {
        let add: Vec<String> = (size..(size + step).min(300)).map(|i| format!("p{i:03}")).collect();
        let who: Vec<&str> = add.iter().map(|s| s.as_str()).collect();
        devs[0].add(&c, &who).await.unwrap();
        let mut ok = 0;
        for i in size..size + add.len() {
            let _ = devs[i].sync().await;
            for (ch, _) in devs[i].invites() { let _ = devs[i].accept_invite(&ch).await; }
            if devs[i].members(&c).is_ok() { ok += 1; }
        }
        let _ = devs[0].sync().await;
        // Members already in follow the change too.
        for d in devs[1..size].iter_mut() {
            let _ = d.sync().await;
        }
        let e0 = devs[0].epoch(&c).ok();
        let behind = devs[1..size + add.len()].iter().filter(|d| d.epoch(&c).ok() != e0).count();
        eprintln!("CEIL {} -> {}: {ok}/{} got in, members behind {behind}", size, size + add.len(), add.len());
        if ok < add.len() { break; }
        size += add.len();
    }
}
