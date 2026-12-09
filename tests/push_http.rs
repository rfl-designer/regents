mod support;

use app::models::{PushSubscription, User};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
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

#[laravel::test]
async fn each_user_lists_only_their_own_browsers(app: Application) -> laravel::Result<()> {
    let ana = User::factory().create().await?;
    let bia = User::factory().create().await?;
    subscribe_as(&app, &ana, "https://push.test/ana")
        .await
        .assert_status(201);
    subscribe_as(&app, &bia, "https://push.test/bia")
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
    assert!(only["last_success_at"].is_null());
    assert!(
        only.get("endpoint").is_none() && only.get("auth").is_none(),
        "the secrets do not leave"
    );

    Ok(())
}

#[laravel::test]
async fn a_user_revokes_their_own_browser_and_not_the_one_of_another(app: Application) -> laravel::Result<()> {
    let ana = User::factory().create().await?;
    let bia = User::factory().create().await?;
    subscribe_as(&app, &ana, "https://push.test/ana")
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
    let ana = User::factory().create().await?;
    let bia = User::factory().create().await?;

    subscribe_as(&app, &ana, "https://push.test/shared")
        .await
        .assert_status(201);
    subscribe_as(&app, &ana, "https://push.test/shared")
        .await
        .assert_status(201);
    assert_eq!(PushSubscription::query().count().await?, 1);

    subscribe_as(&app, &bia, "https://push.test/shared")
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
    let ana = User::factory().create().await?;
    for index in 0..21 {
        subscribe_as(&app, &ana, &format!("https://push.test/n{index}"))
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
    assert!(!endpoints.contains(&"https://push.test/n0".to_owned()));
    assert!(endpoints.contains(&"https://push.test/n20".to_owned()));

    Ok(())
}

#[laravel::test]
async fn a_subscription_with_a_bad_key_or_a_plain_http_endpoint_is_refused(app: Application) -> laravel::Result<()> {
    let ana = User::factory().create().await?;
    let browser = Browser::new();

    app.post("/push/subscriptions")
        .acting_as(&ana)
        .json(json!({ "endpoint": "https://push.test/a", "p256dh": "AAAA", "auth": browser.auth }))
        .await
        .assert_status(422);
    app.post("/push/subscriptions")
        .acting_as(&ana)
        .json(body("http://push.test/a", &browser))
        .await
        .assert_status(422);
    app.post("/push/subscriptions")
        .acting_as(&ana)
        .json(json!({ "endpoint": "https://push.test/a" }))
        .await
        .assert_status(422);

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
