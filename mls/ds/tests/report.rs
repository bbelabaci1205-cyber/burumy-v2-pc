// Reports: the reporter shows the operator one message; the server can't
// read it, nobody can report in someone else's name.
mod common;
use std::sync::Arc;

use burumy_ds::{Ds, opkey::OpKey, report_line};
use burumy_mls::Device;
use burumy_mls_proto::*;
use common::{Local, mem};

#[tokio::test]
async fn report_a_message() {
    let (_, key) = OpKey::generate();
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let chat = a.create_chat().await.unwrap();
    a.add(&chat, &["bob"]).await.unwrap();
    b.sync().await.unwrap();
    let id = b.send(&chat, "text", "나쁜 말".as_bytes()).await.unwrap();
    a.sync().await.unwrap();

    assert!(a.report(&chat, &id, "spam", b"no key").await.is_err(), "not set up");
    a.report(&chat, &id, "욕설이에요", &key.public).await.unwrap();

    // The server holds sealed, padded bytes only.
    let list = server.reports().unwrap();
    assert_eq!(list.len(), 1);
    let (n, blob, at) = list[0].clone();
    let t = String::from_utf8_lossy(&blob);
    assert!(!t.contains("alice") && !t.contains("bob") && !blob.windows(6).any(|w| w == "나쁜".as_bytes()));

    // The operator opens it: who reported, the message, signature checked.
    let line = report_line(&server, &key, n, &blob, at);
    assert_eq!(line["signed_by_reporter"], true);
    assert_eq!(line["report"]["reporter"], "alice");
    assert_eq!(line["report"]["note"], "욕설이에요");
    assert_eq!(line["report"]["msg"]["from"], "bob/phone");
    assert_eq!(line["report"]["msg"]["text"], "나쁜 말");

    // Another key can't open it; junk is refused by the server.
    let (_, other) = OpKey::generate();
    assert!(report_line(&server, &other, n, &blob, at)["error"].is_string());
    assert!(server.report_put(ReportPut { blob: b"hello".to_vec() }).is_err());
    let mut junk = REPORT_MAGIC.to_vec();
    junk.extend_from_slice(&[7; 2000]);
    server.report_put(ReportPut { blob: junk }).unwrap();
    let l2 = server.reports().unwrap();
    assert!(report_line(&server, &key, l2[1].0, &l2[1].1, l2[1].2)["error"].is_string());

    // Dealt with: gone.
    server.report_done(n).unwrap();
    assert_eq!(server.reports().unwrap().len(), 1);
}

/// A report "from bob" not signed with bob's identity key shows as unsigned.
#[test]
fn report_in_someone_elses_name() {
    use openmls_libcrux_crypto::CryptoProvider;
    use openmls_traits::{crypto::OpenMlsCrypto, types::*};
    let (_, key) = OpKey::generate();
    let ds = Ds::new();
    let c = CryptoProvider::new().unwrap();
    let body = br#"{"reporter":"bob","chat":"x","note":"fake","ts":1,"msg":null}"#.to_vec();
    let (sk, _) = c.signature_key_gen(SignatureScheme::ED25519).unwrap();
    let sig = c.sign(SignatureScheme::ED25519, &report_sig_text(&body), &sk).unwrap();
    use base64::{Engine, engine::general_purpose::STANDARD};
    let plain = serde_json::to_vec(&serde_json::json!({ "body": STANDARD.encode(&body), "sig": STANDARD.encode(&sig) })).unwrap();
    let mut padded = (plain.len() as u32).to_be_bytes().to_vec();
    padded.extend_from_slice(&plain);
    let suite = HpkeConfig(HpkeKemType::XWingKemDraft6, HpkeKdfType::HkdfSha256, HpkeAeadType::ChaCha20Poly1305);
    let ct = c.hpke_seal(suite, &key.public, REPORT_INFO, &[], &padded).unwrap();
    let blob = op_frame(REPORT_MAGIC, ct.kem_output.as_slice(), ct.ciphertext.as_slice());
    let line = report_line(&ds, &key, 1, &blob, 0);
    assert_eq!(line["report"]["reporter"], "bob");
    assert_eq!(line["signed_by_reporter"], false);
}
