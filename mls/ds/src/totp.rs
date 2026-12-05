// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! 휴대폰 6자리 코드 (RFC 6238 TOTP, SHA-1, 30 s, 6 digits): what Google
//! Authenticator, Microsoft Authenticator and 1Password all read from a QR
//! code / `otpauth://` link. Used only for operator log-in (admin page).
use hmac::{Hmac, Mac};
use sha1::Sha1;

pub const STEP: u64 = 30;

/// RFC 4648 base32 without padding (what authenticator apps take).
pub fn base32(b: &[u8]) -> String {
    const A: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut out = String::new();
    let (mut buf, mut bits) = (0u32, 0u32);
    for &x in b {
        buf = (buf << 8) | x as u32;
        bits += 8;
        while bits >= 5 {
            out.push(A[((buf >> (bits - 5)) & 31) as usize] as char);
            bits -= 5;
        }
    }
    if bits > 0 {
        out.push(A[((buf << (5 - bits)) & 31) as usize] as char);
    }
    out
}

pub fn base32_decode(s: &str) -> Option<Vec<u8>> {
    let (mut buf, mut bits, mut out) = (0u32, 0u32, Vec::new());
    for c in s.chars().filter(|c| !c.is_whitespace() && *c != '=') {
        let v = match c.to_ascii_uppercase() {
            c @ 'A'..='Z' => c as u32 - 'A' as u32,
            c @ '2'..='7' => c as u32 - '2' as u32 + 26,
            _ => return None,
        };
        buf = (buf << 5) | v;
        bits += 5;
        if bits >= 8 {
            out.push((buf >> (bits - 8)) as u8);
            bits -= 8;
        }
    }
    Some(out)
}

/// The code for time step `step` (RFC 4226 HOTP).
pub fn code_at(secret: &[u8], step: u64) -> u32 {
    let mut m = <Hmac<Sha1> as Mac>::new_from_slice(secret).expect("any key size");
    m.update(&step.to_be_bytes());
    let h = m.finalize().into_bytes();
    let o = (h[19] & 0x0f) as usize;
    let v = u32::from_be_bytes([h[o] & 0x7f, h[o + 1], h[o + 2], h[o + 3]]);
    v % 1_000_000
}

/// Which time step `given` matches (now, or one step either side for a
/// phone clock that is a little off), if any. Compared in constant time.
pub fn check(secret: &[u8], given: &str, now: u64) -> Option<u64> {
    let given = given.trim().replace(' ', "");
    if given.len() != 6 || !given.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let t = now / STEP;
    let mut hit = None;
    for s in [t.saturating_sub(1), t, t + 1] {
        let want = format!("{:06}", code_at(secret, s));
        if crate::ct_eq(want.as_bytes(), given.as_bytes()) {
            hit = Some(s);
        }
    }
    hit
}

/// otpauth:// link for the authenticator app (also shown as text).
pub fn link(issuer: &str, name: &str, secret: &[u8]) -> String {
    let enc = |s: &str| s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>();
    format!("otpauth://totp/{}:{}?secret={}&issuer={}&digits=6&period=30", enc(issuer), enc(name), base32(secret), enc(issuer))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rfc6238_vectors() {
        // RFC 6238 appendix B, SHA-1 secret "12345678901234567890" (8 digits there; last 6 here).
        let k = b"12345678901234567890";
        assert_eq!(code_at(k, 59 / 30), 287082);
        assert_eq!(code_at(k, 1111111109 / 30), 81804);
        assert_eq!(code_at(k, 1234567890 / 30), 5924);
        assert_eq!(code_at(k, 2000000000 / 30), 279037);
        assert_eq!(base32(b"foobar"), "MZXW6YTBOI");
        assert_eq!(base32_decode("MZXW6YTBOI").unwrap(), b"foobar");
        let now = 1_700_000_000;
        let c = format!("{:06}", code_at(k, now / 30));
        assert_eq!(check(k, &c, now), Some(now / 30));
        assert_eq!(check(k, &c, now + 30), Some(now / 30));
        assert_eq!(check(k, &c, now + 95), None);
        assert_eq!(check(k, "12a456", now), None);
    }
}
