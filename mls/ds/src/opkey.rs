// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Operator keys: things phones seal to a service rather than to a person
//! (push wakes to the wake opener, reports to the operator). Same suite as
//! envelopes (X-Wing post-quantum KEM, HKDF-SHA256, ChaCha20-Poly1305). The
//! delivery server stores and forwards the sealed bytes; only the holder of
//! the key file opens them.
use burumy_mls_proto::{XWING_CT_LEN, op_unframe};
use openmls_libcrux_crypto::CryptoProvider;
use openmls_traits::{
    crypto::OpenMlsCrypto,
    random::OpenMlsRand,
    types::{HpkeAeadType, HpkeCiphertext, HpkeConfig, HpkeKdfType, HpkeKemType},
};

pub(crate) const OP_SEAL: HpkeConfig = HpkeConfig(HpkeKemType::XWingKemDraft6, HpkeKdfType::HkdfSha256, HpkeAeadType::ChaCha20Poly1305);

/// A service's key: made from 32 secret random bytes (the key file).
pub struct OpKey {
    sk: Vec<u8>,
    /// Goes into the app's build settings.
    pub public: Vec<u8>,
}

impl OpKey {
    /// (secret seed for the key file, key)
    pub fn generate() -> (Vec<u8>, Self) {
        let seed = random32();
        let k = Self::from_seed(&seed).expect("key");
        (seed, k)
    }
    pub fn from_seed(seed: &[u8]) -> Option<Self> {
        if seed.len() != 32 {
            return None;
        }
        let kp = CryptoProvider::new().ok()?.derive_hpke_keypair(OP_SEAL, seed).ok()?;
        Some(OpKey { sk: kp.private.as_ref().to_vec(), public: kp.public })
    }
    /// Key file text (hex seed) -> key.
    pub fn from_file_text(text: &str) -> Option<Self> {
        let t = text.trim();
        if t.len() != 64 {
            return None;
        }
        let seed: Vec<u8> = (0..32).filter_map(|i| u8::from_str_radix(t.get(2 * i..2 * i + 2)?, 16).ok()).collect();
        Self::from_seed(&seed)
    }
    /// The padded plain bytes' content (first 4 bytes = length).
    pub fn open(&self, magic: &[u8], info: &[u8], blob: &[u8]) -> Option<Vec<u8>> {
        let (kem, ct) = op_unframe(magic, blob)?;
        if kem.len() != XWING_CT_LEN {
            return None;
        }
        let ct = HpkeCiphertext { kem_output: kem.to_vec().into(), ciphertext: ct.to_vec().into() };
        let p = CryptoProvider::new().ok()?.hpke_open(OP_SEAL, &ct, &self.sk, info, &[]).ok()?;
        let n = u32::from_be_bytes(p.get(..4)?.try_into().ok()?) as usize;
        p.get(4..4 + n).map(<[u8]>::to_vec)
    }
}

/// Seal padded bytes to a service key (what phones do; tests and the
/// practice board use it).
pub fn seal_to(public: &[u8], magic: &[u8], info: &[u8], plain: &[u8], pad: usize) -> Option<Vec<u8>> {
    let mut padded = (plain.len() as u32).to_be_bytes().to_vec();
    padded.extend_from_slice(plain);
    padded.resize(padded.len().div_ceil(pad) * pad, 0);
    let ct = CryptoProvider::new().ok()?.hpke_seal(OP_SEAL, public, info, &[], &padded).ok()?;
    Some(burumy_mls_proto::op_frame(magic, ct.kem_output.as_slice(), ct.ciphertext.as_slice()))
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// 32 secret random bytes.
pub fn random32() -> Vec<u8> {
    CryptoProvider::new().expect("crypto").random_vec(32).expect("random")
}

/// Write a secret key file: new file only (never overwrites), mode 600
/// from the start.
pub fn write_secret(path: &str, text: &str) {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(path).unwrap_or_else(|e| panic!("{path}: {e} (not overwriting a key)"));
    f.write_all(text.as_bytes()).expect("write key");
}

/// `keygen <file>` for the operator tools: write the secret seed and print
/// the public key in hex.
pub fn keygen(path: &str) {
    let (seed, k) = OpKey::generate();
    write_secret(path, &hex(&seed));
    println!("{}", hex(&k.public));
}
