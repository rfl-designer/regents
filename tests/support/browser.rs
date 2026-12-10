use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::agreement::{ECDH_P256, EphemeralPrivateKey, UnparsedPublicKey, agree_ephemeral};
use ring::rand::{SecureRandom, SystemRandom};
use ring::{aead, hkdf};

/// A browser that took a push subscription: it holds the private key and reads what the server sent (RFC 8291).
pub struct Browser {
    private: EphemeralPrivateKey,
    pub p256dh: String,
    pub auth: String,
    auth_bytes: [u8; 16],
    public: Vec<u8>,
}

struct Len(usize);

impl hkdf::KeyType for Len {
    fn len(&self) -> usize {
        self.0
    }
}

fn expand(prk: &hkdf::Prk, info: &[u8], len: usize) -> Vec<u8> {
    let mut out = vec![0; len];
    prk.expand(&[info], Len(len)).unwrap().fill(&mut out).unwrap();
    out
}

impl Browser {
    pub fn new() -> Self {
        let rng = SystemRandom::new();
        let private = EphemeralPrivateKey::generate(&ECDH_P256, &rng).unwrap();
        let public = private.compute_public_key().unwrap().as_ref().to_vec();
        let mut auth_bytes = [0u8; 16];
        rng.fill(&mut auth_bytes).unwrap();

        Self {
            private,
            p256dh: URL_SAFE_NO_PAD.encode(&public),
            auth: URL_SAFE_NO_PAD.encode(auth_bytes),
            auth_bytes,
            public,
        }
    }

    /// The text the browser reads from the body of one push. The key serves one push.
    pub fn read(self, body: &[u8]) -> String {
        let salt = &body[..16];
        assert_eq!(body[20], 65, "the key id is the public key of the server");
        let sender = &body[21..86];
        let secret = agree_ephemeral(self.private, &UnparsedPublicKey::new(&ECDH_P256, sender), |s| {
            s.to_vec()
        })
        .unwrap();

        let key_prk = hkdf::Salt::new(hkdf::HKDF_SHA256, &self.auth_bytes).extract(&secret);
        let key_info = [b"WebPush: info\0".as_slice(), &self.public, sender].concat();
        let ikm = expand(&key_prk, &key_info, 32);
        let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(&ikm);
        let cek = expand(&prk, b"Content-Encoding: aes128gcm\0", 16);
        let nonce = expand(&prk, b"Content-Encoding: nonce\0", 12);

        let key = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_128_GCM, &cek).unwrap());
        let mut record = body[86..].to_vec();
        let plain = key
            .open_in_place(
                aead::Nonce::try_assume_unique_for_key(&nonce).unwrap(),
                aead::Aad::empty(),
                &mut record,
            )
            .expect("the browser opens the record");
        let end = plain.iter().rposition(|byte| *byte != 0).expect("a delimiter");
        assert_eq!(plain[end], 2, "the last record ends with the delimiter 0x02");

        String::from_utf8(plain[..end].to_vec()).unwrap()
    }
}
