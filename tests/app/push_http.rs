use crate::support;

use app::models::{PushSubscription, User};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::http::client::{self, Request};
use laravel::model::update;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use support::browser::Browser;

fn body(endpoint: &str, browser: &Browser) -> Value {
    json!({ "endpoint": endpoint, "p256dh": browser.p256dh, "auth": browser.auth, "browser": "Chrome no Mac" })
}

async fn subscribe_as(app: &Application, user: &User, endpoint: &str) -> TestResponse {
    app.post("/push/subscriptions")
        .acting_as(user)
        .json(body(endpoint, &Browser::new()))
        .await
}

fn requests_to(sent: &[Request], endpoint: &str) -> Vec<Request> {
    sent.iter()
        .filter(|request| request.url() == endpoint)
        .cloned()
        .collect()
}

#[laravel::test]
async fn a_new_browser_gets_one_push_that_says_the_notifications_are_on(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("fcm.googleapis.com/*", 201);
    let ana = User::factory().create().await?;
    let other = "https://fcm.googleapis.com/fcm/send/other";
    let mine = "https://fcm.googleapis.com/fcm/send/mine";
    subscribe_as(&app, &ana, other).await.assert_status(201);
    let before = requests_to(&http.sent(), other).len();

    subscribe_as(&app, &ana, mine).await.assert_status(201);

    assert_eq!(
        requests_to(&http.sent(), mine).len(),
        1,
        "the new browser gets the confirmation"
    );
    assert_eq!(
        requests_to(&http.sent(), other).len(),
        before,
        "the other browsers hear nothing of it"
    );

    Ok(())
}

#[laravel::test]
async fn sending_the_same_browser_again_gets_no_second_confirmation(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("fcm.googleapis.com/*", 201);
    let ana = User::factory().create().await?;
    let bia = User::factory().create().await?;
    let mine = "https://fcm.googleapis.com/fcm/send/mine";

    subscribe_as(&app, &ana, mine).await.assert_status(201);
    subscribe_as(&app, &ana, mine).await.assert_status(201);
    assert_eq!(requests_to(&http.sent(), mine).len(), 1, "a page load sends nothing");

    subscribe_as(&app, &bia, mine).await.assert_status(201);
    assert_eq!(
        requests_to(&http.sent(), mine).len(),
        2,
        "another User on the browser gets their own"
    );

    Ok(())
}

#[laravel::test]
async fn inside_the_do_not_disturb_the_new_browser_gets_no_confirmation(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("fcm.googleapis.com/*", 201);
    let mut ana = User::factory().create().await?;
    update!(ana {
        dnd_until: laravel::now().timestamp() + 30.minutes()
    })
    .await?;

    subscribe_as(&app, &ana, "https://fcm.googleapis.com/fcm/send/mine")
        .await
        .assert_status(201);

    assert_eq!(http.sent().len(), 0);

    Ok(())
}

#[laravel::test]
async fn each_user_lists_only_their_own_browsers(app: Application) -> laravel::Result<()> {
    let _http = client::fake();
    let ana = User::factory().create().await?;
    let bia = User::factory().create().await?;
    subscribe_as(&app, &ana, "https://fcm.googleapis.com/fcm/send/ana")
        .await
        .assert_status(201);
    subscribe_as(&app, &bia, "https://fcm.googleapis.com/fcm/send/bia")
        .await
        .assert_status(201);

    let listed = app.get("/push/subscriptions").acting_as(&ana).await;

    listed.assert_status(200);
    let listed = listed.json();
    let [only] = listed["subscriptions"].as_array().unwrap().as_slice() else {
        panic!("one browser: {listed}");
    };
    assert_eq!(only["browser"], "Chrome no Mac");
    assert!(only["created_at"].is_string());
    assert!(
        only["last_success_at"].is_string(),
        "the confirmation push already went through"
    );
    assert!(
        only.get("endpoint").is_none() && only.get("auth").is_none(),
        "the secrets do not leave"
    );

    Ok(())
}

#[laravel::test]
async fn a_user_revokes_their_own_browser_and_not_the_one_of_another(app: Application) -> laravel::Result<()> {
    let _http = client::fake();
    let ana = User::factory().create().await?;
    let bia = User::factory().create().await?;
    subscribe_as(&app, &ana, "https://fcm.googleapis.com/fcm/send/ana")
        .await
        .assert_status(201);
    let mine = PushSubscription::query().first_or_fail().await?;

    app.delete(format!("/push/subscriptions/{}", mine.id))
        .acting_as(&bia)
        .await
        .assert_status(404);
    assert_eq!(
        PushSubscription::query().count().await?,
        1,
        "the foreign revoke changed nothing"
    );

    app.delete(format!("/push/subscriptions/{}", mine.id))
        .acting_as(&ana)
        .await
        .assert_status(204);
    assert_eq!(PushSubscription::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn the_same_endpoint_twice_leaves_one_row_that_belongs_to_the_last_user(app: Application) -> laravel::Result<()> {
    let _http = client::fake();
    let ana = User::factory().create().await?;
    let bia = User::factory().create().await?;

    subscribe_as(&app, &ana, "https://fcm.googleapis.com/fcm/send/shared")
        .await
        .assert_status(201);
    subscribe_as(&app, &ana, "https://fcm.googleapis.com/fcm/send/shared")
        .await
        .assert_status(201);
    assert_eq!(PushSubscription::query().count().await?, 1);

    subscribe_as(&app, &bia, "https://fcm.googleapis.com/fcm/send/shared")
        .await
        .assert_status(201);
    let row = PushSubscription::query().first_or_fail().await?;
    assert_eq!((PushSubscription::query().count().await?, row.user_id), (1, bia.id));
    let ana_list = app.get("/push/subscriptions").acting_as(&ana).await.json();
    assert!(ana_list["subscriptions"].as_array().unwrap().is_empty());

    Ok(())
}

#[laravel::test]
async fn the_twenty_first_browser_pushes_the_oldest_out(app: Application) -> laravel::Result<()> {
    let _http = client::fake();
    let ana = User::factory().create().await?;
    for index in 0..21 {
        subscribe_as(&app, &ana, &format!("https://fcm.googleapis.com/fcm/send/n{index}"))
            .await
            .assert_status(201);
        app.travel(1.seconds());
    }

    let endpoints: Vec<String> = PushSubscription::query()
        .order_by(PushSubscription::id)
        .get()
        .await?
        .into_iter()
        .map(|subscription| subscription.endpoint)
        .collect();

    assert_eq!(endpoints.len(), 20);
    assert!(!endpoints.contains(&"https://fcm.googleapis.com/fcm/send/n0".to_owned()));
    assert!(endpoints.contains(&"https://fcm.googleapis.com/fcm/send/n20".to_owned()));

    Ok(())
}

#[laravel::test]
async fn a_subscription_with_a_bad_key_or_a_plain_http_endpoint_is_refused(app: Application) -> laravel::Result<()> {
    let ana = User::factory().create().await?;
    let browser = Browser::new();

    app.post("/push/subscriptions")
        .acting_as(&ana)
        .json(json!({ "endpoint": "https://fcm.googleapis.com/fcm/send/a", "p256dh": "AAAA", "auth": browser.auth }))
        .await
        .assert_status(422);
    app.post("/push/subscriptions")
        .acting_as(&ana)
        .json(body("http://fcm.googleapis.com/fcm/send/a", &browser))
        .await
        .assert_status(422);
    app.post("/push/subscriptions")
        .acting_as(&ana)
        .json(json!({ "endpoint": "https://fcm.googleapis.com/fcm/send/a" }))
        .await
        .assert_status(422);

    assert_eq!(PushSubscription::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn only_the_push_services_of_the_browsers_take_a_subscription(app: Application) -> laravel::Result<()> {
    let _http = client::fake();
    let ana = User::factory().create().await?;

    for endpoint in [
        "https://169.254.169.254/latest/meta-data/",
        "https://127.0.0.1:51907/login",
        "https://push.test/send/a",
        "https://fcm.googleapis.com.evil.test/fcm/send/a",
        "https://fcm.googleapis.com:8443/fcm/send/a",
        "https://fcm.googleapis.com@127.0.0.1/fcm/send/a",
    ] {
        subscribe_as(&app, &ana, endpoint).await.assert_status(422);
    }
    assert_eq!(PushSubscription::query().count().await?, 0);

    for endpoint in [
        "https://fcm.googleapis.com/fcm/send/a",
        "https://updates.push.services.mozilla.com/wpush/v2/a",
        "https://web.push.apple.com/a",
        "https://wns2-par02p.notify.windows.com/w/a",
    ] {
        subscribe_as(&app, &ana, endpoint).await.assert_status(201);
    }

    Ok(())
}

#[laravel::test]
async fn an_auth_secret_of_any_size_but_16_bytes_is_refused(app: Application) -> laravel::Result<()> {
    let ana = User::factory().create().await?;
    let browser = Browser::new();

    for size in [15, 17, 32] {
        let auth = URL_SAFE_NO_PAD.encode(vec![7u8; size]);
        app.post("/push/subscriptions")
            .acting_as(&ana)
            .json(
                json!({ "endpoint": "https://fcm.googleapis.com/fcm/send/a", "p256dh": browser.p256dh, "auth": auth }),
            )
            .await
            .assert_status(422);
    }
    assert_eq!(PushSubscription::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_guest_reaches_none_of_the_routes(app: Application) -> laravel::Result<()> {
    for response in [
        app.get("/push/key").await,
        app.get("/push/subscriptions").await,
        app.post("/push/subscriptions").json(json!({})).await,
        app.delete("/push/subscriptions/1").await,
    ] {
        assert!(
            matches!(response.status().as_u16(), 302 | 401),
            "got {}",
            response.status()
        );
    }

    Ok(())
}

#[laravel::test]
async fn logging_out_drops_the_browser_it_names_and_only_when_it_is_the_own(app: Application) -> laravel::Result<()> {
    let _http = client::fake();
    let ana = User::factory().create().await?;
    let bia = User::factory().create().await?;
    let mine = "https://fcm.googleapis.com/fcm/send/ana-here";
    let other = "https://fcm.googleapis.com/fcm/send/ana-other";
    let bias = "https://fcm.googleapis.com/fcm/send/bia";
    for (user, endpoint) in [(&ana, mine), (&ana, other), (&bia, bias)] {
        subscribe_as(&app, user, endpoint).await.assert_status(201);
    }

    let logout = |endpoint: &'static str| {
        let url = format!("/logout?endpoint={}", endpoint.replace(':', "%3A").replace('/', "%2F"));
        let app = &app;
        let ana = &ana;
        async move { app.delete(&url).acting_as(ana).await }
    };
    logout(bias).await.assert_redirect_to("/login");
    assert_eq!(
        PushSubscription::query().count().await?,
        3,
        "another User's browser stays"
    );

    logout(mine).await.assert_redirect_to("/login");
    let left: Vec<String> = PushSubscription::query()
        .get()
        .await?
        .into_iter()
        .map(|row| row.endpoint)
        .collect();
    assert!(!left.contains(&mine.to_owned()) && left.contains(&other.to_owned()) && left.contains(&bias.to_owned()));

    Ok(())
}
