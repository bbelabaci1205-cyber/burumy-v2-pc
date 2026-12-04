// Step 3: who is who. Identity keys, certificates, pins, safety numbers.
mod common;
use std::sync::{Arc, Mutex};

use burumy_ds::Ds;
use burumy_mls::{Device, DsApi, DsErr, Error, Event};
use burumy_mls_proto::*;
use common::{Local, mem};

/// A server that can lie about the phone book (to test the app's checks).
#[derive(Clone)]
struct Lying {
    real: Local,
    fake_claim: Arc<Mutex<Option<ClaimOk>>>,
}
impl DsApi for Lying {
    async fn create_queue(&self, r: CreateQueue) -> Result<CreateQueueOk, DsErr> {
        self.real.create_queue(r).await
    }
    async fn send(&self, r: Send) -> Result<(), DsErr> {
        self.real.send(r).await
    }
    async fn fetch(&self, r: Fetch) -> Result<FetchOk, DsErr> {
        self.real.fetch(r).await
    }
    async fn ack(&self, r: Ack) -> Result<(), DsErr> {
        self.real.ack(r).await
    }
    async fn publish(&self, r: Publish) -> Result<(), DsErr> {
        self.real.publish(r).await
    }
    async fn claim(&self, r: Claim) -> Result<ClaimOk, DsErr> {
        if let Some(f) = self.fake_claim.lock().unwrap().take() {
            return Ok(f);
        }
        self.real.claim(r).await
    }
    async fn unpublish(&self, r: Unpublish) -> Result<(), DsErr> {
        self.real.unpublish(r).await
    }
    async fn backup_put(&self, r: BackupPut) -> Result<(), DsErr> {
        self.real.backup_put(r).await
    }
    async fn backup_get(&self, r: BackupGet) -> Result<BackupGetOk, DsErr> {
        self.real.backup_get(r).await
    }
    async fn backup_delete(&self, r: BackupDelete) -> Result<(), DsErr> {
        self.real.backup_delete(r).await
    }
    async fn seq_init(&self, r: SeqInit) -> Result<SeqOk, DsErr> {
        self.real.seq_init(r).await
    }
    async fn seq_commit(&self, r: SeqCommit) -> Result<SeqOk, DsErr> {
        self.real.seq_commit(r).await
    }
    async fn blob_create(&self, r: BlobCreate) -> Result<(), DsErr> {
        self.real.blob_create(r).await
    }
    async fn blob_put(&self, r: BlobPut) -> Result<(), DsErr> {
        self.real.blob_put(r).await
    }
    async fn blob_get(&self, r: BlobGet) -> Result<BlobGetOk, DsErr> {
        self.real.blob_get(r).await
    }
    async fn blob_have(&self, r: BlobHave) -> Result<BlobHaveOk, DsErr> {
        self.real.blob_have(r).await
    }
    async fn set_wake(&self, r: QueueWake) -> Result<(), DsErr> {
        self.real.set_wake(r).await
    }
    async fn profile_put(&self, r: ProfilePut) -> Result<(), DsErr> {
        self.real.profile_put(r).await
    }
    async fn profile_get(&self, r: ProfileGet) -> Result<ProfileGetOk, DsErr> {
        self.real.profile_get(r).await
    }
    async fn feed_create(&self, r: FeedCreate) -> Result<(), DsErr> {
        self.real.feed_create(r).await
    }
    async fn feed_post(&self, r: FeedPost) -> Result<(), DsErr> {
        self.real.feed_post(r).await
    }
    async fn feed_read(&self, r: FeedRead) -> Result<FetchOk, DsErr> {
        self.real.feed_read(r).await
    }
    async fn feed_view(&self, r: FeedView) -> Result<(), DsErr> {
        self.real.feed_view(r).await
    }
    async fn feed_react(&self, r: FeedReact) -> Result<(), DsErr> {
        self.real.feed_react(r).await
    }
    async fn feed_stats(&self, r: FeedStats) -> Result<FeedStatsOk, DsErr> {
        self.real.feed_stats(r).await
    }
    async fn uik_get(&self, r: UikGet) -> Result<UikGetOk, DsErr> {
        self.real.uik_get(r).await
    }
    async fn report_put(&self, r: ReportPut) -> Result<(), DsErr> {
        self.real.report_put(r).await
    }
    async fn id_token(&self, r: IdToken) -> Result<IdTokenOk, DsErr> {
        self.real.id_token(r).await
    }
    async fn addr_put(&self, r: AddrPut) -> Result<(), DsErr> {
        self.real.addr_put(r).await
    }
    async fn addr_get(&self, r: AddrGet) -> Result<AddrGetOk, DsErr> {
        self.real.addr_get(r).await
    }
    async fn addr_del(&self, r: AddrDel) -> Result<(), DsErr> {
        self.real.addr_del(r).await
    }
    async fn addr_search(&self, r: AddrSearch) -> Result<AddrSearchOk, DsErr> {
        self.real.addr_search(r).await
    }
    async fn feed_comment(&self, r: FeedComment) -> Result<FeedCommentOk, DsErr> {
        self.real.feed_comment(r).await
    }
    async fn feed_uncomment(&self, r: FeedUncomment) -> Result<(), DsErr> {
        self.real.feed_uncomment(r).await
    }
    async fn feed_comments(&self, r: FeedComments) -> Result<FetchOk, DsErr> {
        self.real.feed_comments(r).await
    }
}

#[tokio::test]
async fn safety_numbers_match_and_verify() {
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    b.sync().await.unwrap();
    let (na, ea) = a.safety_number("bob").unwrap();
    let (nb, eb) = b.safety_number("alice").unwrap();
    assert_eq!(na, nb);
    assert_eq!(ea, eb);
    assert_eq!(ea.len(), 7);
    assert_eq!(na.split(' ').count(), 12);
    assert!(!a.is_verified("bob").unwrap());
    a.mark_verified("bob").unwrap();
    assert!(a.is_verified("bob").unwrap());
}

#[tokio::test]
async fn second_phone_needs_my_identity_key() {
    let ds = Local(Arc::new(Ds::new()));
    let a1 = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    // A stranger can't put a phone under "alice" in the phone book.
    let r = Device::create("alice", "evil", ds.clone(), mem()).await;
    assert!(matches!(r, Err(Error::Ds(DsErr { code: 403, .. }))));
    // My real second phone can (it has my identity key).
    let a2 = Device::create_linked(&a1.link_secret(), "laptop", ds.clone(), mem()).await.unwrap();
    assert_eq!(a1.identity_key(), a2.identity_key());
}

#[tokio::test]
async fn lying_server_cannot_swap_a_known_person() {
    let real = Local(Arc::new(Ds::new()));
    let lying = Lying { real: real.clone(), fake_claim: Arc::default() };
    let mut b = Device::create("bob", "phone", lying.clone(), mem()).await.unwrap();
    let mut a = Device::create("alice", "phone", real.clone(), mem()).await.unwrap();
    // Bob meets the real Alice first (her key gets pinned).
    let chat = b.create_chat().await.unwrap();
    b.add(&chat, &["alice"]).await.unwrap();
    a.sync().await.unwrap();

    // Mallory makes her own "alice" on another server and the lying server
    // hands Bob that card instead.
    let other = Local(Arc::new(Ds::new()));
    let _m = Device::create("alice", "tablet", other.clone(), mem()).await.unwrap();
    let fake = other.claim(Claim { user: "alice".into(), find: None, pass: None, ask: None }).await.unwrap();
    *lying.fake_claim.lock().unwrap() = Some(fake);
    let chat2 = b.create_chat().await.unwrap();
    let r = b.add(&chat2, &["alice"]).await;
    assert!(matches!(r, Err(Error::IdentityChanged(u)) if u == "alice"));
    assert_eq!(b.members(&chat2).unwrap(), vec!["bob/phone"]);
}

#[tokio::test]
async fn card_with_a_broken_certificate_is_refused() {
    let real = Local(Arc::new(Ds::new()));
    let lying = Lying { real: real.clone(), fake_claim: Arc::default() };
    let mut b = Device::create("bob", "phone", lying.clone(), mem()).await.unwrap();
    let _a = Device::create("alice", "phone", real.clone(), mem()).await.unwrap();
    // The lying server says Carol's card is Alice's.
    let _c = Device::create("carol", "phone", real.clone(), mem()).await.unwrap();
    let mut fake = real.claim(Claim { user: "carol".into(), find: None, pass: None, ask: None }).await.unwrap();
    fake.devices[0].device = "phone".into();
    *lying.fake_claim.lock().unwrap() = Some(fake);
    let chat = b.create_chat().await.unwrap();
    assert!(b.add(&chat, &["alice"]).await.is_err());
}

#[tokio::test]
async fn my_linked_phone_is_not_a_changed_key() {
    // Carol has checked Alice. A chat made by Alice's linked tablet (same
    // identity key) joins quietly: no "key changed" warning.
    let ds = Local(Arc::new(Ds::new()));
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["carol"]).await.unwrap();
    c.sync().await.unwrap();
    c.mark_verified("alice").unwrap();
    let mut t = Device::create_linked(&a.link_secret(), "tablet", ds.clone(), mem()).await.unwrap();
    let chat2 = t.create_chat().await.unwrap();
    t.add(&chat2, &["carol"]).await.unwrap();
    let ev = c.sync().await.unwrap();
    assert!(ev.contains(&Event::Joined { chat: chat2.clone() }));
    assert!(!ev.iter().any(|e| matches!(e, Event::IdentityChanged { .. } | Event::JoinRefused { .. })));
    assert!(c.is_verified("alice").unwrap());
}
