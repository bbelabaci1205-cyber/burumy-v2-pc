// The server refuses what it must refuse.
mod common;
use burumy_ds::{Ds, DsError, now_secs};
use burumy_mls_proto::*;

fn sha(b: &[u8]) -> Vec<u8> {
    use openmls_traits::{crypto::OpenMlsCrypto, types::HashType};
    openmls_libcrux_crypto::CryptoProvider::new().unwrap().hash(HashType::Sha2_256, b).unwrap()
}
fn keypair() -> (Vec<u8>, Vec<u8>) {
    use openmls_traits::{crypto::OpenMlsCrypto, types::SignatureScheme};
    openmls_libcrux_crypto::CryptoProvider::new().unwrap().signature_key_gen(SignatureScheme::ED25519).unwrap()
}
fn sign(sk: &[u8], m: &[u8]) -> Vec<u8> {
    use openmls_traits::{crypto::OpenMlsCrypto, types::SignatureScheme};
    openmls_libcrux_crypto::CryptoProvider::new().unwrap().sign(SignatureScheme::ED25519, m, sk).unwrap()
}

#[test]
fn mailbox_rules() {
    let ds = Ds::new();
    let (sk, pk) = keypair();
    let token = vec![7u8; 32];
    let q = ds.create_queue(CreateQueue { auth_pub: pk.clone(), token_hash: sha(&token) }).unwrap().qid;
    // Wrong stamp: refused.
    let bad = Send { qid: q.clone(), token: vec![8u8; 32], blob: vec![1] };
    assert_eq!(ds.send(bad), Err(DsError::Forbidden));
    ds.send(Send { qid: q.clone(), token: token.clone(), blob: vec![1, 2, 3] }).unwrap();
    // Too big: refused.
    assert!(ds.send(Send { qid: q.clone(), token: token.clone(), blob: vec![0; MAX_BLOB + 1] }).is_err());
    // Reading needs the mailbox key and a fresh time.
    let ts = now_secs();
    let (other_sk, _) = keypair();
    let f = |sk: &[u8], ts: u64| Fetch { qid: q.clone(), after: 0, ts, sig: sign(sk, &fetch_sig_text(&q, 0, ts)) };
    assert!(matches!(ds.fetch(f(&other_sk, ts)), Err(DsError::Forbidden)));
    assert!(matches!(ds.fetch(f(&sk, ts - 3600)), Err(DsError::Forbidden)));
    let got = ds.fetch(f(&sk, ts)).unwrap();
    assert_eq!(got.items.len(), 1);
    ds.ack(Ack { qid: q.clone(), upto: got.items[0].seq, ts, sig: sign(&sk, &ack_sig_text(&q, got.items[0].seq, ts)) }).unwrap();
    assert!(ds.fetch(f(&sk, ts)).unwrap().items.is_empty());
}

#[test]
fn change_counter_rules() {
    let ds = Ds::new();
    let gh = vec![1u8; 32];
    let k0 = vec![10u8; 32];
    let k1 = vec![11u8; 32];
    ds.seq_init(SeqInit { gh: gh.clone(), key_hash: sha(&k0) }).unwrap();
    assert!(matches!(ds.seq_init(SeqInit { gh: gh.clone(), key_hash: sha(&k0) }), Err(DsError::Conflict(0))));
    // Not a member (wrong turn key): refused.
    let wrong = SeqCommit { gh: gh.clone(), epoch: 0, key: vec![9u8; 32], next_hash: sha(&k1) };
    assert_eq!(ds.seq_commit(wrong), Err(DsError::Forbidden));
    let mine = SeqCommit { gh: gh.clone(), epoch: 0, key: k0.clone(), next_hash: sha(&k1) };
    ds.seq_commit(mine.clone()).unwrap();
    // Second change for the same epoch loses.
    let late = SeqCommit { gh: gh.clone(), epoch: 0, key: k0, next_hash: sha(&[12u8; 32]) };
    assert_eq!(ds.seq_commit(late), Err(DsError::Conflict(1)));
    // The winner asking again (it lost the answer) hears "yes" again, and
    // nothing moves.
    assert_eq!(ds.seq_commit(mine), Ok(SeqOk { epoch: 1 }));
    let next = SeqCommit { gh: gh.clone(), epoch: 1, key: k1, next_hash: sha(&[13u8; 32]) };
    assert_eq!(ds.seq_commit(next), Ok(SeqOk { epoch: 2 }));
}

#[test]
fn phone_book_owner() {
    let ds = Ds::new();
    let (sk, pk) = keypair();
    let intro = QueueRef { qid: vec![1; 16], token: vec![2; 32], hpke_pub: vec![3; XWING_PUB_LEN] };
    let (uik_sk, uik_pk) = keypair();
    let mk = |dev: &str, sk: &[u8], pk: &[u8], usk: &[u8], upk: &[u8], kps: Vec<Vec<u8>>| {
        let mut p = Publish {
            user: "uu".into(),
            device: dev.into(),
            sign_pub: pk.to_vec(),
            uik_pub: upk.to_vec(),
            cert_sig: sign(usk, &cert_payload(&format!("uu/{dev}"), pk)),
            intro: intro.clone(),
            key_packages: kps,
            ts: now_secs(),
            sig: vec![],
        };
        p.sig = sign(sk, &publish_sig_text(&p));
        p
    };
    ds.publish(mk("d", &sk, &pk, &uik_sk, &uik_pk, vec![vec![1], vec![2]])).unwrap();
    // Someone else can't take over (u, d)...
    let (sk2, pk2) = keypair();
    let (usk2, upk2) = keypair();
    assert_eq!(ds.publish(mk("d", &sk2, &pk2, &usk2, &upk2, vec![vec![9]])), Err(DsError::Forbidden));
    // ...nor add a phone to u with another identity key...
    assert_eq!(ds.publish(mk("d2", &sk2, &pk2, &usk2, &upk2, vec![vec![9]])), Err(DsError::Forbidden));
    // ...nor with a certificate that doesn't match.
    let mut bad = mk("d3", &sk2, &pk2, &uik_sk, &uik_pk, vec![vec![9]]);
    bad.cert_sig[0] ^= 1;
    bad.sig = sign(&sk2, &publish_sig_text(&bad));
    assert_eq!(ds.publish(bad), Err(DsError::Forbidden));
    // A lock of the wrong size (would crash senders) is refused.
    let mut odd = mk("d5", &sk, &pk, &uik_sk, &uik_pk, vec![vec![5]]);
    odd.intro.hpke_pub = vec![3; 9];
    odd.sig = sign(&sk, &publish_sig_text(&odd));
    assert_eq!(ds.publish(odd), Err(DsError::Bad("intro")));
    // u's own key can add a second phone.
    ds.publish(mk("d4", &sk2, &pk2, &uik_sk, &uik_pk, vec![vec![4]])).unwrap();
    // Cards are used once; the last one stays.
    assert_eq!(ds.claim(Claim { user: "uu".into(), find: None, pass: None, ask: None }).unwrap().devices.len(), 2);
    let ds = Ds::new();
    ds.publish(mk("d", &sk, &pk, &uik_sk, &uik_pk, vec![vec![1], vec![2]])).unwrap();
    assert_eq!(ds.claim(Claim { user: "uu".into(), find: None, pass: None, ask: None }).unwrap().devices[0].key_package, vec![1]);
    assert_eq!(ds.claim(Claim { user: "uu".into(), find: None, pass: None, ask: None }).unwrap().devices[0].key_package, vec![2]);
    assert_eq!(ds.claim(Claim { user: "uu".into(), find: None, pass: None, ask: None }).unwrap().devices[0].key_package, vec![2]);
}

#[test]
fn phone_book_lookup_limit() {
    // Past the per-person limit a person is still found (v3 검수 S1: a
    // stranger must not lock them out), but their cards stop being used up:
    // the last card is handed out again.
    let ds = std::sync::Arc::new(Ds::new().with_claim_limit(3));
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let _v = burumy_mls::Device::create("victim", "phone", common::Local(ds.clone()), common::mem()).await.unwrap();
    });
    let kp = |ds: &Ds| ds.claim(Claim { user: "victim".into(), find: None, pass: None, ask: None }).unwrap().devices.remove(0).key_package;
    let first: Vec<_> = (0..3).map(|_| kp(&ds)).collect();
    assert!(first[0] != first[1] && first[1] != first[2], "cards used up one by one");
    let later: Vec<_> = (0..5).map(|_| kp(&ds)).collect();
    assert!(later.iter().all(|k| *k == later[0]), "past the limit: the same last card");
    assert_eq!(ds.uik_get(UikGet { user: "victim".into(), find: None }).map(|_| ()), Ok(()));
    // Unknown ids: just not found (guessing is limited per address in the proxy).
    assert_eq!(ds.claim(Claim { user: "nobody".into(), find: None, pass: None, ask: None }).err(), Some(DsError::NotFound));
}

#[test]
fn public_addresses() {
    let ds = Ds::new();
    let (sk, pk) = keypair();
    let put = |name: &str, sk: &[u8], pk: &[u8], info: Option<AddrInfo>| {
        let mut r = AddrPut { name: name.into(), owner_pub: pk.to_vec(), card: b"card".to_vec(), info, ts: now_secs(), sig: vec![] };
        r.sig = sign(sk, &addr_put_sig_text(&r));
        r
    };
    let info = |name: &str, about: &str, members: u64| AddrInfo { name: name.into(), about: about.into(), members, ..Default::default() };
    ds.addr_put(put("cats_club", &sk, &pk, Some(info("고양이 모임", "cats and naps", 40)))).unwrap();
    ds.addr_put(put("dog_news", &sk, &pk, Some(info("Dogs", "news about cats too", 900)))).unwrap();
    ds.addr_put(put("j_secretcode", &sk, &pk, None)).unwrap(); // invite code: never listed
    assert!(ds.addr_put(put("Bad Name", &sk, &pk, None)).is_err());

    // Someone else can't take or change it, nor delete it.
    let (sk2, pk2) = keypair();
    assert_eq!(ds.addr_put(put("cats_club", &sk2, &pk2, None)), Err(DsError::Forbidden));
    let del = |name: &str, sk: &[u8]| {
        let ts = now_secs();
        AddrDel { name: name.into(), ts, sig: sign(sk, &addr_del_sig_text(name, ts)) }
    };
    assert_eq!(ds.addr_del(del("cats_club", &sk2)), Err(DsError::Forbidden));
    assert_eq!(ds.addr_get(AddrGet { name: "cats_club".into() }).unwrap().card, b"card");

    // Search: listed only, on visible text, biggest first.
    let names = |t: &str| ds.addr_search(AddrSearch { term: t.into(), limit: 10 }).unwrap().items.into_iter().map(|h| h.name).collect::<Vec<_>>();
    assert_eq!(names("cats"), vec!["dog_news", "cats_club"]);
    assert_eq!(names("고양이"), vec!["cats_club"]);
    assert!(names("secret").is_empty());
    assert!(names("c").is_empty(), "too short");
    assert!(names("%").is_empty() && names("__").is_empty(), "no wildcards");

    // The holder can hand it to a new key, then the old key can't change it.
    let (sk3, pk3) = keypair();
    let mut moved = put("cats_club", &sk, &pk3, None);
    moved.sig = sign(&sk, &addr_put_sig_text(&moved));
    ds.addr_put(moved).unwrap();
    assert!(names("고양이").is_empty(), "unlisted now");
    assert_eq!(ds.addr_put(put("cats_club", &sk, &pk, None)), Err(DsError::Forbidden));
    ds.addr_del(del("cats_club", &sk3)).unwrap();
    assert_eq!(ds.addr_get(AddrGet { name: "cats_club".into() }), Err(DsError::NotFound));
}

/// Keys and signatures of the wrong size are refused, never a crash (a
/// crash while the database is locked would stop the whole server).
#[test]
fn wrong_size_keys_dont_crash_the_server() {
    let ds = Ds::new();
    let mut r = AddrPut { name: "x_y".into(), owner_pub: vec![1; 32], card: b"c".to_vec(), info: None, ts: now_secs(), sig: vec![0; 9] };
    assert!(ds.addr_put(r.clone()).is_err());
    r.owner_pub = vec![1; 9];
    assert!(ds.addr_put(r).is_err());
    let w = QueueWake { qid: vec![1; 16], wake: b"w".to_vec(), ts: now_secs(), sig: vec![0; 3] };
    assert!(ds.set_wake(w).is_err());
    // Still serving.
    assert!(ds.addr_get(AddrGet { name: "x_y".into() }).is_err());
}

/// Step 13: a stranger can't make the server keep or send huge amounts.
#[test]
fn strangers_cant_flood() {
    use burumy_ds::{MAX_DEVICES, MAX_PAGE_BYTES, MAX_QUEUE_BYTES};
    let ds = Ds::new();
    let (sk, pk) = keypair();
    let token = vec![7u8; 32];
    let q = ds.create_queue(CreateQueue { auth_pub: pk, token_hash: sha(&token) }).unwrap().qid;
    // Big letters fill a mailbox only up to its byte limit.
    let n = (MAX_QUEUE_BYTES as usize) / MAX_BLOB;
    for _ in 0..n {
        ds.send(Send { qid: q.clone(), token: token.clone(), blob: vec![1; MAX_BLOB] }).unwrap();
    }
    assert_eq!(ds.send(Send { qid: q.clone(), token: token.clone(), blob: vec![1; MAX_BLOB] }), Err(DsError::Full));
    // Reading comes in pages of at most ~4 MB, and every letter arrives.
    let mut after = 0;
    let mut got = 0;
    loop {
        let ts = now_secs();
        let p = ds.fetch(Fetch { qid: q.clone(), after, ts, sig: sign(&sk, &fetch_sig_text(&q, after, ts)) }).unwrap();
        if p.items.is_empty() {
            break;
        }
        assert!(p.items.iter().map(|e| e.blob.len()).sum::<usize>() < MAX_PAGE_BYTES + MAX_BLOB);
        got += p.items.len();
        after = p.items.last().unwrap().seq;
    }
    assert_eq!(got, n);

    // One person can't fill the phone book with phones.
    let intro = QueueRef { qid: vec![1; 16], token: vec![2; 32], hpke_pub: vec![3; XWING_PUB_LEN] };
    let (dsk, dpk) = keypair();
    let (usk, upk) = keypair();
    let mk = |dev: String| {
        let mut p = Publish {
            user: "many".into(),
            device: dev.clone(),
            sign_pub: dpk.clone(),
            uik_pub: upk.clone(),
            cert_sig: sign(&usk, &cert_payload(&format!("many/{dev}"), &dpk)),
            intro: intro.clone(),
            key_packages: vec![vec![1]],
            ts: now_secs(),
            sig: vec![],
        };
        p.sig = sign(&dsk, &publish_sig_text(&p));
        p
    };
    for i in 0..MAX_DEVICES {
        ds.publish(mk(format!("d{i}"))).unwrap();
    }
    assert_eq!(ds.publish(mk("one-more".into())), Err(DsError::Full));
    // A phone already there can still refresh its cards.
    ds.publish(mk("d0".into())).unwrap();
}

/// 실전 시험 2026-12-02 D2: a first-contact mailbox (in the phone book,
/// open to anyone) holds at most MAX_INTRO_BYTES, not 64 MB.
#[tokio::test]
async fn first_contact_mailbox_is_small() {
    use burumy_ds::MAX_INTRO_BYTES;
    let server = std::sync::Arc::new(Ds::new());
    let _v = burumy_mls::Device::create("vic", "phone", common::Local(server.clone()), common::mem()).await.unwrap();
    let intro = server.claim(Claim { user: "vic".into(), find: None, pass: None, ask: None }).unwrap().devices[0].intro.clone();
    let mut n = 0;
    while server.send(Send { qid: intro.qid.clone(), token: intro.token.clone(), blob: vec![1; MAX_BLOB] }).is_ok() {
        n += 1;
        assert!(n <= 1000);
    }
    assert_eq!(n, MAX_INTRO_BYTES as usize / MAX_BLOB);
}
