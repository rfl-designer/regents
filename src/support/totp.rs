//! The TOTP of RFC 6238 with the defaults every authenticator app reads: SHA-1, 6 digits, a step of 30 seconds.

use ring::hmac;
use ring::rand::{SecureRandom, SystemRandom};
use url::form_urlencoded::byte_serialize;

const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
pub const STEP_SECONDS: i64 = 30;
const DIGITS: u32 = 6;
const SECRET_BYTES: usize = 20;

/// 160 bits, the size RFC 4226 recommends.
pub fn new_secret() -> [u8; SECRET_BYTES] {
    let mut secret = [0; SECRET_BYTES];
    SystemRandom::new()
        .fill(&mut secret)
        .expect("the system random source is available");

    secret
}

/// RFC 4648 Base32, without the `=` padding the apps do not want.
pub fn base32(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(5) * 8);
    let (mut buffer, mut bits) = (0u32, 0u32);
    for byte in bytes {
        buffer = (buffer << 8) | u32::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            text.push(ALPHABET[((buffer >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        text.push(ALPHABET[((buffer << (5 - bits)) & 31) as usize] as char);
    }

    text
}

/// The inverse of [`base32`]. It ignores case, spaces and padding, as a person types it.
pub fn from_base32(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() * 5 / 8);
    let (mut buffer, mut bits) = (0u32, 0u32);
    for character in text
        .chars()
        .filter(|character| !character.is_whitespace() && *character != '=')
    {
        let value = ALPHABET
            .iter()
            .position(|letter| *letter as char == character.to_ascii_uppercase())?;
        buffer = (buffer << 5) | value as u32;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            bytes.push((buffer >> bits) as u8);
        }
    }

    Some(bytes)
}

/// The HOTP of RFC 4226 for one step, with the leading zeros.
pub fn code_at(secret: &[u8], step: i64) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, secret);
    let digest = hmac::sign(&key, &step.to_be_bytes());
    let digest = digest.as_ref();
    let offset = (digest[digest.len() - 1] & 0x0f) as usize;
    let binary = u32::from_be_bytes([
        digest[offset],
        digest[offset + 1],
        digest[offset + 2],
        digest[offset + 3],
    ]) & 0x7fff_ffff;

    format!("{:0width$}", binary % 10u32.pow(DIGITS), width = DIGITS as usize)
}

pub fn step_of(unix_seconds: i64) -> i64 {
    unix_seconds.div_euclid(STEP_SECONDS)
}

/// The step the code belongs to, one step of clock drift either way.
pub fn matching_step(secret: &[u8], code: &str, now_step: i64) -> Option<i64> {
    let code = code.trim();
    // A stored secret that does not decode to 160 bits would be a key anyone can guess.
    if secret.len() != SECRET_BYTES || code.len() != DIGITS as usize || !code.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }

    (now_step - 1..=now_step + 1).find(|step| equal(code_at(secret, *step).as_bytes(), code.as_bytes()))
}

/// The URI the apps read from the QR code.
pub fn otpauth_uri(email: &str, secret_base32: &str) -> String {
    let label: String = byte_serialize(email.as_bytes()).collect::<String>().replace('+', "%20");

    format!("otpauth://totp/Regents:{label}?secret={secret_base32}&issuer=Regents")
}

fn equal(left: &[u8], right: &[u8]) -> bool {
    left.len() == right.len() && left.iter().zip(right).fold(0u8, |diff, (a, b)| diff | (a ^ b)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    const RFC_SECRET: &[u8] = b"12345678901234567890";

    #[test]
    fn the_codes_match_the_sha1_vectors_of_rfc_6238() {
        let vectors = [
            (59, "94287082"),
            (1_111_111_109, "07081804"),
            (1_111_111_111, "14050471"),
            (1_234_567_890, "89005924"),
            (2_000_000_000, "69279037"),
            (20_000_000_000, "65353130"),
        ];

        for (time, eight_digits) in vectors {
            assert_eq!(code_at(RFC_SECRET, step_of(time)), eight_digits[2..], "T = {time}");
        }
    }

    #[test]
    fn base32_follows_rfc_4648_and_comes_back() {
        assert_eq!(base32(b"foobar"), "MZXW6YTBOI");
        assert_eq!(base32(b"f"), "MY");
        assert_eq!(from_base32("mzxw 6ytb oi======"), Some(b"foobar".to_vec()));
        assert_eq!(from_base32("MZXW1"), None);

        let secret = new_secret();
        assert_eq!(from_base32(&base32(&secret)), Some(secret.to_vec()));
        assert_eq!(base32(&secret).len(), 32);
    }

    #[test]
    fn a_code_holds_one_step_before_and_after_but_not_two() {
        let now = step_of(1_234_567_890);

        assert_eq!(matching_step(RFC_SECRET, &code_at(RFC_SECRET, now), now), Some(now));
        assert_eq!(
            matching_step(RFC_SECRET, &code_at(RFC_SECRET, now - 1), now),
            Some(now - 1)
        );
        assert_eq!(
            matching_step(RFC_SECRET, &code_at(RFC_SECRET, now + 1), now),
            Some(now + 1)
        );
        assert_eq!(matching_step(RFC_SECRET, &code_at(RFC_SECRET, now - 2), now), None);
        assert_eq!(matching_step(RFC_SECRET, "12345", now), None);
        assert_eq!(matching_step(RFC_SECRET, "abcdef", now), None);
        assert_eq!(matching_step(&[], &code_at(&[], now), now), None);
    }

    #[test]
    fn the_uri_names_regents_and_encodes_the_email() {
        assert_eq!(
            otpauth_uri("ana+1@example.com", "MZXW6YTBOI"),
            "otpauth://totp/Regents:ana%2B1%40example.com?secret=MZXW6YTBOI&issuer=Regents"
        );
    }
}
