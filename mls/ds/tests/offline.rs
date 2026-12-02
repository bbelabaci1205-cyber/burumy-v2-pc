// Power off, airplane mode, crashes in the middle of things
// (docs/DESIGN.md "Offline and crashes").
mod common;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::SeqCst};

use burumy_ds::Ds;
use burumy_mls::{Db, Device, DsApi, DsErr, Event};
use burumy_mls_proto::*;
use common::{Local, mem};

/// The network as a test controls it.
#[derive(Clone)]
struct Net {
    real: Local,
    /// Airplane mode: nothing reaches the server.
    down: Arc<AtomicBool>,
    /// The change counter takes the change, but the answer is lost
    /// (the phone dies / the network drops right then).
    lose_turn_answer: Arc<AtomicBool>,
    /// How many more envelopes get through before the network drops
    /// (negative = no limit).
    sends_left: Arc<AtomicI32>,
    /// The next mailbox written to becomes "full" (507) until cleared.
    fill_next: Arc<AtomicBool>,
    full: Arc<std::sync::Mutex<Option<Vec<u8>>>>,
}
impl Net {
    fn new(real: Local) -> Self {
        Net {
            real,
            down: Arc::new(AtomicBool::new(false)),
            lose_turn_answer: Arc::new(AtomicBool::new(false)),
            sends_left: Arc::new(AtomicI32::new(-1)),
            fill_next: Arc::new(AtomicBool::new(false)),
            full: Arc::default(),
        }
    }
    fn up(&self) -> Result<(), DsErr> {
        if self.down.load(SeqCst) { Err(DsErr { code: 0, epoch: None }) } else { Ok(()) }
    }
}
macro_rules! pass {
    ($($f:ident($t:ty) -> $o:ty;)*) => {
        $(async fn $f(&self, r: $t) -> Result<$o, DsErr> { self.up()?; self.real.$f(r).await })*
    };
}
impl DsApi for Net {
    pass! {
        create_queue(CreateQueue) -> CreateQueueOk;
        fetch(Fetch) -> FetchOk;
        ack(Ack) -> ();
        publish(Publish) -> ();
        claim(Claim) -> ClaimOk;
        unpublish(Unpublish) -> ();
        backup_put(BackupPut) -> ();
        backup_get(BackupGet) -> BackupGetOk;
        backup_delete(BackupDelete) -> ();
        seq_init(SeqInit) -> SeqOk;
        blob_create(BlobCreate) -> ();
        blob_put(BlobPut) -> ();
        blob_get(BlobGet) -> BlobGetOk;
        blob_have(BlobHave) -> BlobHaveOk;
        set_wake(QueueWake) -> ();
        profile_put(ProfilePut) -> ();
        profile_get(ProfileGet) -> ProfileGetOk;
        feed_create(FeedCreate) -> ();
        feed_post(FeedPost) -> ();
        feed_read(FeedRead) -> FetchOk;
        feed_view(FeedView) -> ();
        feed_react(FeedReact) -> ();
        feed_stats(FeedStats) -> FeedStatsOk;
        uik_get(UikGet) -> UikGetOk;
        report_put(ReportPut) -> ();
        id_token(IdToken) -> IdTokenOk;
        addr_put(AddrPut) -> ();
        addr_get(AddrGet) -> AddrGetOk;
        addr_del(AddrDel) -> ();
        addr_search(AddrSearch) -> AddrSearchOk;
        feed_comment(FeedComment) -> FeedCommentOk;
        feed_uncomment(FeedUncomment) -> ();
        feed_comments(FeedComments) -> FetchOk;
    }
    async fn send(&self, r: Send) -> Result<(), DsErr> {
        self.up()?;
        let left = self.sends_left.load(SeqCst);
        if left == 0 {
            return Err(DsErr { code: 0, epoch: None });
        }
        if left > 0 {
            self.sends_left.store(left - 1, SeqCst);
        }
        if self.fill_next.swap(false, SeqCst) {
            *self.full.lock().unwrap() = Some(r.qid.clone());
        }
        if self.full.lock().unwrap().as_ref() == Some(&r.qid) {
            return Err(DsErr { code: 507, epoch: None });
        }
        self.real.send(r).await
    }
    async fn seq_commit(&self, r: SeqCommit) -> Result<SeqOk, DsErr> {
        self.up()?;
        let ok = self.real.seq_commit(r).await?;
        if self.lose_turn_answer.load(SeqCst) {
            return Err(DsErr { code: 0, epoch: None });
        }
        Ok(ok)
    }
}

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("burumy-mls-offline-{}-{name}", std::process::id()));
    let _ = std::fs::remove_file(&d);
    d
}

fn bodies(ev: &[Event]) -> Vec<String> {
    ev.iter()
        .filter_map(|e| if let Event::Message { body, kind, .. } = e && kind == "text" { Some(String::from_utf8_lossy(body).into_owned()) } else { None })
        .collect()
}

/// A8: the server gave the turn, the phone died before telling anyone.
/// After a restart the change is finished, not forked.
#[tokio::test]
async fn change_finishes_after_a_crash() {
    let real = Local(Arc::new(Ds::new()));
    let net = Net::new(real.clone());
    let path = tmp("alice-a8.db");
    let mut a = Device::create("alice", "phone", net.clone(), Db::open(&path, "p").unwrap()).await.unwrap();
    let mut b = Device::create("bob", "phone", real.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", real.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    b.sync().await.unwrap();

    net.lose_turn_answer.store(true, SeqCst);
    assert!(a.add(&chat, &["carol"]).await.is_err());
    drop(a); // the phone dies here

    // Bob, meanwhile, can't change anything: the turn is taken.
    let mut a = Device::open(real.clone(), Db::open(&path, "p").unwrap()).unwrap().expect("saved phone");
    a.sync().await.unwrap();
    assert_eq!(a.members(&chat).unwrap(), vec!["alice/phone", "bob/phone", "carol/phone"]);
    assert!(c.sync().await.unwrap().iter().any(|e| matches!(e, Event::Joined { .. })));
    b.sync().await.unwrap();
    assert_eq!(b.members(&chat).unwrap(), vec!["alice/phone", "bob/phone", "carol/phone"]);

    // Everyone is on the same page: messages and further changes work.
    a.send(&chat, "text", b"after the crash").await.unwrap();
    assert_eq!(bodies(&b.sync().await.unwrap()), vec!["after the crash"]);
    assert_eq!(bodies(&c.sync().await.unwrap()), vec!["after the crash"]);
    a.remove(&chat, "carol").await.unwrap();
    b.sync().await.unwrap();
    assert_eq!(b.members(&chat).unwrap(), vec!["alice/phone", "bob/phone"]);
    b.send(&chat, "text", b"just us").await.unwrap();
    assert_eq!(bodies(&a.sync().await.unwrap()), vec!["just us"]);
}

/// A8 variant: the answer was lost but the phone stayed on; the next sync
/// (network back) finishes it, and a lost change that did NOT win is dropped.
#[tokio::test]
async fn lost_answer_then_network_back() {
    let real = Local(Arc::new(Ds::new()));
    let net = Net::new(real.clone());
    let mut a = Device::create("alice", "phone", net.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", real.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    b.sync().await.unwrap();

    // Asked while offline: the server never saw it.
    net.down.store(true, SeqCst);
    assert!(a.update_keys(&chat).await.is_err());
    // Bob changes the chat in the meantime and wins the turn.
    b.update_keys(&chat).await.unwrap();
    net.down.store(false, SeqCst);
    a.sync().await.unwrap(); // Alice's old attempt is dropped, Bob's taken.
    a.send(&chat, "text", b"still fine").await.unwrap();
    assert_eq!(bodies(&b.sync().await.unwrap()), vec!["still fine"]);
}

/// A4: airplane mode. The message waits as "sending" and goes out by
/// itself when the network is back.
#[tokio::test]
async fn airplane_mode_send() {
    let real = Local(Arc::new(Ds::new()));
    let net = Net::new(real.clone());
    let mut a = Device::create("alice", "phone", net.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", real.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    b.sync().await.unwrap();
    a.sync().await.unwrap();

    net.down.store(true, SeqCst);
    let id1 = a.send(&chat, "text", b"one").await.unwrap();
    let id2 = a.send(&chat, "text", b"two").await.unwrap();
    assert_eq!(a.unsent(), vec![(chat.clone(), id1), (chat.clone(), id2)]);
    assert!(a.sync().await.is_err());
    assert!(bodies(&b.sync().await.unwrap()).is_empty());

    net.down.store(false, SeqCst);
    a.sync().await.unwrap();
    assert!(a.unsent().is_empty());
    assert_eq!(bodies(&b.sync().await.unwrap()), vec!["one", "two"]);
}

/// A5: the phone dies halfway through handing a group message out. After
/// a restart the rest get it, nobody gets it twice.
#[tokio::test]
async fn half_sent_group_message() {
    let real = Local(Arc::new(Ds::new()));
    let net = Net::new(real.clone());
    let path = tmp("alice-a5.db");
    let mut a = Device::create("alice", "phone", net.clone(), Db::open(&path, "p").unwrap()).await.unwrap();
    let mut b = Device::create("bob", "phone", real.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", real.clone(), mem()).await.unwrap();
    let mut d = Device::create("dan", "phone", real.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob", "carol", "dan"]).await.unwrap();
    for p in [&mut b, &mut c, &mut d] {
        p.sync().await.unwrap();
    }
    a.sync().await.unwrap();

    net.sends_left.store(1, SeqCst);
    a.send(&chat, "text", b"hello all").await.unwrap();
    assert_eq!(a.unsent().len(), 1);
    drop(a);

    let mut a = Device::open(real.clone(), Db::open(&path, "p").unwrap()).unwrap().unwrap();
    assert_eq!(a.unsent().len(), 1);
    a.sync().await.unwrap();
    assert!(a.unsent().is_empty());
    for p in [&mut b, &mut c, &mut d] {
        assert_eq!(bodies(&p.sync().await.unwrap()), vec!["hello all"]);
        assert!(bodies(&p.sync().await.unwrap()).is_empty());
    }
}

/// C3: leaving (e.g. the delete password) in airplane mode. The chat is
/// gone from the phone at once; the others learn it once the network is back.
#[tokio::test]
async fn leave_while_offline() {
    let real = Local(Arc::new(Ds::new()));
    let net = Net::new(real.clone());
    let mut a = Device::create("alice", "phone", real.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", net.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    b.sync().await.unwrap();
    a.sync().await.unwrap();

    net.down.store(true, SeqCst);
    b.leave(&chat).await.unwrap();
    assert!(b.chats().is_empty());
    a.sync().await.unwrap();
    assert_eq!(a.members(&chat).unwrap(), vec!["alice/phone", "bob/phone"]);

    net.down.store(false, SeqCst);
    b.sync().await.unwrap();
    a.sync().await.unwrap();
    assert_eq!(a.members(&chat).unwrap(), vec!["alice/phone"]);
}

/// Step 13: someone filled Bob's mailbox. My letters to Carol still go;
/// Bob's wait and go once there is room again.
#[tokio::test]
async fn one_full_mailbox_doesnt_stop_the_rest() {
    let real = Local(Arc::new(Ds::new()));
    let net = Net::new(real.clone());
    let mut a = Device::create("alice", "phone", net.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", real.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", real.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob", "carol"]).await.unwrap();
    b.sync().await.unwrap();
    c.sync().await.unwrap();
    a.sync().await.unwrap();

    net.fill_next.store(true, SeqCst);
    a.send(&chat, "text", b"one").await.unwrap();
    a.send(&chat, "text", b"two").await.unwrap();
    let (got_b, got_c) = (bodies(&b.sync().await.unwrap()), bodies(&c.sync().await.unwrap()));
    // Whoever's mailbox was full got nothing; the other got both, in order.
    let (stuck, fine) = if got_b.is_empty() { (&mut b, got_c) } else { (&mut c, got_b) };
    assert_eq!(fine, vec!["one", "two"]);
    assert!(!a.unsent().is_empty());

    *net.full.lock().unwrap() = None;
    a.sync().await.unwrap();
    assert!(a.unsent().is_empty());
    assert_eq!(bodies(&stuck.sync().await.unwrap()), vec!["one", "two"]);
}
