// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Who is who (step 3).
//!
//! Every person has one identity key (Ed25519), the same on all their phones.
//! It signs each phone's MLS signing key. The signed statement travels inside
//! the phone's MLS credential, so every member checks it for every phone, and
//! nobody (the server included) can slip in a phone that the person's own
//! key didn't sign.
//!
//! Credential bytes: "user/device" 0x00 identity-key(32) signature(64).
//! The first identity key seen for a person is remembered ("pinned"). If it
//! ever changes, adding them is refused until the user looks (safety number).
use burumy_mls_proto::cert_payload;
use openmls_traits::{
    crypto::OpenMlsCrypto,
    types::{HashType, SignatureScheme},
};

/// A phone's credential bytes.
pub fn encode(ident: &str, uik_pub: &[u8], sig: &[u8]) -> Vec<u8> {
    let mut v = ident.as_bytes().to_vec();
    v.push(0);
    v.extend_from_slice(uik_pub);
    v.extend_from_slice(sig);
    v
}

/// "user/device" part of credential bytes (also for broken ones: shown, never trusted).
pub fn ident_of(cred: &[u8]) -> String {
    let end = cred.iter().position(|b| *b == 0).unwrap_or(cred.len());
    String::from_utf8_lossy(&cred[..end]).into_owned()
}

/// The person's identity key carried in a phone's credential (not checked).
pub fn uik_of(cred: &[u8]) -> Option<[u8; 32]> {
    let end = cred.iter().position(|b| *b == 0)?;
    cred.get(end + 1..end + 33)?.try_into().ok()
}

/// Check a phone's credential against its MLS signing key. Returns
/// ("user/device", identity key) when the person's key really signed it.
pub fn check(crypto: &impl OpenMlsCrypto, cred: &[u8], leaf_sign_pub: &[u8]) -> Option<(String, Vec<u8>)> {
    let end = cred.iter().position(|b| *b == 0)?;
    let ident = std::str::from_utf8(&cred[..end]).ok()?;
    let rest = &cred[end + 1..];
    if rest.len() != 32 + 64 {
        return None;
    }
    let (uik, sig) = rest.split_at(32);
    let parts: Vec<&str> = ident.split('/').collect();
    if parts.len() != 2 || parts.iter().any(|p| p.is_empty()) {
        return None;
    }
    crypto.verify_signature(SignatureScheme::ED25519, &cert_payload(ident, leaf_sign_pub), uik, sig).ok()?;
    Some((ident.to_string(), uik.to_vec()))
}

/// 64 easy-to-tell-apart emoji for the 7-emoji check (index = 6 bits).
pub const EMOJI: [&str; 64] = [
    "🐶", "🐱", "🦁", "🐴", "🦄", "🐷", "🐘", "🐰", "🐼", "🐓", "🐧", "🐢", "🐟", "🐙", "🦋", "🌷",
    "🌳", "🌵", "🍄", "🌏", "🌙", "☁️", "🔥", "🍌", "🍎", "🍓", "🌽", "🍕", "🎂", "❤️", "😀", "🤖",
    "🎩", "👓", "🔧", "🎅", "👍", "☂️", "⌛", "⏰", "🎁", "💡", "📕", "✏️", "📎", "✂️", "🔒", "🔑",
    "🔨", "☎️", "🏁", "🚂", "🚲", "✈️", "🚀", "🏆", "⚽", "🎸", "🎺", "🔔", "⚓", "🎧", "📁", "📌",
];

/// Safety number for two people: 12 groups of 5 digits + 7 emoji. Both sides
/// get the same result (keys are sorted first). Different = someone's key changed.
pub fn safety(crypto: &impl OpenMlsCrypto, a: &[u8], b: &[u8]) -> (String, Vec<&'static str>) {
    let (x, y) = if a <= b { (a, b) } else { (b, a) };
    let mut m = b"burumy safety number v0".to_vec();
    m.extend_from_slice(x);
    m.extend_from_slice(y);
    let mut h = crypto.hash(HashType::Sha2_512, &m).unwrap_or_default();
    // Slow it down a little (5000 rounds) so finding a look-alike key is costly.
    for _ in 0..5000 {
        let mut n = h.clone();
        n.extend_from_slice(x);
        h = crypto.hash(HashType::Sha2_512, &n).unwrap_or_default();
    }
    let mut digits = vec![];
    for i in 0..12 {
        let c = &h[i * 5..i * 5 + 5];
        let v = c.iter().fold(0u64, |acc, b| (acc << 8) | *b as u64) % 100_000;
        digits.push(format!("{v:05}"));
    }
    let bits = u64::from_be_bytes(h[56..64].try_into().unwrap_or([0; 8]));
    let emoji = (0..7).map(|i| EMOJI[((bits >> (i * 6)) & 63) as usize]).collect();
    (digits.join(" "), emoji)
}
