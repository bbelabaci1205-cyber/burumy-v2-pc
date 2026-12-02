// Step 6: photos/files, encrypted on the phone, server holds only ciphertext.
mod common;
use std::sync::Arc;

use burumy_ds::{Ds, DsError};
use burumy_mls::{Device, Event, MediaRef};
use burumy_mls_proto::*;
use common::{Local, mem};

fn bytes(n: usize, seed: u64) -> Vec<u8> {
    let mut x = seed;
    (0..n)
        .map(|_| {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (x >> 33) as u8
        })
        .collect()
}

#[tokio::test]
async fn photo_goes_through_a_chat() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    b.sync().await.unwrap();
    a.sync().await.unwrap();

    // 200 KB "photo" = 4 pieces of 64 KB.
    let photo = bytes(200_000, 7);
    let r = a.upload(&photo).await.unwrap();
    let body = serde_json::to_vec(&serde_json::json!({ "msgtype": "m.image", "file": r })).unwrap();
    a.send(&chat, "m.room.message", &body).await.unwrap();
    let ev = b.sync().await.unwrap();
    let got = ev
        .iter()
        .find_map(|e| match e {
            Event::Message { kind, body, .. } if kind == "m.room.message" => Some(body.clone()),
            _ => None,
        })
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&got).unwrap();
    let r2: MediaRef = serde_json::from_value(v["file"].clone()).unwrap();
    assert_eq!(b.download(&r2).await.unwrap(), photo);

    // The server holds 4 pieces of exactly the same size, none with plain bytes.
    for i in 0..4 {
        let c = server.blob_get(BlobGet { id: r.id.clone(), index: i }).unwrap().data;
        assert_eq!(c.len(), Ds::CHUNK_CT);
        let start = i as usize * MEDIA_CHUNK;
        let plain = &photo[start..start + 32];
        assert!(!c.windows(32).any(|w| w == plain));
    }
    assert!(server.blob_get(BlobGet { id: r.id.clone(), index: 4 }).is_err());

    // Wrong key or wrong hash: refused.
    let mut bad = r2.clone();
    bad.key[0] ^= 1;
    assert!(b.download(&bad).await.is_err());
    let mut bad = r2.clone();
    bad.size -= 1;
    assert!(b.download(&bad).await.is_err());
}

#[tokio::test]
async fn small_and_empty_files() {
    let ds = Local(Arc::new(Ds::new()));
    let a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    for n in [0usize, 1, MEDIA_CHUNK, MEDIA_CHUNK + 1] {
        let f = bytes(n, n as u64);
        let r = a.upload(&f).await.unwrap();
        assert_eq!(a.download(&r).await.unwrap(), f, "size {n}");
    }
}

#[test]
fn server_rules_for_uploads() {
    let ds = Ds::new().with_media_limit(3 * Ds::CHUNK_CT as u64);
    let id = vec![1u8; 32];
    let token = vec![2u8; 32];
    ds.blob_create(BlobCreate { id: id.clone(), token: token.clone(), chunks: 2 }).unwrap();
    // Same id again: refused.
    assert!(matches!(ds.blob_create(BlobCreate { id: id.clone(), token: vec![3; 32], chunks: 1 }), Err(DsError::Conflict(_))));
    let piece = vec![0u8; Ds::CHUNK_CT];
    // Wrong token, wrong size, out of range.
    assert!(matches!(ds.blob_put(BlobPut { id: id.clone(), token: vec![3; 32], index: 0, data: piece.clone() }), Err(DsError::Forbidden)));
    assert!(ds.blob_put(BlobPut { id: id.clone(), token: token.clone(), index: 0, data: vec![0; 10] }).is_err());
    assert!(ds.blob_put(BlobPut { id: id.clone(), token: token.clone(), index: 2, data: piece.clone() }).is_err());
    ds.blob_put(BlobPut { id: id.clone(), token: token.clone(), index: 0, data: piece.clone() }).unwrap();
    // A piece can't be replaced after upload.
    assert!(matches!(ds.blob_put(BlobPut { id: id.clone(), token: token.clone(), index: 0, data: vec![1; Ds::CHUNK_CT] }), Err(DsError::Conflict(_))));
    assert_eq!(ds.blob_get(BlobGet { id: id.clone(), index: 0 }).unwrap().data, piece);
    // Over the space limit: only stored pieces count (an empty reservation
    // takes no space), and a piece past the limit is refused.
    ds.blob_put(BlobPut { id: id.clone(), token: token.clone(), index: 1, data: piece.clone() }).unwrap();
    assert!(matches!(ds.blob_create(BlobCreate { id: vec![9; 32], token: vec![3; 32], chunks: 2 }), Err(DsError::Full)));
    ds.blob_create(BlobCreate { id: vec![8; 32], token: vec![3; 32], chunks: 1 }).unwrap();
    ds.blob_create(BlobCreate { id: vec![7; 32], token: vec![3; 32], chunks: 1 }).unwrap();
    ds.blob_put(BlobPut { id: vec![8; 32], token: vec![3; 32], index: 0, data: piece.clone() }).unwrap();
    assert!(matches!(ds.blob_put(BlobPut { id: vec![7; 32], token: vec![3; 32], index: 0, data: piece.clone() }), Err(DsError::Full)));
    // Old uploads go away.
    ds.expire(0).ok();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    ds.expire(0).unwrap();
    assert!(ds.blob_get(BlobGet { id, index: 0 }).is_err());
}

/// A server connection that breaks after `left` piece uploads.
#[derive(Clone)]
struct Flaky {
    real: Local,
    left: Arc<std::sync::atomic::AtomicI32>,
    puts: Arc<std::sync::atomic::AtomicI32>,
}
macro_rules! pass {
    ($($f:ident($t:ty) -> $o:ty;)*) => {
        $(async fn $f(&self, r: $t) -> Result<$o, DsErr> { self.real.$f(r).await })*
    };
}
use burumy_mls::{DsApi, DsErr};
impl DsApi for Flaky {
    pass! {
        create_queue(CreateQueue) -> CreateQueueOk;
        send(Send) -> ();
        fetch(Fetch) -> FetchOk;
        ack(Ack) -> ();
        publish(Publish) -> ();
        claim(Claim) -> ClaimOk;
        unpublish(Unpublish) -> ();
        backup_put(BackupPut) -> ();
        backup_get(BackupGet) -> BackupGetOk;
        backup_delete(BackupDelete) -> ();
        seq_init(SeqInit) -> SeqOk;
        seq_commit(SeqCommit) -> SeqOk;
        blob_create(BlobCreate) -> ();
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
    async fn blob_put(&self, r: BlobPut) -> Result<(), DsErr> {
        use std::sync::atomic::Ordering::SeqCst;
        if self.left.fetch_sub(1, SeqCst) <= 0 {
            return Err(DsErr { code: 503, epoch: None });
        }
        self.puts.fetch_add(1, SeqCst);
        self.real.blob_put(r).await
    }
}

#[tokio::test]
async fn upload_continues_after_a_broken_connection() {
    use std::sync::atomic::{AtomicI32, Ordering::SeqCst};
    let real = Local(Arc::new(Ds::new()));
    let fl = Flaky { real: real.clone(), left: Arc::new(AtomicI32::new(2)), puts: Arc::new(AtomicI32::new(0)) };
    let a = Device::create("alice", "phone", fl.clone(), mem()).await.unwrap();
    let video = bytes(5 * MEDIA_CHUNK + 100, 3); // 6 pieces
    let u = a.upload_begin(&video).unwrap();
    // Saved and reloaded, as an app would after a crash.
    let mut u: burumy_mls::MediaUpload = serde_json::from_str(&serde_json::to_string(&u).unwrap()).unwrap();
    assert!(a.upload_continue(&mut u, &video).await.is_err());
    assert_eq!(fl.puts.load(SeqCst), 2);
    // Connection back: only the 4 missing pieces go up.
    fl.left.store(100, SeqCst);
    assert!(a.upload_continue(&mut u, &bytes(10, 1)).await.is_err()); // other file: refused
    let r = a.upload_continue(&mut u, &video).await.unwrap();
    assert_eq!(fl.puts.load(SeqCst), 6);
    let b = Device::create("bob", "phone", real.clone(), mem()).await.unwrap();
    assert_eq!(b.download(&r).await.unwrap(), video);
    // Play while downloading: piece by piece, last one cut to size.
    assert_eq!(b.download_piece(&r, 0).await.unwrap(), video[..MEDIA_CHUNK]);
    assert_eq!(b.download_piece(&r, 5).await.unwrap(), video[5 * MEDIA_CHUNK..]);
    assert!(b.download_piece(&r, 6).await.is_err());
}
