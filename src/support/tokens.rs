use sha2::{Digest, Sha256};

/// The SHA-256 of a URL token, in hex. The database keeps only this, never the token itself.
pub fn token_hash(token: &str) -> String {
    hex::encode(Sha256::digest(token))
}
