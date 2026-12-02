// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! libcrux (our crypto) panics instead of returning an error when a public
//! key or signature has the wrong size. Keys come from other people (join
//! cards in the phone book, MLS tree updates), so a cheat could crash any
//! phone that adds them or commits to their chat. This wrapper checks sizes
//! first and returns an error; everything else goes straight to libcrux.
use openmls_libcrux_crypto::CryptoProvider;
use openmls_traits::{
    crypto::OpenMlsCrypto,
    random::OpenMlsRand,
    types::{
        AeadType, Ciphersuite, CryptoError, ExporterSecret, HashType, HpkeCiphertext, HpkeConfig, HpkeKemType, HpkeKeyPair,
        KemOutput, SignatureScheme,
    },
};
use openmls::prelude::tls_codec::SecretVLBytes;

/// X-Wing (draft 6) sizes.
const XWING_PUB: usize = 1216;
const XWING_CT: usize = 1120;

pub struct SafeCrypto(pub CryptoProvider);

impl SafeCrypto {
    pub fn new() -> Result<Self, CryptoError> {
        Ok(SafeCrypto(CryptoProvider::new()?))
    }
}

/// Public key size for a KEM, when we know it (None = let libcrux check).
fn kem_pub_len(k: HpkeKemType) -> Option<usize> {
    match k {
        HpkeKemType::XWingKemDraft6 => Some(XWING_PUB),
        HpkeKemType::DhKem25519 => Some(32),
        HpkeKemType::DhKemP256 => Some(65),
        _ => None,
    }
}
fn kem_ct_len(k: HpkeKemType) -> Option<usize> {
    match k {
        HpkeKemType::XWingKemDraft6 => Some(XWING_CT),
        HpkeKemType::DhKem25519 => Some(32),
        HpkeKemType::DhKemP256 => Some(65),
        _ => None,
    }
}
fn check(len: usize, want: Option<usize>) -> Result<(), CryptoError> {
    match want {
        Some(n) if n != len => Err(CryptoError::InvalidLength),
        _ => Ok(()),
    }
}
fn check_sig(alg: SignatureScheme, pk: Option<&[u8]>, sig: Option<&[u8]>) -> Result<(), CryptoError> {
    if alg == SignatureScheme::ED25519 && (pk.is_some_and(|k| k.len() != 32) || sig.is_some_and(|s| s.len() != 64)) {
        return Err(CryptoError::InvalidLength);
    }
    Ok(())
}

impl OpenMlsCrypto for SafeCrypto {
    fn supports(&self, ciphersuite: Ciphersuite) -> Result<(), CryptoError> {
        self.0.supports(ciphersuite)
    }
    fn supported_ciphersuites(&self) -> Vec<Ciphersuite> {
        self.0.supported_ciphersuites()
    }
    fn hkdf_extract(&self, hash_type: HashType, salt: &[u8], ikm: &[u8]) -> Result<SecretVLBytes, CryptoError> {
        self.0.hkdf_extract(hash_type, salt, ikm)
    }
    fn hmac(&self, hash_type: HashType, key: &[u8], message: &[u8]) -> Result<SecretVLBytes, CryptoError> {
        self.0.hmac(hash_type, key, message)
    }
    fn hkdf_expand(&self, hash_type: HashType, prk: &[u8], info: &[u8], okm_len: usize) -> Result<SecretVLBytes, CryptoError> {
        self.0.hkdf_expand(hash_type, prk, info, okm_len)
    }
    fn hash(&self, hash_type: HashType, data: &[u8]) -> Result<Vec<u8>, CryptoError> {
        self.0.hash(hash_type, data)
    }
    fn aead_encrypt(&self, alg: AeadType, key: &[u8], data: &[u8], nonce: &[u8], aad: &[u8]) -> Result<Vec<u8>, CryptoError> {
        if key.len() != alg.key_size() || nonce.len() != alg.nonce_size() {
            return Err(CryptoError::InvalidLength);
        }
        self.0.aead_encrypt(alg, key, data, nonce, aad)
    }
    fn aead_decrypt(&self, alg: AeadType, key: &[u8], ct_tag: &[u8], nonce: &[u8], aad: &[u8]) -> Result<Vec<u8>, CryptoError> {
        if key.len() != alg.key_size() || nonce.len() != alg.nonce_size() || ct_tag.len() < alg.tag_size() {
            return Err(CryptoError::InvalidLength);
        }
        self.0.aead_decrypt(alg, key, ct_tag, nonce, aad)
    }
    fn signature_key_gen(&self, alg: SignatureScheme) -> Result<(Vec<u8>, Vec<u8>), CryptoError> {
        self.0.signature_key_gen(alg)
    }
    fn verify_signature(&self, alg: SignatureScheme, data: &[u8], pk: &[u8], signature: &[u8]) -> Result<(), CryptoError> {
        check_sig(alg, Some(pk), Some(signature))?;
        self.0.verify_signature(alg, data, pk, signature)
    }
    fn sign(&self, alg: SignatureScheme, data: &[u8], key: &[u8]) -> Result<Vec<u8>, CryptoError> {
        check_sig(alg, Some(key), None)?;
        self.0.sign(alg, data, key)
    }
    fn hpke_seal(&self, config: HpkeConfig, pk_r: &[u8], info: &[u8], aad: &[u8], ptxt: &[u8]) -> Result<HpkeCiphertext, CryptoError> {
        check(pk_r.len(), kem_pub_len(config.0))?;
        self.0.hpke_seal(config, pk_r, info, aad, ptxt)
    }
    fn hpke_open(&self, config: HpkeConfig, input: &HpkeCiphertext, sk_r: &[u8], info: &[u8], aad: &[u8]) -> Result<Vec<u8>, CryptoError> {
        check(input.kem_output.as_slice().len(), kem_ct_len(config.0))?;
        self.0.hpke_open(config, input, sk_r, info, aad)
    }
    fn hpke_setup_sender_and_export(
        &self,
        config: HpkeConfig,
        pk_r: &[u8],
        info: &[u8],
        exporter_context: &[u8],
        exporter_length: usize,
    ) -> Result<(KemOutput, ExporterSecret), CryptoError> {
        check(pk_r.len(), kem_pub_len(config.0))?;
        self.0.hpke_setup_sender_and_export(config, pk_r, info, exporter_context, exporter_length)
    }
    fn hpke_setup_receiver_and_export(
        &self,
        config: HpkeConfig,
        enc: &[u8],
        sk_r: &[u8],
        info: &[u8],
        exporter_context: &[u8],
        exporter_length: usize,
    ) -> Result<ExporterSecret, CryptoError> {
        check(enc.len(), kem_ct_len(config.0))?;
        self.0.hpke_setup_receiver_and_export(config, enc, sk_r, info, exporter_context, exporter_length)
    }
    fn derive_hpke_keypair(&self, config: HpkeConfig, ikm: &[u8]) -> Result<HpkeKeyPair, CryptoError> {
        self.0.derive_hpke_keypair(config, ikm)
    }
}

impl OpenMlsRand for SafeCrypto {
    type Error = <CryptoProvider as OpenMlsRand>::Error;
    fn random_array<const N: usize>(&self) -> Result<[u8; N], Self::Error> {
        self.0.random_array()
    }
    fn random_vec(&self, len: usize) -> Result<Vec<u8>, Self::Error> {
        self.0.random_vec(len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openmls_traits::types::{HpkeAeadType, HpkeKdfType};
    const SUITE: HpkeConfig = HpkeConfig(HpkeKemType::XWingKemDraft6, HpkeKdfType::HkdfSha256, HpkeAeadType::ChaCha20Poly1305);

    #[test]
    fn wrong_sizes_are_errors_not_crashes() {
        let c = SafeCrypto::new().unwrap();
        assert!(c.hpke_seal(SUITE, &[1; 9], b"", b"", b"x").is_err());
        assert!(c.hpke_setup_sender_and_export(SUITE, &[1; 9], b"", b"", 32).is_err());
        let kp = c.derive_hpke_keypair(SUITE, &[3; 32]).unwrap();
        let ct = HpkeCiphertext { kem_output: vec![1; 9].into(), ciphertext: vec![2; 40].into() };
        assert!(c.hpke_open(SUITE, &ct, &kp.private, b"", b"").is_err());
        assert!(c.hpke_setup_receiver_and_export(SUITE, &[1; 9], &kp.private, b"", b"", 32).is_err());
        assert!(c.verify_signature(SignatureScheme::ED25519, b"m", &[1; 9], &[0; 64]).is_err());
        assert!(c.verify_signature(SignatureScheme::ED25519, b"m", &[1; 32], &[0; 9]).is_err());
        assert!(c.aead_decrypt(AeadType::ChaCha20Poly1305, &[1; 9], &[0; 20], &[0; 12], b"").is_err());
        // Right sizes still work.
        let sealed = c.hpke_seal(SUITE, &kp.public, b"i", b"a", b"hello").unwrap();
        assert_eq!(c.hpke_open(SUITE, &sealed, &kp.private, b"i", b"a").unwrap(), b"hello");
    }
}
