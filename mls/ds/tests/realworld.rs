// 실전 시험 (2026-12-02, Eric): ~300 fake people on the REAL server program
// (burumy-ds, SQLite file, plain HTTP on a local port), like a launch day:
// sign-ups, 1:1 chats, groups, a big group, join/leave, photos, delete,
// a channel, people offline, a server crash, and bad users attacking.
// Writes what it saw to $REALWORLD_OUT (JSON) and keeps the server's
// database + log in $REALWORLD_DIR for the storage check.
//
// Run: REALWORLD_DIR=/tmp/rw cargo test --release -p burumy_ds --test realworld -- --ignored --nocapture
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    future::Future,
    path::PathBuf,
    process::{Child, Command},
    rc::Rc,
    time::{Duration, Instant},
};

use burumy_mls::{Db, Device, Event, HttpDs, MediaRef};
use burumy_mls_proto::*;
use burumy_ds::now_secs;

type Dev = Device<HttpDs>;

// ---------- the server program ----------

struct Srv {
    child: Option<Child>,
    url: String,
    port: u16,
    db: PathBuf,
    log: PathBuf,
    starts: u32,
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

impl Srv {
    fn new(dir: &PathBuf, name: &str) -> Self {
        let port = free_port();
        let mut s = Srv {
            child: None,
            url: format!("http://127.0.0.1:{port}"),
            port,
            db: dir.join(format!("{name}.db")),
            log: dir.join(format!("{name}.log")),
            starts: 0,
        };
        s.start();
        s
    }
    fn start(&mut self) {
        let log = std::fs::OpenOptions::new().create(true).append(true).open(&self.log).unwrap();
        let child = Command::new(env!("CARGO_BIN_EXE_burumy-ds"))
            .env("BURUMY_DS_ADDR", format!("127.0.0.1:{}", self.port))
            .env("BURUMY_DS_DB", &self.db)
            .env("BURUMY_DS_NAME", "burumy.test")
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .expect("server program");
        self.child = Some(child);
        self.starts += 1;
        for _ in 0..200 {
            if std::net::TcpStream::connect(("127.0.0.1", self.port)).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("server did not start");
    }
    /// Pull the plug (SIGKILL: like a crash or power cut), then start again.
    fn crash_and_restart(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        self.start();
    }
    fn stop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}
impl Drop for Srv {
    fn drop(&mut self) {
        self.stop();
    }
}

// ---------- a little proxy that adds X-Forwarded-For (like Caddy) ----------

/// Listens on a port; every request gets "X-Forwarded-For: <ip>" added,
/// then goes to the server. Lets the test act as many network addresses.
async fn xff_proxy(to: u16, ip: String) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move {
        loop {
            let Ok((mut c, _)) = l.accept().await else { return };
            let ip = ip.clone();
            tokio::spawn(async move {
                let Ok(s) = tokio::net::TcpStream::connect(("127.0.0.1", to)).await else { return };
                let (mut sr, mut sw) = s.into_split();
                let (mut cr, mut cw) = c.split();
                let up = async {
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 65536];
                    loop {
                        // Read one request head.
                        let end = loop {
                            if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                                break p + 4;
                            }
                            let n = cr.read(&mut tmp).await.unwrap_or(0);
                            if n == 0 {
                                return;
                            }
                            buf.extend_from_slice(&tmp[..n]);
                        };
                        let head = String::from_utf8_lossy(&buf[..end]).to_string();
                        let len: usize = head
                            .lines()
                            .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0)))
                            .unwrap_or(0);
                        while buf.len() < end + len {
                            let n = cr.read(&mut tmp).await.unwrap_or(0);
                            if n == 0 {
                                return;
                            }
                            buf.extend_from_slice(&tmp[..n]);
                        }
                        let new_head = head.replacen("\r\n", &format!("\r\nX-Forwarded-For: {ip}\r\n"), 1);
                        if sw.write_all(new_head.as_bytes()).await.is_err() || sw.write_all(&buf[end..end + len]).await.is_err() {
                            return;
                        }
                        buf.drain(..end + len);
                    }
                };
                let down = async {
                    let _ = tokio::io::copy(&mut sr, &mut cw).await;
                };
                tokio::join!(up, down);
            });
        }
    });
    url
}

// ---------- results ----------

#[derive(Default)]
struct Report {
    checks: Vec<serde_json::Value>,
    timings: BTreeMap<String, f64>,
    numbers: BTreeMap<String, serde_json::Value>,
}
impl Report {
    fn check(&mut self, area: &str, id: &str, name: &str, ok: bool, detail: String) {
        eprintln!("[{}] {area} {id} {name}: {detail}", if ok { "PASS" } else { "FAIL" });
        self.checks.push(serde_json::json!({ "area": area, "id": id, "name": name, "ok": ok, "detail": detail }));
    }
    fn time(&mut self, k: &str, since: Instant) {
        let s = since.elapsed().as_secs_f64();
        eprintln!("  time {k}: {s:.1}s");
        self.timings.insert(k.into(), (s * 10.0).round() / 10.0);
    }
    fn num(&mut self, k: &str, v: impl Into<serde_json::Value>) {
        let v = v.into();
        eprintln!("  {k} = {v}");
        self.numbers.insert(k.into(), v);
    }
}

// ---------- many phones at once ----------

struct World {
    devs: Vec<Option<Dev>>,
    names: Vec<String>,
    /// Text messages each person got: body -> how many times.
    got: Vec<HashMap<String, u32>>,
    /// Everything else each person saw.
    events: Vec<Vec<Event>>,
}

/// Run `f` on the given people at the same time (each phone is its own task).
async fn par<T, F, Fut>(w: &mut World, idx: &[usize], f: F) -> Vec<(usize, T)>
where
    T: 'static,
    F: Fn(usize, Dev) -> Fut,
    Fut: Future<Output = (Dev, T)> + 'static,
{
    let mut js = tokio::task::JoinSet::new();
    for &i in idx {
        let d = w.devs[i].take().expect("phone in use");
        let fut = f(i, d);
        js.spawn_local(async move {
            let (d, t) = fut.await;
            (i, d, t)
        });
    }
    let mut out = vec![];
    while let Some(r) = js.join_next().await {
        let (i, d, t) = r.expect("task");
        w.devs[i] = Some(d);
        out.push((i, t));
    }
    out
}

fn text(tag: &str) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({ "msgtype": "m.text", "body": tag })).unwrap()
}
fn body_tag(body: &[u8]) -> Option<String> {
    serde_json::from_slice::<serde_json::Value>(body).ok()?.get("body")?.as_str().map(String::from)
}

/// Sync + say yes to invitations; returns events (errors counted).
async fn sync_yes(d: &mut Dev) -> (Vec<Event>, u32) {
    let mut errs = 0;
    let mut ev = match d.sync().await {
        Ok(e) => e,
        Err(_) => {
            errs += 1;
            vec![]
        }
    };
    for (c, _) in d.invites() {
        if d.accept_invite(&c).await.is_err() {
            errs += 1;
        }
    }
    if !d.invites().is_empty() || ev.iter().any(|e| matches!(e, Event::Joined { .. })) {
        if let Ok(mut more) = d.sync().await {
            ev.append(&mut more);
        }
    }
    (ev, errs)
}

/// Everyone in `idx` syncs `rounds` times; messages go into `got`.
async fn settle(w: &mut World, idx: &[usize], rounds: u32) -> u32 {
    let mut errs = 0;
    for r in 0..rounds {
        let res = par(w, idx, |_, mut d| async move {
            let x = sync_yes(&mut d).await;
            (d, x)
        })
        .await;
        for (i, (ev, e)) in res {
            errs += e;
            for e in ev {
                if let Event::Message { kind, body, state_key: None, .. } = &e
                    && kind == "m.room.message"
                    && let Some(t) = body_tag(body)
                {
                    *w.got[i].entry(t).or_default() += 1;
                }
                w.events[i].push(e);
            }
        }
        if r + 1 < rounds {
            tokio::time::sleep(Duration::from_millis(800)).await;
        }
    }
    errs
}

/// Who should have got which tags vs who did.
fn tally(w: &World, expect: &HashMap<usize, HashSet<String>>, prefix: &str) -> (usize, usize, usize, usize) {
    let (mut want, mut missing, mut dup, mut extra) = (0, 0, 0, 0);
    for i in 0..w.names.len() {
        let e = expect.get(&i).cloned().unwrap_or_default();
        want += e.len();
        for t in &e {
            match w.got[i].get(t) {
                None => missing += 1,
                Some(n) if *n > 1 => dup += 1,
                _ => {}
            }
        }
        for t in w.got[i].keys().filter(|t| t.starts_with(prefix)) {
            if !e.contains(t) {
                extra += 1;
            }
        }
    }
    (want, missing, dup, extra)
}

const GIVEN: &[&str] = &["minji", "jisoo", "seojun", "hayoon", "doyun", "jiwoo", "yuna", "siwoo", "eunwoo", "subin", "jihun", "chaewon"];
const FAMILY: &[&str] = &["kim", "lee", "park", "choi", "jung", "kang", "cho", "yoon", "jang", "lim"];

fn person_name(i: usize) -> String {
    format!("{}.{}{:03}", GIVEN[i % GIVEN.len()], FAMILY[(i / GIVEN.len()) % FAMILY.len()], i)
}

#[test]
#[ignore]
fn launch_day_with_300_people() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let ls = tokio::task::LocalSet::new();
    ls.block_on(&rt, run());
}

async fn run() {
    let n: usize = std::env::var("REALWORLD_N").ok().and_then(|v| v.parse().ok()).unwrap_or(300);
    let dir = PathBuf::from(std::env::var("REALWORLD_DIR").unwrap_or_else(|_| "/tmp/realworld".into()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut srv = Srv::new(&dir, "server");
    let mut rep = Report::default();
    let all = Instant::now();

    // ===== 1. sign-up: n people =====
    // The server allows 60 new accounts per hour in all; we restart it
    // between batches of 60 ("next hour") and check the 61st is refused.
    let names: Vec<String> = (0..n).map(person_name).collect();
    let mut w = World { devs: (0..n).map(|_| None).collect(), names: names.clone(), got: vec![HashMap::new(); n], events: vec![vec![]; n] };
    let t = Instant::now();
    let mut signup_refused_61st = None;
    for (b, batch) in (0..n).collect::<Vec<_>>().chunks(SIGNUP_BATCH).enumerate() {
        if b > 0 {
            srv.crash_and_restart();
        }
        let mut js = tokio::task::JoinSet::new();
        for &i in batch {
            let url = srv.url.clone();
            let name = names[i].clone();
            js.spawn_local(async move {
                // REALWORLD_DISK=1: each phone keeps its store in a file
                // (500 phones in a 500-person group ran out of memory as
                // one test program, 2026-12-03).
                let db = match std::env::var("REALWORLD_DISK") {
                    Ok(d) => Db::open(&PathBuf::from(d).join(format!("{name}.db")), "pw").unwrap(),
                    Err(_) => Db::in_memory("pw").unwrap(),
                };
                let r = Device::create(&name, "phone", HttpDs::new(&url), db).await;
                (i, r)
            });
        }
        while let Some(r) = js.join_next().await {
            let (i, d) = r.unwrap();
            match d {
                Ok(mut d) => {
                    d.set_send_spread(burumy_mls::SPREAD_MS);
                    w.devs[i] = Some(d);
                }
                Err(e) => eprintln!("sign-up {} failed: {e:?}", names[i]),
            }
        }
        if b == 0 {
            let r = Device::create("extra.person61", "phone", HttpDs::new(&srv.url), Db::in_memory("pw").unwrap()).await;
            signup_refused_61st = Some(r.is_err());
        }
    }
    rep.time("1_signup_all", t);
    let ok = w.devs.iter().filter(|d| d.is_some()).count();
    rep.check("가입", "R1", &format!("{n}명 가입 (60명마다 '한 시간 뒤')"), ok == n, format!("{ok}/{n} 가입됨"));
    rep.check(
        "가입",
        "R1b",
        "한 시간에 61번째 가입은 막힘",
        signup_refused_61st == Some(true),
        format!("61번째 막힘 = {signup_refused_61st:?} (모든 사람 합쳐 시간당 60명 한도)"),
    );
    if ok < n {
        panic!("sign-ups failed; stop");
    }
    let everyone: Vec<usize> = (0..n).collect();

    // Profiles.
    let t = Instant::now();
    let res = par(&mut w, &everyone, |i, mut d| async move {
        let p = format!(r#"{{"name":"PROFILE-NAME-{i:03}","bio":"hi"}}"#);
        let r = d.set_profile(p.as_bytes()).await;
        (d, r.is_ok())
    })
    .await;
    rep.time("1b_profiles", t);
    let pok = res.iter().filter(|(_, ok)| *ok).count();
    rep.check("가입", "R2", "프로필(이름) 올리기", pok == n, format!("{pok}/{n}"));

    // ===== 2. 1:1 chats: person i with person i+n/2, 5 messages each way =====
    let half = n / 2;
    let t = Instant::now();
    let pairs: Vec<usize> = (0..half).collect();
    let nm = Rc::new(names.clone());
    let res = par(&mut w, &pairs, |i, mut d| {
        let nm = nm.clone();
        async move {
            let r = async {
                let c = d.create_chat().await?;
                d.add(&c, &[nm[i + half].as_str()]).await?;
                Ok::<_, burumy_mls::Error>(c)
            }
            .await;
            (d, r)
        }
    })
    .await;
    let mut dm: HashMap<usize, String> = HashMap::new();
    let mut dm_err = 0;
    for (i, r) in res {
        match r {
            Ok(c) => {
                dm.insert(i, c);
            }
            Err(e) => {
                dm_err += 1;
                eprintln!("1:1 {i}: {e:?}");
            }
        }
    }
    settle(&mut w, &everyone, 2).await;
    // The other side finds the chat id from its Joined event.
    let mut chat_of: HashMap<(usize, String), String> = HashMap::new();
    for (&a, c) in &dm {
        chat_of.insert((a, c.clone()), c.clone());
    }
    let mut expect: HashMap<usize, HashSet<String>> = HashMap::new();
    let dm2 = Rc::new(dm.clone());
    let both: Vec<usize> = (0..n).filter(|i| dm.contains_key(&(i % half))).collect();
    let res = par(&mut w, &both, |i, mut d| {
        let dm2 = dm2.clone();
        async move {
            let a = i % half;
            let c = dm2[&a].clone();
            let mut sent = vec![];
            for k in 0..5 {
                let tag = format!("DM|{i}|{k}|SECRET-TEXT-DM-{i}-{k}");
                if d.send(&c, "m.room.message", &text(&tag)).await.is_ok() {
                    sent.push(tag);
                }
            }
            let _ = d.typing(&c, true).await;
            (d, sent)
        }
    })
    .await;
    let mut dm_sent = 0;
    for (i, sent) in res {
        let other = if i < half { i + half } else { i - half };
        dm_sent += sent.len();
        expect.entry(other).or_default().extend(sent);
    }
    let errs = settle(&mut w, &everyone, 4).await;
    rep.time("2_dm", t);
    let (want, missing, dup, extra) = tally(&w, &expect, "DM|");
    rep.check(
        "1:1 대화",
        "R3",
        &format!("{half}쌍이 서로 5개씩 주고받기"),
        dm_err == 0 && missing == 0 && dup == 0 && extra == 0,
        format!("방 만들기 실패 {dm_err}, 보낸 {dm_sent}, 받아야 할 {want}, 못 받음 {missing}, 두 번 받음 {dup}, 엉뚱한 사람이 받음 {extra}, 동기화 오류 {errs}"),
    );

    // ===== 3. groups: 20 groups of 12, offline people catch up later =====
    let t = Instant::now();
    let groups = (n / 15).min(20);
    let offline: HashSet<usize> = (0..n).filter(|i| i % 10 == 7).collect(); // 10% phones off
    let mut gmembers: Vec<Vec<usize>> = vec![];
    for g in 0..groups {
        let admin = g * 15;
        let mut m = vec![admin];
        for k in 1..12 {
            m.push((admin + k * 7 + g) % n);
        }
        m.sort();
        m.dedup();
        // Admin first, so [1] (leaves) and [2] (removed) are never the admin.
        m.retain(|&x| x != admin);
        m.insert(0, admin);
        gmembers.push(m);
    }
    let gm = Rc::new(gmembers.clone());
    let admins: Vec<usize> = (0..groups).map(|g| g * 15).collect();
    let res = par(&mut w, &admins, |i, mut d| {
        let gm = gm.clone();
        let nm = nm.clone();
        async move {
            let g = i / 15;
            let r = async {
                let c = d.create_chat().await?;
                d.send_state(&c, "m.room.name", "", format!(r#"{{"name":"GROUP-NAME-{g}"}}"#).as_bytes()).await?;
                let others: Vec<&str> = gm[g].iter().filter(|&&x| x != i).map(|&x| nm[x].as_str()).collect();
                d.add(&c, &others).await?;
                Ok::<_, burumy_mls::Error>(c)
            }
            .await;
            (d, r)
        }
    })
    .await;
    let mut gchat: Vec<Option<String>> = vec![None; groups];
    let mut g_err = 0;
    for (i, r) in res {
        match r {
            Ok(c) => gchat[i / 15] = Some(c),
            Err(e) => {
                g_err += 1;
                eprintln!("group {}: {e:?}", i / 15);
            }
        }
    }
    let online: Vec<usize> = (0..n).filter(|i| !offline.contains(i)).collect();
    settle(&mut w, &online, 2).await;
    // Every online member sends 2 messages in each of their groups.
    let gc = Rc::new(gchat.clone());
    let res = par(&mut w, &online, |i, mut d| {
        let gm = gm.clone();
        let gc = gc.clone();
        async move {
            let mut sent = vec![];
            for (g, m) in gm.iter().enumerate() {
                if !m.contains(&i) {
                    continue;
                }
                let Some(c) = &gc[g] else { continue };
                for k in 0..2 {
                    let tag = format!("GRP|{g}|{i}|{k}|SECRET-TEXT-GROUP");
                    match d.send(c, "m.room.message", &text(&tag)).await {
                        Ok(_) => sent.push((g, tag)),
                        Err(e) => eprintln!("group send {i}->{g}: {e:?}"),
                    }
                }
            }
            (d, sent)
        }
    })
    .await;
    let mut g_sent = 0;
    for (i, sent) in res {
        for (g, tag) in sent {
            g_sent += 1;
            for &m in &gmembers[g] {
                if m != i {
                    expect.entry(m).or_default().insert(tag.clone());
                }
            }
        }
    }
    settle(&mut w, &online, 4).await;
    let (want_on, missing_on, ..) = {
        let only_on: HashMap<usize, HashSet<String>> =
            expect.iter().filter(|(i, _)| !offline.contains(i)).map(|(i, s)| (*i, s.iter().filter(|t| t.starts_with("GRP|")).cloned().collect())).collect();
        tally(&w, &only_on, "GRP|")
    };
    // Offline phones come back.
    let off: Vec<usize> = offline.iter().copied().collect();
    let t2 = Instant::now();
    settle(&mut w, &off, 4).await;
    rep.time("3b_offline_catch_up", t2);
    let only_grp: HashMap<usize, HashSet<String>> =
        expect.iter().map(|(i, s)| (*i, s.iter().filter(|t| t.starts_with("GRP|")).cloned().collect())).collect();
    let (want, missing, dup, extra) = tally(&w, &only_grp, "GRP|");
    rep.time("3_groups", t);
    rep.check(
        "단체방",
        "R4",
        &format!("{groups}개 단체방(12명) + 10% 폰 꺼짐"),
        g_err == 0 && missing == 0 && dup == 0 && extra == 0,
        format!(
            "방 실패 {g_err}, 보낸 {g_sent}, 켜진 폰이 받아야 할 {want_on} 중 못 받음 {missing_on}; 꺼졌던 폰 포함 전체 {want} 중 못 받음 {missing}, 두 번 {dup}, 엉뚱한 사람 {extra}"
        ),
    );
    let off_missing: usize = off
        .iter()
        .map(|i| only_grp.get(i).map(|s| s.iter().filter(|t| !w.got[*i].contains_key(*t)).count()).unwrap_or(0))
        .sum();
    rep.check("단체방", "R5", "폰이 꺼졌다 켜진 사람도 빠짐없이 받음", off_missing == 0, format!("꺼졌던 {}명, 못 받은 메시지 {off_missing}", off.len()));

    // ===== 4. leave / remove / re-add =====
    let t = Instant::now();
    // In every group: member #1 leaves, admin removes member #2.
    let mut left: Vec<(usize, usize)> = vec![]; // (group, person)
    let leavers: Vec<usize> = (0..groups).filter(|&g| gchat[g].is_some()).map(|g| gmembers[g][1]).collect();
    let lv_groups: HashMap<usize, Vec<usize>> = {
        let mut m: HashMap<usize, Vec<usize>> = HashMap::new();
        for g in 0..groups {
            if gchat[g].is_some() {
                m.entry(gmembers[g][1]).or_default().push(g);
            }
        }
        m
    };
    let lvg = Rc::new(lv_groups.clone());
    let res = par(&mut w, &leavers.iter().copied().collect::<HashSet<_>>().into_iter().collect::<Vec<_>>(), |i, mut d| {
        let lvg = lvg.clone();
        let gc = gc.clone();
        async move {
            let mut ok = vec![];
            for &g in &lvg[&i] {
                if let Some(c) = &gc[g] {
                    ok.push((g, d.leave(c).await.is_ok()));
                }
            }
            (d, ok)
        }
    })
    .await;
    let mut leave_err = 0;
    for (i, r) in res {
        for (g, ok) in r {
            if ok {
                left.push((g, i));
            } else {
                leave_err += 1;
            }
        }
    }
    settle(&mut w, &everyone, 2).await;
    let res = par(&mut w, &admins, |i, mut d| {
        let gm = gm.clone();
        let gc = gc.clone();
        let nm = nm.clone();
        async move {
            let g = i / 15;
            let Some(c) = &gc[g] else { return (d, None) };
            let victim = gm[g][2];
            let r = d.remove(c, &nm[victim]).await;
            if let Err(e) = &r {
                eprintln!("remove in {g}: {e:?}");
            }
            (d, Some((g, victim, r.is_ok())))
        }
    })
    .await;
    let mut remove_err = 0;
    for (_, r) in res.into_iter() {
        if let Some((g, v, ok)) = r {
            if ok {
                left.push((g, v));
            } else {
                remove_err += 1;
            }
        }
    }
    settle(&mut w, &everyone, 3).await;
    // Now everyone still in sends one more message; the gone ones must not get it.
    let gone: Rc<HashSet<(usize, usize)>> = Rc::new(left.iter().copied().collect());
    let res = par(&mut w, &admins, |i, mut d| {
        let gc = gc.clone();
        async move {
            let g = i / 15;
            let Some(c) = &gc[g] else { return (d, None) };
            let tag = format!("AFTER|{g}|SECRET-AFTER-LEAVE");
            let r = d.send(c, "m.room.message", &text(&tag)).await;
            (d, r.ok().map(|_| (g, tag)))
        }
    })
    .await;
    let mut after_expect: HashMap<usize, HashSet<String>> = HashMap::new();
    for (i, r) in res {
        if let Some((g, tag)) = r {
            for &m in &gmembers[g] {
                if m != i && !gone.contains(&(g, m)) {
                    after_expect.entry(m).or_default().insert(tag.clone());
                }
            }
        }
    }
    settle(&mut w, &everyone, 4).await;
    let (want, missing, dup, extra) = tally(&w, &after_expect, "AFTER|");
    for (m, tags) in &after_expect {
        for t in tags {
            if !w.got[*m].contains_key(t) {
                let g: usize = t.split('|').nth(1).unwrap().parse().unwrap();
                let c = gchat[g].as_ref().unwrap();
                let ep = |i: usize| w.devs[i].as_ref().and_then(|d| d.epoch(c).ok());
                let errs: Vec<String> = w.events[*m].iter().filter_map(|e| match e { Event::RuleBroken { what, by, .. } => Some(format!("rule:{by}:{what}")), Event::IdentityProblem { member, .. } => Some(format!("idp:{member}")), _ => None }).collect();
                eprintln!("  MISS {t} at {m} (offline {}): epoch member {:?} admin {:?} members-ok {} events {:?}", offline.contains(m), ep(*m), ep(g * 15), w.devs[*m].as_ref().unwrap().members(c).is_ok(), errs);
            }
        }
    }
    rep.check(
        "들어가고 나가기",
        "R6",
        "나간 사람 · 내보낸 사람은 새 메시지를 못 받음",
        leave_err == 0 && remove_err == 0 && extra == 0 && missing == 0 && dup == 0,
        format!("나가기 실패 {leave_err}, 내보내기 실패 {remove_err}, 남은 사람 받아야 할 {want} 중 못 받음 {missing}, 두 번 {dup}, 나간·쫓겨난 사람이 받음 {extra}"),
    );
    // Re-add the removed person.
    let res = par(&mut w, &admins, |i, mut d| {
        let gm = gm.clone();
        let gc = gc.clone();
        let nm = nm.clone();
        async move {
            let g = i / 15;
            let Some(c) = &gc[g] else { return (d, true) };
            let r = d.add(c, &[nm[gm[g][2]].as_str()]).await;
            if let Err(e) = &r {
                eprintln!("re-add in {g}: {e:?}");
            }
            (d, r.is_ok())
        }
    })
    .await;
    let readd_ok = res.iter().filter(|(_, ok)| *ok).count();
    settle(&mut w, &everyone, 3).await;
    rep.check("들어가고 나가기", "R7", "내보낸 사람 다시 초대", readd_ok == admins.len(), format!("{readd_ok}/{} 성공", admins.len()));
    rep.time("4_leave_remove", t);

    // ===== 5. photos =====
    let t = Instant::now();
    let senders: Vec<usize> = (0..half.min(60)).collect();
    let res = par(&mut w, &senders, |i, mut d| {
        let dm2 = dm2.clone();
        async move {
            let Some(c) = dm2.get(&i).cloned() else { return (d, None) };
            // A "photo": 200 KB - 2.2 MB of bytes with a marker inside.
            let size = 200_000 + (i % 11) * 200_000;
            let mut photo: Vec<u8> = (0..size).map(|k| ((k * 31 + i * 7) % 251) as u8).collect();
            photo[..20].copy_from_slice(b"PHOTO-MARKER-SECRET!");
            let r = async {
                let m = d.upload(&photo).await?;
                let body = serde_json::to_vec(&serde_json::json!({ "msgtype": "m.image", "body": format!("IMG|{i}"), "ref": m })).unwrap();
                d.send(&c, "m.room.message", &body).await?;
                Ok::<_, burumy_mls::Error>(())
            }
            .await;
            if let Err(e) = &r {
                eprintln!("photo {i}: {e:?}");
            }
            (d, r.ok().map(|_| photo.len()))
        }
    })
    .await;
    let up_ok = res.iter().filter(|(_, r)| r.is_some()).count();
    let up_bytes: usize = res.iter().filter_map(|(_, r)| *r).sum();
    rep.time("5a_photo_upload", t);
    settle(&mut w, &everyone, 3).await;
    let receivers: Vec<usize> = senders.iter().map(|i| i + half).collect();
    let t2 = Instant::now();
    let res = par(&mut w, &receivers, |i, mut d| async move {
        let _ = &mut d;
        (d, i)
    })
    .await;
    drop(res);
    // Find the image refs each receiver got and download them.
    let mut refs: HashMap<usize, MediaRef> = HashMap::new();
    for &r in &receivers {
        for e in &w.events[r] {
            if let Event::Message { body, .. } = e
                && let Ok(v) = serde_json::from_slice::<serde_json::Value>(body)
                && v.get("msgtype").and_then(|m| m.as_str()) == Some("m.image")
                && let Some(m) = v.get("ref").and_then(|m| serde_json::from_value::<MediaRef>(m.clone()).ok())
            {
                refs.insert(r, m);
            }
        }
    }
    let rr = Rc::new(refs.clone());
    let res = par(&mut w, &receivers, |i, d| {
        let rr = rr.clone();
        async move {
            let Some(m) = rr.get(&i) else { return (d, Err("no photo message".to_string())) };
            let r = d.download(m).await;
            let ok = match r {
                Ok(b) => {
                    let sender = i - half;
                    let size = 200_000 + (sender % 11) * 200_000;
                    if b.len() == size && &b[..20] == b"PHOTO-MARKER-SECRET!" { Ok(()) } else { Err(format!("wrong bytes ({} B)", b.len())) }
                }
                Err(e) => Err(format!("{e:?}")),
            };
            (d, ok)
        }
    })
    .await;
    let down_ok = res.iter().filter(|(_, r)| r.is_ok()).count();
    for (i, r) in &res {
        if let Err(e) = r {
            eprintln!("download at {i}: {e}");
        }
    }
    rep.time("5b_photo_download", t2);
    rep.check(
        "사진",
        "R8",
        &format!("{}명이 사진 보내고 상대가 받기", senders.len()),
        up_ok == senders.len() && down_ok == senders.len(),
        format!("올리기 {up_ok}/{}, 받아서 내용 일치 {down_ok}/{}, 총 {:.1} MB", senders.len(), senders.len(), up_bytes as f64 / 1e6),
    );

    // ===== 6. delete for everyone =====
    let deleters: Vec<usize> = (0..half.min(30)).collect();
    let res = par(&mut w, &deleters, |i, mut d| {
        let dm2 = dm2.clone();
        async move {
            let Some(c) = dm2.get(&i).cloned() else { return (d, false) };
            let r = async {
                let id = d.send(&c, "m.room.message", &text(&format!("DEL|{i}|DELETE-ME-SECRET"))).await?;
                d.redact(&c, &id).await?;
                Ok::<_, burumy_mls::Error>(())
            }
            .await;
            (d, r.is_ok())
        }
    })
    .await;
    let del_ok = res.iter().filter(|(_, ok)| *ok).count();
    settle(&mut w, &everyone, 3).await;
    let mut redacted_seen = 0;
    let mut still_in_history = 0;
    for &i in &deleters {
        let other = i + half;
        if w.events[other].iter().any(|e| matches!(e, Event::Redacted { .. })) {
            redacted_seen += 1;
        }
        if let (Some(d), Some(c)) = (w.devs[other].as_ref(), dm.get(&i))
            && let Ok(h) = d.history(c, i64::MAX, 500)
            && h.iter().any(|m| String::from_utf8_lossy(&m.body).contains("DELETE-ME-SECRET"))
        {
            still_in_history += 1;
        }
    }
    rep.check(
        "삭제",
        "R9",
        "모두에게서 삭제",
        del_ok == deleters.len() && redacted_seen == deleters.len() && still_in_history == 0,
        format!("삭제 {del_ok}/{}, 상대 폰에서 지워짐 {redacted_seen}/{}, 기록에 남음 {still_in_history}", deleters.len(), deleters.len()),
    );

    // ===== 7. a channel with many followers =====
    let t = Instant::now();
    let owner = 0usize;
    let mut od = w.devs[owner].take().unwrap();
    let admin_chat = od.create_channel().await.unwrap();
    let link = od.channel_link(&admin_chat).unwrap();
    w.devs[owner] = Some(od);
    let followers: Vec<usize> = (1..n).filter(|i| i % 3 != 0).collect();
    let lk = Rc::new(link.clone());
    let res = par(&mut w, &followers, |_, mut d| {
        let lk = lk.clone();
        async move {
            let r = d.follow(&lk);
            (d, r.ok())
        }
    })
    .await;
    let chan: Option<String> = res.iter().find_map(|(_, c)| c.clone());
    let mut od = w.devs[owner].take().unwrap();
    let mut posted = 0;
    for k in 0..5 {
        if od.channel_post(&admin_chat, "m.room.message", &text(&format!("CH|{k}|CHANNEL-POST-SECRET"))).await.is_ok() {
            posted += 1;
        }
    }
    w.devs[owner] = Some(od);
    settle(&mut w, &followers, 2).await;
    let mut ch_got = 0;
    let mut ch_extra = 0;
    for i in 0..n {
        let c = w.events[i].iter().filter(|e| matches!(e, Event::ChannelPost { .. })).count();
        if followers.contains(&i) {
            if c == 5 {
                ch_got += 1;
            }
        } else if c > 0 {
            ch_extra += 1;
        }
    }
    // Views, reactions, comments.
    let ch2 = Rc::new(chan.clone().unwrap_or_default());
    let res = par(&mut w, &followers, |i, d| {
        let ch2 = ch2.clone();
        async move {
            let a = d.channel_view(&ch2, 1).await.is_ok();
            let b = if i % 2 == 0 { d.channel_react(&ch2, 1, Some("👍")).await.is_ok() } else { true };
            let c = if i % 10 == 1 { d.channel_comment(&ch2, 1, &format!("COMMENT-SECRET-{i}")).await.is_ok() } else { true };
            (d, a && b && c)
        }
    })
    .await;
    let act_ok = res.iter().filter(|(_, ok)| *ok).count();
    let od = w.devs[owner].take().unwrap();
    let stats = od.channel_stats(&ch2, &[1]).await;
    w.devs[owner] = Some(od);
    let (views, reacts) = stats.as_ref().ok().and_then(|s| s.first()).map(|s| (s.views, s.total)).unwrap_or((0, 0));
    rep.time("7_channel", t);
    rep.check(
        "채널",
        "R10",
        &format!("채널 구독자 {}명, 글 5개", followers.len()),
        posted == 5 && ch_got == followers.len() && ch_extra == 0 && act_ok == followers.len(),
        format!("5개 모두 받은 구독자 {ch_got}/{}, 구독 안 한 사람이 받음 {ch_extra}, 조회·반응·댓글 성공 {act_ok}, 조회수 {views}, 반응 {reacts}", followers.len()),
    );

    // ===== 8. server crash in the middle of sending =====
    let t = Instant::now();
    let crashers: Vec<usize> = (0..half).collect();
    let res = par(&mut w, &crashers, |i, mut d| {
        let dm2 = dm2.clone();
        async move {
            let Some(c) = dm2.get(&i).cloned() else { return (d, None) };
            let tag = format!("CRASH|{i}|SECRET-CRASH");
            let r = d.send(&c, "m.room.message", &text(&tag)).await;
            (d, r.ok().map(|_| tag))
        }
    })
    .await;
    let mut crash_expect: HashMap<usize, HashSet<String>> = HashMap::new();
    for (i, r) in res {
        if let Some(tag) = r {
            crash_expect.entry(i + half).or_default().insert(tag);
        }
    }
    srv.crash_and_restart();
    // Messages sent while the server is down wait in the outbox.
    srv.stop();
    let res = par(&mut w, &crashers, |i, mut d| {
        let dm2 = dm2.clone();
        async move {
            let Some(c) = dm2.get(&i).cloned() else { return (d, None) };
            let tag = format!("CRASH2|{i}|SECRET-WHILE-DOWN");
            let r = d.send(&c, "m.room.message", &text(&tag)).await;
            (d, Some((tag, r.is_ok())))
        }
    })
    .await;
    srv.start();
    for (i, r) in res {
        if let Some((tag, _)) = r {
            crash_expect.entry(i + half).or_default().insert(tag);
        }
    }
    settle(&mut w, &everyone, 4).await;
    let (want, missing, dup, _) = tally(&w, &crash_expect, "CRASH");
    rep.time("8_crash", t);
    rep.check(
        "서버 장애",
        "R11",
        "서버가 갑자기 꺼졌다 켜져도 메시지 안 잃음 (꺼진 동안 보낸 것 포함)",
        missing == 0 && dup == 0,
        format!("받아야 할 {want}, 못 받음 {missing}, 두 번 {dup}"),
    );

    // ===== 9. big group: how many people can one group hold? =====
    let t = Instant::now();
    let big_owner = n - 1;
    let mut bd = w.devs[big_owner].take().unwrap();
    let big = bd.create_chat().await.unwrap();
    let mut in_big = vec![big_owner];
    let mut big_fail: Option<String> = None;
    let mut big_days = 1u32;
    let mut next = 0usize;
    w.devs[big_owner] = Some(bd);
    // Add 20 at a time (all at once fails past ~40: see big_group_limit),
    // checking after each step that the new people really got in.
    while next < n - 1 {
        let add: Vec<usize> = (next..(next + 20).min(n - 1)).collect();
        let who: Vec<&str> = add.iter().map(|&i| names[i].as_str()).collect();
        let mut bd = w.devs[big_owner].take().unwrap();
        let mut r = bd.add(&big, &who).await;
        // 하루 초대 200명: past that the admin goes on "the next day" (the
        // server forgets today's counts on restart, as with sign-ups).
        if matches!(&r, Err(burumy_mls::Error::Other(m)) if *m == burumy_mls::invites::INVITES_USED_UP) {
            big_days += 1;
            eprintln!("  big group: invites used up at {} -> next day", in_big.len());
            srv.crash_and_restart();
            // The server just came back: a call may hit it while it starts.
            for _ in 0..5 {
                r = bd.add(&big, &who).await;
                if !matches!(&r, Err(burumy_mls::Error::Ds(e)) if e.code == 0) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }
        w.devs[big_owner] = Some(bd);
        if let Err(e) = r {
            big_fail = Some(format!("{}명에서 {}명 더 넣기 실패: {e:?}", in_big.len(), add.len()));
            break;
        }
        for _ in 0..6 {
            settle(&mut w, &add, 1).await;
            if add.iter().all(|&i| w.devs[i].as_ref().is_some_and(|d| d.members(&big).is_ok())) {
                break;
            }
        }
        let got_in = add.iter().filter(|&&i| w.devs[i].as_ref().is_some_and(|d| d.members(&big).is_ok())).count();
        eprintln!("  big group: {} + {} -> {got_in} got in", in_big.len(), add.len());
        if got_in < add.len() {
            big_fail = Some(format!("{}명인 방에 {}명 더 넣었는데 {got_in}명만 들어옴 (넣은 사람 폰에는 '성공'으로 보임)", in_big.len(), add.len()));
            in_big.extend(add.iter().filter(|&&i| w.devs[i].as_ref().is_some_and(|d| d.members(&big).is_ok())));
            break;
        }
        in_big.extend(&add);
        next += add.len();
        // Members already in catch up with the change.
        let old: Vec<usize> = in_big.clone();
        settle(&mut w, &old, 1).await;
    }
    let bd = w.devs[big_owner].take().unwrap();
    w.devs[big_owner] = Some(bd);
    settle(&mut w, &in_big, 3).await;
    let joined_big = in_big.iter().filter(|&&i| w.devs[i].as_ref().is_some_and(|d| d.members(&big).is_ok())).count();
    // 10 people speak.
    let speakers: Vec<usize> = in_big.iter().copied().take(10).collect();
    let bg = Rc::new(big.clone());
    let ts = Instant::now();
    let res = par(&mut w, &speakers, |i, mut d| {
        let bg = bg.clone();
        async move {
            let tag = format!("BIG|{i}|SECRET-BIG");
            let r = d.send(&bg, "m.room.message", &text(&tag)).await;
            if let Err(e) = &r {
                eprintln!("big send {i}: {e:?}");
            }
            (d, r.ok().map(|_| tag))
        }
    })
    .await;
    rep.time("9b_big_group_10_sends", ts);
    let mut big_expect: HashMap<usize, HashSet<String>> = HashMap::new();
    for (i, r) in res {
        if let Some(tag) = r {
            for &m in &in_big {
                if m != i {
                    big_expect.entry(m).or_default().insert(tag.clone());
                }
            }
        }
    }
    for _ in 0..8 {
        settle(&mut w, &in_big, 1).await;
        if tally(&w, &big_expect, "BIG|").1 == 0 {
            break;
        }
    }
    let (want, missing, dup, extra) = tally(&w, &big_expect, "BIG|");
    rep.time("9_big_group", t);
    rep.num("big_group_members", in_big.len());
    rep.check(
        "큰 단체방",
        "R12",
        &format!("큰 단체방 {}명까지 늘리기", n),
        big_fail.is_none() && joined_big == in_big.len(),
        format!("방에 든 사람 {}명 (폰에 열린 방 {joined_big}), 초대한 날 {big_days}일 (하루 200명), {}", in_big.len(), big_fail.clone().unwrap_or_else(|| "실패 없음".into())),
    );
    rep.check(
        "큰 단체방",
        "R13",
        "큰 방에서 10명이 말하기",
        missing == 0 && dup == 0 && extra == 0,
        format!("받아야 할 {want}, 못 받음 {missing}, 두 번 {dup}, 엉뚱한 사람 {extra}"),
    );

    // ===== 10. bad users =====
    attacks(&mut srv, &mut w, &mut rep, &dm, &gchat, &gmembers, &dir).await;

    rep.time("total", all);
    // Final: everyone syncs so mailboxes are emptied (what is left = stuck).
    settle(&mut w, &everyone, 2).await;
    srv.stop();
    let out = serde_json::json!({ "people": n, "checks": rep.checks, "timings": rep.timings, "numbers": rep.numbers, "server_starts": srv.starts });
    let path = std::env::var("REALWORLD_OUT").unwrap_or_else(|_| dir.join("result.json").to_string_lossy().into());
    std::fs::write(&path, serde_json::to_vec_pretty(&out).unwrap()).unwrap();
    eprintln!("wrote {path}");
}

const SIGNUP_BATCH: usize = 60;

#[allow(clippy::too_many_arguments)]
async fn attacks(
    srv: &mut Srv,
    w: &mut World,
    rep: &mut Report,
    dm: &HashMap<usize, String>,
    gchat: &[Option<String>],
    gmembers: &[Vec<usize>],
    dir: &PathBuf,
) {
    let n = w.names.len();
    let half = n / 2;
    // A new hour for the bad users' sign-ups.
    srv.crash_and_restart();
    let url = srv.url.clone();
    let mk = |name: &str| {
        let name = name.to_string();
        let url = url.clone();
        async move { Device::create(&name, "phone", HttpDs::new(&url), Db::in_memory("pw").unwrap()).await }
    };

    // --- X: ID tricks (look-alike and held-back names) ---
    let victim = w.names[0].clone(); // e.g. minji.kim000
    let bare = victim.replace('.', "");
    let tries: Vec<(String, &str)> = vec![
        (victim.to_uppercase(), "대문자"),
        (bare.clone(), "점 빼기"),
        (victim.replace('.', "_"), "점을 _로"),
        (victim.replace('.', "-"), "점을 -로"),
        (victim.replace('i', "1"), "i를 1로"),
        (victim.replace('m', "rn"), "m을 rn으로"),
        (victim.replace("kim", "kirn"), "m을 rn으로 (뒤)"),
        ("burumy_help".into(), "회사 이름"),
        ("bur.umy".into(), "회사 이름 사이 점"),
        ("adm1n".into(), "admin 숫자 바꿈"),
        ("supp0rt".into(), "support 숫자 바꿈"),
        ("minjі.kim".into(), "키릴 문자 і"),
        ("x".into(), "한 글자"),
    ];
    let mut ids_taken = vec![];
    for (id, what) in &tries {
        let r = mk(id).await;
        let ok = r.is_ok();
        eprintln!("  id try {id} ({what}): {}", if ok { "TAKEN (allowed)" } else { "refused" });
        ids_taken.push(serde_json::json!({ "id": id, "what": what, "allowed": ok }));
    }
    rep.num("id_tries", serde_json::Value::Array(ids_taken.clone()));
    let lookalike_allowed: Vec<String> = ids_taken
        .iter()
        .filter(|v| v["allowed"].as_bool() == Some(true))
        .map(|v| format!("{} ({})", v["id"].as_str().unwrap(), v["what"].as_str().unwrap()))
        .collect();
    rep.check(
        "가짜 신분",
        "X1",
        &format!("'{victim}'과 헷갈리는 아이디 · 회사 이름 막기"),
        lookalike_allowed.is_empty(),
        if lookalike_allowed.is_empty() { "모두 막힘".into() } else { format!("통과됨: {}", lookalike_allowed.join(", ")) },
    );

    // --- mass sign-up from one address (through a proxy like Caddy) ---
    srv.crash_and_restart();
    let p1 = xff_proxy(srv.port, "203.0.113.7".into()).await;
    let mut one_addr = 0;
    for k in 0..20 {
        if Device::create(&format!("bot.spam{k:02}"), "phone", HttpDs::new(&p1), Db::in_memory("pw").unwrap()).await.is_ok() {
            one_addr += 1;
        }
    }
    rep.check("계정 대량 생성", "M1", "한 주소에서 20개 만들기", one_addr <= 5, format!("{one_addr}/20 만들어짐 (한도 5)"));
    // 12 addresses x 5 = the whole hour's 60: then a real newcomer is refused.
    let mut many = 0;
    for a in 0..12 {
        let p = xff_proxy(srv.port, format!("198.51.100.{a}")).await;
        for k in 0..5 {
            if Device::create(&format!("bot.a{a:02}k{k}"), "phone", HttpDs::new(&p), Db::in_memory("pw").unwrap()).await.is_ok() {
                many += 1;
            }
        }
    }
    let pn = xff_proxy(srv.port, "192.0.2.50".into()).await;
    let newcomer = Device::create("real.newcomer", "phone", HttpDs::new(&pn), Db::in_memory("pw").unwrap()).await.is_ok();
    rep.check(
        "계정 대량 생성",
        "M2",
        "주소 12개로 한 시간 가입 한도를 다 써도 진짜 새 사람은 가입됨",
        newcomer,
        format!("나쁜 계정 {many}개 만들어짐, 그 뒤 진짜 새 사람 가입 = {newcomer} (막히면: 공격자가 매시간 모든 가입을 멈출 수 있음)"),
    );

    // From here the bad users need accounts: next "hour".
    srv.crash_and_restart();
    let url = srv.url.clone();
    let mut mal = Device::create("mallory.x", "phone", HttpDs::new(&url), Db::in_memory("pw").unwrap()).await.unwrap();
    for d in w.devs.iter_mut().flatten() {
        // phones keep their server address; nothing to do (same port)
        let _ = d;
    }

    // --- fake identity: take over someone's ID / add a phone to it ---
    let steal = Device::create(&victim, "phone", HttpDs::new(&url), Db::in_memory("pw").unwrap()).await;
    let steal2 = Device::create(&victim, "evil-laptop", HttpDs::new(&url), Db::in_memory("pw").unwrap()).await;
    rep.check(
        "가짜 신분",
        "F1",
        "남의 아이디로 가입 · 남의 계정에 내 기기 붙이기",
        steal.is_err() && steal2.is_err(),
        format!("같은 기기 이름 = {}, 새 기기 = {}", if steal.is_err() { "막힘" } else { "통과!" }, if steal2.is_err() { "막힘" } else { "통과!" }),
    );

    // --- fake member planted in a group (A2) ---
    let g0 = gchat.iter().position(|c| c.is_some()).unwrap();
    let gc0 = gchat[g0].clone().unwrap();
    let admin0 = g0 * 15;
    let target = w.names[5].clone();
    {
        let dir2 = dir.clone();
        let mut other = Srv::new(&dir2, "attacker-server");
        let _fake = Device::create(&target, "evil", HttpDs::new(&other.url), Db::in_memory("pw").unwrap()).await.unwrap();
        // Read the fake card straight from the attacker's own server.
        let card = attacker_claim(&other.url, &target).await;
        other.stop();
        // Mallory needs to be in the group: the admin adds her (she's a member, level 0).
        let mut ad = w.devs[admin0].take().unwrap();
        let _ = ad.add(&gc0, &["mallory.x"]).await;
        w.devs[admin0] = Some(ad);
        let idx: Vec<usize> = gmembers[g0].clone();
        settle(w, &idx, 2).await;
        sync_yes(&mut mal).await;
        let planted = match card {
            Some((kp, intro)) => mal.add_card_unchecked(&gc0, &format!("{target}/evil"), &kp, intro).await.is_ok(),
            None => false,
        };
        let before: Vec<usize> = idx.iter().map(|&i| w.events[i].len()).collect();
        settle(w, &idx, 3).await;
        sync_yes(&mut mal).await;
        let mut warned = 0;
        let mut trusted_fake = 0;
        let mut in_group = 0;
        for (k, &i) in idx.iter().enumerate() {
            if !w.devs[i].as_ref().is_some_and(|d| d.members(&gc0).is_ok()) {
                continue;
            }
            in_group += 1;
            let new = &w.events[i][before[k]..];
            if new.iter().any(|e| matches!(e, Event::IdentityProblem { .. } | Event::IdentityChanged { .. } | Event::RuleBroken { .. })) {
                warned += 1;
            }
            if let Some(d) = &w.devs[i]
                && d.members(&gc0).map(|m| m.iter().any(|x| x.ends_with("/evil"))).unwrap_or(false)
            {
                trusted_fake += 1;
            }
        }
        rep.check(
            "가짜 신분",
            "F2",
            "단체방에 가짜 '남의 기기' 몰래 넣기",
            !planted || warned == in_group,
            format!("넣기 시도 = {planted}, 방에 있는 폰 {in_group}대 중 빨간 경고(가짜 기기 표시) {warned}대, 가짜가 목록에 보이는 폰 {trusted_fake}"),
        );
    }

    // --- non-admin removes someone / raises own level / renames ---
    {
        let idx: Vec<usize> = gmembers[g0].clone();
        let victim_i = idx.iter().copied().find(|&i| i != admin0 && w.devs[i].as_ref().is_some_and(|d| d.members(&gc0).is_ok())).unwrap();
        let vname = w.names[victim_i].clone();
        let before: Vec<usize> = idx.iter().map(|&i| w.events[i].len()).collect();
        let r1 = mal.remove_unchecked(&gc0, &vname).await;
        settle(w, &idx, 3).await;
        let warned_p1 = idx.iter().enumerate().filter(|(k, i)| w.events[**i][before[*k]..].iter().any(|e| matches!(e, Event::RuleBroken { .. }))).count();
        sync_yes(&mut mal).await;
        let still = w.devs[admin0].as_ref().unwrap().members(&gc0).map(|m| m.iter().any(|x| x.starts_with(&format!("{vname}/")))).unwrap_or(false);
        let removed_victim = !w.devs[victim_i].as_ref().unwrap().members(&gc0).is_ok();
        let r2 = mal.propose_remove_for_test(&gc0, &vname).await;
        settle(w, &idx, 3).await;
        let still2 = w.devs[admin0].as_ref().unwrap().members(&gc0).map(|m| m.iter().any(|x| x.starts_with(&format!("{vname}/")))).unwrap_or(false);
        rep.check(
            "권한 넘기",
            "P1",
            "일반 멤버가 다른 사람 내보내기 (조작한 앱)",
            still && still2 && !removed_victim,
            format!("직접 내보내기(조작 앱) {:?} → 남아 있음 {still}, 규칙 위반 경고 본 폰 {warned_p1}; 제안 방식 {:?} → 남아 있음 {still2}", r1.is_ok(), r2.is_ok()),
        );
        let mut up = w.devs[admin0].as_ref().unwrap().levels(&gc0).unwrap();
        up.users.insert("mallory.x".into(), 100);
        let _ = mal.send_unchecked(&gc0, "m.room.power_levels", Some(""), &serde_json::to_vec(&up).unwrap()).await;
        let _ = mal.send_unchecked(&gc0, "m.room.name", Some(""), br#"{"name":"HACKED"}"#).await;
        settle(w, &idx, 3).await;
        let lvl = w.devs[admin0].as_ref().unwrap().levels(&gc0).unwrap().user("mallory.x");
        let name_hacked = idx.iter().filter(|&&i| {
            w.devs[i].as_ref().and_then(|d| d.state(&gc0, "m.room.name", "").ok().flatten()).is_some_and(|m| String::from_utf8_lossy(&m.body).contains("HACKED"))
        }).count();
        rep.check(
            "권한 넘기",
            "P2",
            "일반 멤버가 스스로 관리자 되기 · 방 이름 바꾸기",
            lvl < 50 && name_hacked == 0,
            format!("mallory 권한 {lvl} (관리자 100), 방 이름이 바뀐 폰 {name_hacked}"),
        );
    }

    // --- timestamp tampering ---
    {
        let idx: Vec<usize> = gmembers[g0].clone();
        let now = now_secs();
        // An ordinary member's phone (Mallory was just put out by the admin's phone).
        let ti = idx.iter().copied().find(|&i| i != admin0 && w.devs[i].as_ref().is_some_and(|d| d.members(&gc0).is_ok())).unwrap();
        let mut td = w.devs[ti].take().unwrap();
        let _ = td.send_at_for_test(&gc0, "m.room.message", &text("TS|past|SECRET"), now - 365 * 86400).await;
        let _ = td.send_at_for_test(&gc0, "m.room.message", &text("TS|future|SECRET"), now + 30 * 86400).await;
        w.devs[ti] = Some(td);
        let before: Vec<usize> = idx.iter().map(|&i| w.events[i].len()).collect();
        settle(w, &idx, 3).await;
        let mut bad = 0;
        let mut seen = 0;
        for (k, &i) in idx.iter().enumerate() {
            for e in &w.events[i][before[k]..] {
                if let Event::Message { body, ts, .. } = e
                    && body_tag(body).is_some_and(|t| t.starts_with("TS|"))
                {
                    seen += 1;
                    if ts.abs_diff(now) > 900 {
                        bad += 1;
                    }
                }
            }
        }
        rep.check("시간 조작", "T1", "1년 전 · 30일 뒤로 시간 속인 메시지", seen > 0 && bad == 0, format!("받은 {seen}개 중 속인 시간이 그대로 보인 것 {bad}"));
    }

    // --- eavesdropping ---
    {
        // E1: read someone's first-contact mailbox (its address is public).
        let vic = &w.names[1];
        let claim = raw_post(&url, "/v0/dir/claim", &serde_json::json!({ "user": vic })).await;
        let intro_qid = claim.1.get("devices").and_then(|d| d.get(0)).and_then(|d| d.get("intro")).and_then(|i| i.get("qid")).cloned();
        let fake_sig = base64_64zeros();
        let fetch = raw_post(&url, "/v0/queue/fetch", &serde_json::json!({ "qid": intro_qid, "after": 0, "ts": now_secs(), "sig": fake_sig })).await;
        // E2: removed member keeps syncing: gets nothing new (checked in R6 too).
        // E3: guess media ids.
        let mut guessed = 0;
        for k in 0..200u32 {
            let id = base64_32(k);
            let r = raw_post(&url, "/v0/blob/get", &serde_json::json!({ "id": id, "index": 0 })).await;
            if r.0 == 200 {
                guessed += 1;
            }
        }
        // E4: other people's profiles (sealed): readable as text?
        let prof = raw_post(&url, "/v0/profile/get", &serde_json::json!({ "user": w.names[2] })).await;
        let prof_plain = prof.1.to_string().contains("PROFILE-NAME");
        // E5: Mallory (not in their chat) tries every 1:1 message via her own phone: nothing.
        let ev = mal.sync().await.unwrap_or_default();
        let dm_leak = ev.iter().filter(|e| matches!(e, Event::Message { body, .. } if body_tag(body).is_some_and(|t| t.starts_with("DM|")))).count();
        rep.check(
            "엿보기",
            "E1",
            "남의 우편함 열기 · 사진 번호 찍기 · 프로필 읽기 · 남의 1:1 받기",
            fetch.0 == 403 && guessed == 0 && !prof_plain && dm_leak == 0,
            format!("남의 우편함 = HTTP {} , 사진 200번 찍어 맞춤 {guessed}, 프로필 글자 보임 {prof_plain}, 남의 1:1 받음 {dm_leak}", fetch.0),
        );
    }

    // --- drain someone's join cards so nobody can add them ---
    {
        let vic = w.names[3].clone();
        for _ in 0..120 {
            let _ = raw_post(&url, "/v0/dir/claim", &serde_json::json!({ "user": vic })).await;
        }
        let friend = 3 + half;
        let mut fd = w.devs[friend].take().unwrap();
        let r = async {
            let c = fd.create_chat().await?;
            fd.add(&c, &[vic.as_str()]).await?;
            Ok::<_, burumy_mls::Error>(c)
        }
        .await;
        w.devs[friend] = Some(fd);
        let added = r.is_ok();
        settle(w, &[3, friend], 3).await;
        let joined = r.as_ref().ok().is_some_and(|c| w.devs[3].as_ref().unwrap().members(c).is_ok());
        rep.check("방해", "D1", "남의 초대 카드를 120번 써 버리기 → 친구가 그 사람 추가", added && joined, format!("추가 {added}, 상대 폰에 방 생김 {joined}"));
    }

    // --- flood someone's first-contact mailbox ---
    {
        let vi = 4usize;
        let vic = w.names[vi].clone();
        let claim = raw_post(&url, "/v0/dir/claim", &serde_json::json!({ "user": vic })).await;
        let intro = claim.1["devices"][0]["intro"].clone();
        let junk = base64_bytes(&vec![0x41u8; MAX_BLOB - 1024]);
        let t = Instant::now();
        let mut stored = 0usize;
        let mut full_at = None;
        for k in 0..400 {
            let r = raw_post(&url, "/v0/send", &serde_json::json!({ "qid": intro["qid"], "token": intro["token"], "blob": junk })).await;
            if r.0 == 200 {
                stored += 1;
            } else {
                full_at = Some((k, r.0));
                break;
            }
        }
        let flood_secs = t.elapsed().as_secs_f64();
        // While full, a real friend tries to start a chat with the victim.
        let friend = vi + half + 1;
        let mut fd = w.devs[friend].take().unwrap();
        let r = async {
            let c = fd.create_chat().await?;
            fd.add(&c, &[vic.as_str()]).await?;
            Ok::<_, burumy_mls::Error>(c)
        }
        .await;
        w.devs[friend] = Some(fd);
        settle(w, &[friend], 1).await;
        // The victim's phone comes online: how long, does it work, does it get the invite?
        let t2 = Instant::now();
        let mut vd = w.devs[vi].take().unwrap();
        let mut sync_ok = true;
        for _ in 0..6 {
            if sync_yes(&mut vd).await.1 != 0 {
                sync_ok = false;
            }
        }
        w.devs[vi] = Some(vd);
        let joined_before_retry = r.as_ref().ok().is_some_and(|c| w.devs[vi].as_ref().unwrap().members(c).is_ok());
        // The friend's phone retries its waiting letter; the victim syncs again.
        settle(w, &[friend, vi], 3).await;
        let joined_now = r.as_ref().ok().is_some_and(|c| w.devs[vi].as_ref().unwrap().members(c).is_ok());
        let again = raw_post(&url, "/v0/send", &serde_json::json!({ "qid": intro["qid"], "token": intro["token"], "blob": junk })).await.0;
        rep.num("d2_joined_before_friend_retry", joined_before_retry);
        rep.num("d2_flood_again_after_clear_http", again);
        let victim_secs = t2.elapsed().as_secs_f64();
        rep.num("flood_mb", (stored * MAX_BLOB) as f64 / 1e6);
        rep.check(
            "방해",
            "D2",
            "모르는 사람이 남의 첫 연락 우편함을 쓰레기로 꽉 채우기",
            full_at.is_some() && sync_ok && r.is_ok() && joined_now,
            format!(
                "쓰레기 {stored}통 (~{:.0} MB, {flood_secs:.1}초) 뒤 막힘 {:?}; 그동안 친구의 새 대화 = {}, 피해자 폰 동기화 {victim_secs:.1}초 정상 {sync_ok}, 친구 방 들어감 {joined_now}",
                (stored * MAX_BLOB) as f64 / 1e6,
                full_at,
                if r.is_ok() { "보내짐" } else { "실패" }
            ),
        );
    }

    // --- fake view counts ---
    {
        let ch = w.devs[1].as_ref().unwrap().following().first().cloned();
        if let Some(ch) = ch {
            let feed = ch.clone();
            let before = w.devs[0].as_ref().unwrap().channel_stats(&feed, &[1]).await.ok().and_then(|s| s.first().map(|p| p.views)).unwrap_or(0);
            for _ in 0..1000 {
                let _ = raw_post_xff(&url, "203.0.113.99", "/v0/feed/view", &serde_json::json!({ "id": base64_bytes(&hex_decode(&feed)), "seq": 1 })).await;
            }
            let after = w.devs[0].as_ref().unwrap().channel_stats(&feed, &[1]).await.ok().and_then(|s| s.first().map(|p| p.views)).unwrap_or(0);
            rep.check("방해", "D3", "한 사람이 채널 조회수 1000번 올리기", after - before < 10, format!("조회수 {before} → {after}"));
        }
    }

    // --- junk sent into a chat: phones keep working ---
    {
        let vi = 6usize;
        let vic = w.names[vi].clone();
        let claim = raw_post(&url, "/v0/dir/claim", &serde_json::json!({ "user": vic })).await;
        let intro = claim.1["devices"][0]["intro"].clone();
        for k in 0..50u32 {
            let blob: Vec<u8> = (0..(1000 + k * 37)).map(|x| (x * 13 + k) as u8).collect();
            let _ = raw_post(&url, "/v0/send", &serde_json::json!({ "qid": intro["qid"], "token": intro["token"], "blob": base64_bytes(&blob) })).await;
        }
        let mut vd = w.devs[vi].take().unwrap();
        let r = vd.sync().await;
        let c = dm.get(&vi).cloned();
        let still = match &c {
            Some(c) => vd.send(c, "m.room.message", &text("JUNK|after|SECRET")).await.is_ok(),
            None => true,
        };
        w.devs[vi] = Some(vd);
        rep.check("방해", "D4", "망가진 봉투 50통 받은 폰이 계속 작동", r.is_ok() && still, format!("동기화 {}, 그 뒤 보내기 {still}", r.is_ok()));
    }
    // Mallory's phone kept for the record.
    drop(mal);
}

// ---------- raw HTTP for the attacker (no app, just requests) ----------

async fn raw_post(base: &str, path: &str, body: &serde_json::Value) -> (u16, serde_json::Value) {
    raw_post_h(base, "", path, body).await
}
/// As if through our proxy, which adds the caller's address.
async fn raw_post_xff(base: &str, ip: &str, path: &str, body: &serde_json::Value) -> (u16, serde_json::Value) {
    raw_post_h(base, &format!("X-Forwarded-For: {ip}\r\n"), path, body).await
}
async fn raw_post_h(base: &str, extra: &str, path: &str, body: &serde_json::Value) -> (u16, serde_json::Value) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let addr = base.trim_start_matches("http://").to_string();
    let b = serde_json::to_vec(body).unwrap();
    let Ok(mut s) = tokio::net::TcpStream::connect(&addr).await else { return (0, serde_json::Value::Null) };
    let head = format!("POST {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n", b.len());
    if s.write_all(head.as_bytes()).await.is_err() || s.write_all(&b).await.is_err() {
        return (0, serde_json::Value::Null);
    }
    let mut out = vec![];
    let _ = s.read_to_end(&mut out).await;
    let txt = String::from_utf8_lossy(&out).to_string();
    let code = txt.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    let body = txt.split("\r\n\r\n").nth(1).unwrap_or_default();
    (code, serde_json::from_str(body).unwrap_or(serde_json::Value::Null))
}

async fn attacker_claim(url: &str, user: &str) -> Option<(Vec<u8>, QueueRef)> {
    let r = raw_post(url, "/v0/dir/claim", &serde_json::json!({ "user": user })).await;
    let ok: ClaimOk = serde_json::from_value(r.1).ok()?;
    let d = ok.devices.into_iter().next()?;
    Some((d.key_package, d.intro))
}

fn base64_bytes(b: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(b)
}
fn base64_64zeros() -> String {
    base64_bytes(&[0u8; 64])
}
fn base64_32(k: u32) -> String {
    let mut v = [7u8; 32];
    v[..4].copy_from_slice(&k.to_be_bytes());
    base64_bytes(&v)
}
fn hex_decode(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).filter_map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

/// How big can a group get before new people stop getting in?
/// REALWORLD_BIG="40,45,50,..." sizes to try (each from a fresh group).
#[test]
#[ignore]
fn big_group_limit() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let ls = tokio::task::LocalSet::new();
    ls.block_on(&rt, async {
        let dir = PathBuf::from("/root/w/rwbig");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut srv = Srv::new(&dir, "big");
        let sizes: Vec<usize> = std::env::var("REALWORLD_BIG").unwrap_or("30,40,45,50,60".into()).split(',').map(|x| x.parse().unwrap()).collect();
        let max = *sizes.iter().max().unwrap();
        let mut devs: Vec<Dev> = vec![];
        for b in 0..max.div_ceil(SIGNUP_BATCH) {
            if b > 0 {
                srv.crash_and_restart();
            }
            for i in b * SIGNUP_BATCH..((b + 1) * SIGNUP_BATCH).min(max) {
                devs.push(Device::create(&person_name(i), "phone", HttpDs::new(&srv.url), Db::in_memory("pw").unwrap()).await.unwrap());
            }
        }
        for size in sizes {
            let c = devs[0].create_chat().await.unwrap();
            let who: Vec<String> = (1..size).map(person_name).collect();
            let who: Vec<&str> = who.iter().map(|s| s.as_str()).collect();
            let r = devs[0].add(&c, &who).await;
            let left = devs[0].unsent().len();
            let mut joined = 0;
            for d in devs[1..size].iter_mut() {
                let _ = sync_yes(d).await;
                if d.members(&c).is_ok() {
                    joined += 1;
                }
            }
            eprintln!("BIG size {size}: add = {:?}, waiting letters {left}, joined {joined}/{}", r.is_ok(), size - 1);
        }
        // Grow one by one from 40.
        let c = devs[0].create_chat().await.unwrap();
        let who: Vec<String> = (1..40).map(person_name).collect();
        let who: Vec<&str> = who.iter().map(|s| s.as_str()).collect();
        devs[0].add(&c, &who).await.unwrap();
        for d in devs[1..40].iter_mut() {
            let _ = sync_yes(d).await;
        }
        for k in 40..max {
            let nm = person_name(k);
            let r = devs[0].add(&c, &[nm.as_str()]).await;
            let _ = sync_yes(&mut devs[k]).await;
            eprintln!("GROW to {}: add {:?} joined {}", k + 1, r.is_ok(), devs[k].members(&c).is_ok());
            for d in devs[1..k].iter_mut() {
                let _ = d.sync().await;
            }
        }
    });
}

/// Members left behind after leave/remove (R6), small: G groups of 12
/// at the same time over HTTP.
#[test]
#[ignore]
fn leave_remove_keeps_everyone_in_step() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let ls = tokio::task::LocalSet::new();
    ls.block_on(&rt, async {
        let dir = PathBuf::from("/root/w/rwstep");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let srv = Srv::new(&dir, "s");
        let g: usize = std::env::var("G").ok().and_then(|v| v.parse().ok()).unwrap_or(4);
        let n = g * 12;
        let names: Vec<String> = (0..n).map(person_name).collect();
        let mut w = World { devs: (0..n).map(|_| None).collect(), names: names.clone(), got: vec![HashMap::new(); n], events: vec![vec![]; n] };
        for i in 0..n {
            let mut d = Device::create(&names[i], "phone", HttpDs::new(&srv.url), Db::in_memory("pw").unwrap()).await.unwrap();
            d.set_send_spread(burumy_mls::SPREAD_MS);
            w.devs[i] = Some(d);
        }
        let all: Vec<usize> = (0..n).collect();
        let admins: Vec<usize> = (0..g).map(|k| k * 12).collect();
        let nm = Rc::new(names.clone());
        let res = par(&mut w, &admins, |i, mut d| {
            let nm = nm.clone();
            async move {
                let c = d.create_chat().await.unwrap();
                let who: Vec<&str> = (i + 1..i + 12).map(|x| nm[x].as_str()).collect();
                d.add(&c, &who).await.unwrap();
                (d, c)
            }
        })
        .await;
        let mut chat = vec![String::new(); g];
        for (i, c) in res {
            chat[i / 12] = c;
        }
        let ch = Rc::new(chat.clone());
        settle(&mut w, &all, 3).await;
        par(&mut w, &all, |i, mut d| {
            let ch = ch.clone();
            async move {
                let _ = d.send(&ch[i / 12], "m.room.message", &text(&format!("G|{i}"))).await;
                (d, ())
            }
        })
        .await;
        settle(&mut w, &all, 4).await;
        let leavers: Vec<usize> = admins.iter().map(|a| a + 1).collect();
        par(&mut w, &leavers, |i, mut d| {
            let ch = ch.clone();
            async move {
                d.leave(&ch[i / 12]).await.unwrap();
                (d, ())
            }
        })
        .await;
        settle(&mut w, &all, 3).await;
        par(&mut w, &admins, |i, mut d| {
            let ch = ch.clone();
            let nm = nm.clone();
            async move {
                d.remove(&ch[i / 12], &nm[i + 2]).await.unwrap();
                (d, ())
            }
        })
        .await;
        settle(&mut w, &all, 4).await;
        let mut stuck = vec![];
        for k in 0..g {
            let ea = w.devs[k * 12].as_ref().unwrap().epoch(&chat[k]).ok();
            for i in k * 12 + 3..k * 12 + 12 {
                let e = w.devs[i].as_ref().unwrap().epoch(&chat[k]).ok();
                if e != ea {
                    stuck.push((i, e, ea, w.events[i].iter().filter(|e| !matches!(e, Event::Message { .. } | Event::ReadMark { .. } | Event::Typing { .. })).map(|e| format!("{e:?}").chars().take(80).collect::<String>()).collect::<Vec<_>>()));
                }
            }
        }
        eprintln!("STUCK {stuck:#?}");
        if !stuck.is_empty() {
            settle(&mut w, &all, 4).await;
            let still: Vec<usize> = stuck.iter().filter(|(i, ..)| w.devs[*i].as_ref().unwrap().epoch(&chat[*i / 12]).ok() != w.devs[*i / 12 * 12].as_ref().unwrap().epoch(&chat[*i / 12]).ok()).map(|x| x.0).collect();
            eprintln!("STILL STUCK after 4 more rounds: {still:?}");
            assert!(still.is_empty());
        }
    });
}
