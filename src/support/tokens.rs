use sha2::{Digest, Sha256};

/// The SHA-256 of a URL token, in hex. The database keeps only this, never the token itself.
pub fn token_hash(token: &str) -> String {
    hex::encode(Sha256::digest(token))
}

const USER_CODE_ALPHABET: &str = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const USER_CODE_LENGTH: usize = 8;

/// A pairing code typed by hand: 8 characters of an alphabet without `0`, `O`, `1` and `I`.
pub fn user_code() -> String {
    // Each alphanumeric is equally likely, so keeping only the alphabet's characters stays unbiased...
    laravel::str::random(256)
        .chars()
        .filter(|character| USER_CODE_ALPHABET.contains(*character))
        .take(USER_CODE_LENGTH)
        .collect()
}

pub fn normalize_user_code(raw: &str) -> Option<String> {
    let code: String = raw
        .chars()
        .filter(|character| *character != '-')
        .collect::<String>()
        .to_uppercase();

    (code.chars().count() == USER_CODE_LENGTH && code.chars().all(|character| USER_CODE_ALPHABET.contains(character)))
        .then_some(code)
}

/// `XXXX-XXXX`, from a normalized code.
pub fn format_user_code(code: &str) -> String {
    let (head, tail) = code.split_at(USER_CODE_LENGTH / 2);

    format!("{head}-{tail}")
}
