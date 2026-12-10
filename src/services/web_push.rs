//! Web Push to the push services of the browsers: the payload is encrypted for one subscription (RFC 8291,
//! `aes128gcm`) and the request carries a VAPID token signed by the server key (RFC 8292).

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::http::client;
use laravel::time::{Timestamp, ToSpan};
use ring::agreement::{ECDH_P256, EphemeralPrivateKey, UnparsedPublicKey, agree_ephemeral};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
use ring::{aead, hkdf};
use serde_json::json;

/// The record size of the single record each push carries; the push services take at most 4096 bytes.
const RECORD_SIZE: u32 = 4096;

#[derive(Debug, thiserror::Error)]
pub enum PushError {
    #[error("the subscription key is not a P-256 point or the auth secret is not 16 bytes")]
    BadSubscription,
    #[error("the payload does not fit in one record")]
    TooLarge,
    #[error("the VAPID key is not valid")]
    BadKey,
}

/// The keys a browser gave with its subscription: `p256dh` (uncompressed P-256 point) and `auth` (16 bytes).
pub struct Receiver<'a> {
    pub p256dh: &'a [u8],
    pub auth: &'a [u8],
}

/// Encrypts `plaintext` for `receiver` with a fresh key pair and salt.
pub fn encrypt(receiver: &Receiver, plaintext: &[u8]) -> Result<Vec<u8>, PushError> {
    let rng = SystemRandom::new();
    let private = EphemeralPrivateKey::generate(&ECDH_P256, &rng).map_err(|_| PushError::BadKey)?;
    let public = private.compute_public_key().map_err(|_| PushError::BadKey)?;
    let mut salt = [0u8; 16];
    rng.fill(&mut salt).map_err(|_| PushError::BadKey)?;
    let peer = UnparsedPublicKey::new(&ECDH_P256, receiver.p256dh);
    let secret = agree_ephemeral(private, &peer, |shared| shared.to_vec()).map_err(|_| PushError::BadSubscription)?;

    encrypt_with(&secret, public.as_ref(), receiver, &salt, plaintext)
}

/// The deterministic part of [`encrypt`]: from the ECDH secret, the sender public key and the salt, the body the push
/// service receives (the 86-byte header and one record). Public for the RFC 8291 test vector.
pub fn encrypt_with(
    ecdh_secret: &[u8],
    sender_public: &[u8],
    receiver: &Receiver,
    salt: &[u8; 16],
    plaintext: &[u8],
) -> Result<Vec<u8>, PushError> {
    if receiver.p256dh.len() != 65 || receiver.auth.len() != 16 || sender_public.len() != 65 {
        return Err(PushError::BadSubscription);
    }
    // One record: the plaintext, the 0x02 delimiter and the 16-byte tag must fit in the record size.
    if plaintext.len() + 17 > RECORD_SIZE as usize {
        return Err(PushError::TooLarge);
    }

    let key_info = [b"WebPush: info\0".as_slice(), receiver.p256dh, sender_public].concat();
    let ikm: [u8; 32] = expand(
        &hkdf::Salt::new(hkdf::HKDF_SHA256, receiver.auth).extract(ecdh_secret),
        &key_info,
    );
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(&ikm);
    let cek: [u8; 16] = expand(&prk, b"Content-Encoding: aes128gcm\0");
    let nonce: [u8; 12] = expand(&prk, b"Content-Encoding: nonce\0");

    let key = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_128_GCM, &cek).map_err(|_| PushError::BadKey)?);
    let mut record = [plaintext, &[2u8]].concat();
    key.seal_in_place_append_tag(
        aead::Nonce::assume_unique_for_key(nonce),
        aead::Aad::empty(),
        &mut record,
    )
    .map_err(|_| PushError::BadKey)?;

    let mut body = Vec::with_capacity(86 + record.len());
    body.extend_from_slice(salt);
    body.extend_from_slice(&RECORD_SIZE.to_be_bytes());
    body.push(65);
    body.extend_from_slice(sender_public);
    body.extend_from_slice(&record);

    Ok(body)
}

struct Len(usize);

impl hkdf::KeyType for Len {
    fn len(&self) -> usize {
        self.0
    }
}

fn expand<const N: usize>(prk: &hkdf::Prk, info: &[u8]) -> [u8; N] {
    let mut out = [0u8; N];
    let infos = [info];
    prk.expand(&infos, Len(N))
        .and_then(|okm| okm.fill(&mut out))
        .expect("HKDF-SHA256 gives up to 8160 bytes");
    out
}

/// The P-256 key the server signs its VAPID tokens with, kept as PKCS#8.
pub struct VapidKey {
    pair: EcdsaKeyPair,
}

impl VapidKey {
    pub fn generate_pkcs8() -> Result<Vec<u8>, PushError> {
        let document = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
            .map_err(|_| PushError::BadKey)?;
        Ok(document.as_ref().to_vec())
    }

    pub fn from_pkcs8(pkcs8: &[u8]) -> Result<Self, PushError> {
        let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8, &SystemRandom::new())
            .map_err(|_| PushError::BadKey)?;
        Ok(Self { pair })
    }

    /// The uncompressed public key, base64url: the `applicationServerKey` of the browser and the `k` of the token.
    pub fn public_key(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.pair.public_key().as_ref())
    }

    /// The `Authorization` value for a push to `endpoint`, valid for 12 hours from `now`.
    pub fn authorization(&self, endpoint: &str, subject: &str, now: Timestamp) -> Result<String, PushError> {
        let audience = url::Url::parse(endpoint)
            .map_err(|_| PushError::BadSubscription)?
            .origin()
            .ascii_serialization();
        let expires = (now + 12.hours()).as_second();
        let header = URL_SAFE_NO_PAD.encode(br#"{"typ":"JWT","alg":"ES256"}"#);
        let claims = URL_SAFE_NO_PAD.encode(json!({ "aud": audience, "exp": expires, "sub": subject }).to_string());
        let signing_input = format!("{header}.{claims}");
        let signature = self
            .pair
            .sign(&SystemRandom::new(), signing_input.as_bytes())
            .map_err(|_| PushError::BadKey)?;

        Ok(format!(
            "vapid t={signing_input}.{}, k={}",
            URL_SAFE_NO_PAD.encode(signature.as_ref()),
            self.public_key()
        ))
    }
}

/// How the push service answered.
#[derive(Debug, PartialEq, Eq)]
pub enum Delivery {
    Accepted,
    /// 404 or 410: the subscription is over and leaves the list.
    Gone,
    Failed(u16),
}

pub struct Push<'a> {
    pub endpoint: &'a str,
    pub receiver: Receiver<'a>,
    pub payload: &'a [u8],
    /// Seconds the push service keeps the message while the browser is away.
    pub ttl: u32,
    pub urgent: bool,
    /// A later push with the same topic replaces this one while it waits at the push service.
    pub topic: Option<&'a str>,
}

pub async fn send(push: &Push<'_>, key: &VapidKey, subject: &str) -> laravel::Result<Delivery> {
    let body = encrypt(&push.receiver, push.payload).map_err(|error| laravel::Error::msg(error.to_string()))?;
    let authorization = key
        .authorization(push.endpoint, subject, laravel::now().into())
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
    let mut request = client::post(push.endpoint)
        .header("authorization", authorization)
        .header("content-encoding", "aes128gcm")
        .header("ttl", push.ttl.to_string())
        .header("urgency", if push.urgent { "high" } else { "normal" })
        .timeout(10.seconds());
    if let Some(topic) = push.topic {
        request = request.header("topic", topic);
    }
    let response = request.body(body, "application/octet-stream").await?;
    let status = response.status().as_u16();
    tracing::info!(
        status,
        host = push.endpoint.split('/').nth(2).unwrap_or_default(),
        "push sent"
    );

    Ok(match status {
        200..=299 => Delivery::Accepted,
        404 | 410 => Delivery::Gone,
        _ => {
            tracing::warn!(status, body = %response.text(), "push service refused a push");
            Delivery::Failed(status)
        }
    })
}
