use app::services::web_push::{Receiver, VapidKey, encrypt, encrypt_with};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::testing::prelude::*;
use ring::agreement::{ECDH_P256, EphemeralPrivateKey, UnparsedPublicKey, agree_ephemeral};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey as VerifyKey};

fn b64(text: &str) -> Vec<u8> {
    URL_SAFE_NO_PAD
        .decode(text.replace([' ', '\n'], ""))
        .expect("base64url")
}

/// RFC 8291, Section 5 and Appendix A: "When I grow up, I want to be a watermelon".
#[test]
fn the_body_matches_the_rfc_8291_example() {
    let ua_public = b64("BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4");
    let auth = b64("BTBZMqHH6r4Tts7J_aSIgg");
    let as_public = b64("BP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A8");
    let ecdh_secret = b64("kyrL1jIIOHEzg3sM2ZWRHDRB62YACZhhSlknJ672kSs");
    let salt: [u8; 16] = b64("DGv6ra1nlYgDCS1FRnbzlw").try_into().unwrap();
    let receiver = Receiver {
        p256dh: &ua_public,
        auth: &auth,
    };

    let body = encrypt_with(
        &ecdh_secret,
        &as_public,
        &receiver,
        &salt,
        b"When I grow up, I want to be a watermelon",
    )
    .expect("encrypts");

    assert_eq!(
        URL_SAFE_NO_PAD.encode(body),
        "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN"
    );
}

/// A browser of the test decrypts what the server sent, with its own private key.
#[test]
fn a_browser_decrypts_the_payload() {
    let rng = SystemRandom::new();
    let browser = EphemeralPrivateKey::generate(&ECDH_P256, &rng).unwrap();
    let p256dh = browser.compute_public_key().unwrap().as_ref().to_vec();
    let auth = [7u8; 16];
    let payload = br#"{"title":"@nora quer rodar git push"}"#;

    let body = encrypt(
        &Receiver {
            p256dh: &p256dh,
            auth: &auth,
        },
        payload,
    )
    .expect("encrypts");

    let salt: [u8; 16] = body[..16].try_into().unwrap();
    assert_eq!(u32::from_be_bytes(body[16..20].try_into().unwrap()), 4096);
    assert_eq!(body[20], 65);
    let sender = &body[21..86];
    let secret = agree_ephemeral(browser, &UnparsedPublicKey::new(&ECDH_P256, sender), |s| s.to_vec()).unwrap();
    // The browser reaches the same ECDH secret from its side, so the same keys give the same record and tag.
    let reencrypted = encrypt_with(
        &secret,
        sender,
        &Receiver {
            p256dh: &p256dh,
            auth: &auth,
        },
        &salt,
        payload,
    )
    .unwrap();
    assert_eq!(reencrypted, body);
}

#[test]
fn the_vapid_token_verifies_with_the_public_key() {
    let key = VapidKey::from_pkcs8(&VapidKey::generate_pkcs8().unwrap()).unwrap();
    let now: laravel::time::Timestamp = "2026-12-09T12:00:00Z".parse().unwrap();

    let header = key
        .authorization(
            "https://fcm.googleapis.com/fcm/send/abc:def",
            "mailto:regents@localhost",
            now,
        )
        .unwrap();

    let (token, k) = header.strip_prefix("vapid t=").unwrap().split_once(", k=").unwrap();
    assert_eq!(k, key.public_key());
    let parts: Vec<&str> = token.split('.').collect();
    let claims: serde_json::Value = serde_json::from_slice(&b64(parts[1])).unwrap();
    assert_eq!(claims["aud"], "https://fcm.googleapis.com");
    assert_eq!(claims["exp"], now.as_second() + 12 * 3600);
    let signed = format!("{}.{}", parts[0], parts[1]);
    VerifyKey::new(&ECDSA_P256_SHA256_FIXED, b64(k))
        .verify(signed.as_bytes(), &b64(parts[2]))
        .expect("the signature verifies");
}

/// A push through a real push service, by hand: `WEB_PUSH_KEY` is a file with the PKCS#8 key (made when missing, and
/// the test prints its public key for the browser), `WEB_PUSH_SUBSCRIPTION` the JSON of `PushSubscription.toJSON()`.
#[laravel::test]
#[ignore = "needs a browser subscription and the network"]
async fn a_real_push_service_accepts_the_push(_app: Application) {
    use app::services::web_push::{Delivery, Push, send};

    let key_path = std::env::var("WEB_PUSH_KEY").expect("WEB_PUSH_KEY");
    if !std::path::Path::new(&key_path).exists() {
        std::fs::write(&key_path, VapidKey::generate_pkcs8().unwrap()).unwrap();
    }
    let key = VapidKey::from_pkcs8(&std::fs::read(&key_path).unwrap()).unwrap();
    println!("applicationServerKey={}", key.public_key());
    let Ok(subscription) = std::env::var("WEB_PUSH_SUBSCRIPTION") else {
        return;
    };
    let subscription: serde_json::Value = serde_json::from_str(&subscription).unwrap();
    let p256dh = b64(subscription["keys"]["p256dh"].as_str().unwrap());
    let auth = b64(subscription["keys"]["auth"].as_str().unwrap());
    let payload = serde_json::json!({
        "title": "@nora quer rodar git push",
        "body": "regents · #produto · expira em 30 min",
        "tag": "approval-1",
        "url": "/",
        "urgent": true,
        "silent": true,
    })
    .to_string();

    let delivery = send(
        &Push {
            endpoint: subscription["endpoint"].as_str().unwrap(),
            receiver: Receiver {
                p256dh: &p256dh,
                auth: &auth,
            },
            payload: payload.as_bytes(),
            ttl: 1800,
            urgent: true,
            topic: None,
        },
        &key,
        "mailto:regents@localhost",
    )
    .await
    .unwrap();

    println!("delivery={delivery:?}");
    assert_eq!(delivery, Delivery::Accepted);
}
