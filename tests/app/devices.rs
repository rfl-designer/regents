use app::actions::devices::{PairingError, approve_pairing, poll_pairing, start_pairing};
use app::actions::workspaces::create_workspace;
use app::events::DeviceUpdated;
use app::models::{Device, DevicePlatform, DeviceState, PairingRequest, User, Workspace};
use app::services::workspace_stream::{StreamConnection, StreamEnvelope, WorkspaceStream};
use app::support::tokens::{normalize_user_code, token_hash};
use laravel::db;
use laravel::event;
use laravel::model::update;
use laravel::task;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use regents_protocol::channel::Platform;
use regents_protocol::pairing::{StartPairing, TokenStatus};

const UNKNOWN: &str = "O código não confere.";
const EXPIRED: &str = "O código expirou. Rode regents-device pair de novo.";

struct Setup {
    user: User,
    workspace: Workspace,
}

async fn setup() -> laravel::Result<Setup> {
    let user = User::factory().create().await?;
    let workspace = db::transaction(async |tx| create_workspace(tx, &user, "Orquestra").await).await?;

    Ok(Setup { user, workspace })
}

struct Started {
    device_code: String,
    user_code: String,
}

async fn start(app: &Application, hostname: &str) -> Started {
    let response = app
        .post("/api/device/pairings")
        .json(json!({ "hostname": hostname, "platform": "macos", "daemon_version": "0.1.0" }))
        .await;
    response.assert_status(201);
    let body = response.json();

    Started {
        device_code: body["device_code"].as_str().expect("a device code").to_owned(),
        user_code: body["user_code"].as_str().expect("a user code").to_owned(),
    }
}

async fn poll(app: &Application, started: &Started) -> serde_json::Value {
    app.post("/api/device/pairings/token")
        .json(json!({ "device_code": started.device_code }))
        .await
        .json()
}

async fn approve(app: &Application, user: &User, code: &str) -> TestResponse {
    app.post(format!("/devices/pair/{code}")).acting_as(user).await
}

async fn devices_of(user: &User) -> laravel::Result<Vec<Device>> {
    Device::query()
        .filter(Device::user_id.eq(user.id))
        .order_by(Device::id)
        .get()
        .await
}

async fn paired(app: &Application, user: &User) -> laravel::Result<(Device, String)> {
    let started = start(app, "mac-da-bia").await;
    approve(app, user, &started.user_code).await.assert_redirect();
    let body = poll(app, &started).await;
    let token = body["token"].as_str().expect("a token").to_owned();

    Ok((devices_of(user).await?.remove(0), token))
}

#[laravel::test]
async fn starting_returns_both_codes_and_polling_before_the_approval_is_pending(app: Application) {
    let response = app
        .post("/api/device/pairings")
        .json(json!({ "hostname": "mac-da-bia", "platform": "macos", "daemon_version": "0.1.0" }))
        .await;

    response.assert_status(201);
    let body = response.json();
    let user_code = body["user_code"].as_str().expect("a user code");
    assert_eq!(body["device_code"].as_str().map(str::len), Some(43));
    assert!(normalize_user_code(user_code).is_some_and(|code| code.len() == 8 && user_code.as_bytes()[4] == b'-'));
    assert_eq!(
        body["approval_url"],
        json!(format!("{}/devices/pair?code={user_code}", laravel::config().app.url))
    );
    assert_eq!(
        (body["interval"].clone(), body["expires_in"].clone()),
        (json!(5), json!(600))
    );

    app.post("/api/device/pairings/token")
        .json(json!({ "device_code": body["device_code"] }))
        .await
        .assert_json(json!({ "status": "pending" }));
}

#[laravel::test]
async fn a_pairing_with_an_invalid_body_or_an_unknown_device_code_is_refused(app: Application) {
    let invalid = |body: serde_json::Value| app.post("/api/device/pairings").json(body);

    invalid(json!({ "hostname": "", "platform": "macos", "daemon_version": "0.1.0" }))
        .await
        .assert_status(422);
    invalid(json!({ "hostname": "mac", "platform": "windows", "daemon_version": "0.1.0" }))
        .await
        .assert_status(422);
    invalid(json!({ "hostname": "mac", "platform": "macos", "daemon_version": "x".repeat(41) }))
        .await
        .assert_status(422);
    app.post("/api/device/pairings/token")
        .json(json!({ "device_code": "desconhecido" }))
        .await
        .assert_status(404);
}

#[laravel::test]
async fn starting_is_limited_to_ten_a_minute_per_ip(app: Application) {
    for _ in 0..10 {
        start(&app, "mac").await;
    }

    app.post("/api/device/pairings")
        .json(json!({ "hostname": "mac", "platform": "macos", "daemon_version": "0.1.0" }))
        .await
        .assert_status(429);
}

#[laravel::test]
async fn approving_creates_the_device_and_the_token_is_delivered_once(app: Application) -> laravel::Result<()> {
    let Setup { user, workspace } = setup().await?;
    let started = start(&app, "mac-da-bia").await;

    approve(&app, &user, &started.user_code)
        .await
        .assert_redirect_to(format!("/workspaces/{}/devices", workspace.id));

    let devices = devices_of(&user).await?;
    assert_eq!(devices.len(), 1);
    let device = &devices[0];
    assert_eq!(
        (
            device.name.as_str(),
            device.platform,
            device.state,
            device.daemon_version.as_deref()
        ),
        ("mac-da-bia", DevicePlatform::Macos, DeviceState::Offline, Some("0.1.0"))
    );
    assert_eq!(device.token_hash, None);

    let approved = poll(&app, &started).await;
    let token = approved["token"].as_str().expect("a token");
    assert_eq!(
        (
            approved["status"].clone(),
            approved["approved_by"].clone(),
            approved["device"].clone()
        ),
        (
            json!("approved"),
            json!(user.name),
            json!({ "id": device.id, "name": "mac-da-bia" })
        )
    );
    assert_eq!(token.len(), 43);
    assert_eq!(
        Device::find_or_fail(device.id).await?.token_hash,
        Some(token_hash(token))
    );

    assert_eq!(poll(&app, &started).await, json!({ "status": "expired" }));

    Ok(())
}

#[laravel::test]
async fn a_hostname_of_120_characters_is_accepted_and_the_device_name_keeps_the_first_80(
    app: Application,
) -> laravel::Result<()> {
    let Setup { user, .. } = setup().await?;
    let hostname = "h".repeat(120);
    let started = start(&app, &hostname).await;

    approve(&app, &user, &started.user_code).await.assert_redirect();

    assert_eq!(devices_of(&user).await?[0].name, "h".repeat(80));

    Ok(())
}

#[laravel::test]
async fn the_three_spellings_of_a_code_are_the_same_code(app: Application) -> laravel::Result<()> {
    let Setup { user, .. } = setup().await?;
    let started = start(&app, "mac-da-bia").await;
    let spelled = [
        started.user_code.to_lowercase(),
        started.user_code.replace('-', ""),
        started.user_code.replace('-', "").to_lowercase(),
    ];

    for code in spelled {
        app.get(format!("/devices/pair/{code}"))
            .acting_as(&user)
            .await
            .assert_inertia()
            .component("devices/Pair")
            .equals("request.user_code", &started.user_code);
    }
    assert_eq!(normalize_user_code("abcd-efgh"), Some("ABCDEFGH".to_owned()));
    assert_eq!(normalize_user_code("abcdefgh"), Some("ABCDEFGH".to_owned()));
    assert_eq!(normalize_user_code("ABCD-EFG0"), None);
    assert_eq!(normalize_user_code("ABCD-EFG"), None);

    Ok(())
}

#[laravel::test]
async fn an_expired_code_is_refused_and_creates_no_device(app: Application) -> laravel::Result<()> {
    let Setup { user, .. } = setup().await?;
    let started = start(&app, "mac-da-bia").await;

    app.travel(11.minutes());

    approve(&app, &user, &started.user_code)
        .await
        .assert_inertia()
        .equals("errors.code", EXPIRED);
    assert!(devices_of(&user).await?.is_empty());
    assert_eq!(poll(&app, &started).await, json!({ "status": "expired" }));

    Ok(())
}

#[laravel::test]
async fn an_already_approved_code_is_refused_and_creates_no_second_device(app: Application) -> laravel::Result<()> {
    let Setup { user, .. } = setup().await?;
    let started = start(&app, "mac-da-bia").await;
    approve(&app, &user, &started.user_code).await.assert_redirect();

    approve(&app, &user, &started.user_code)
        .await
        .assert_inertia()
        .equals("errors.code", EXPIRED);

    assert_eq!(devices_of(&user).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn polling_eleven_minutes_after_the_approval_expires_without_a_token(app: Application) -> laravel::Result<()> {
    let Setup { user, .. } = setup().await?;
    let started = start(&app, "mac-da-bia").await;
    approve(&app, &user, &started.user_code).await.assert_redirect();

    app.travel(11.minutes());

    assert_eq!(poll(&app, &started).await, json!({ "status": "expired" }));
    assert_eq!(devices_of(&user).await?[0].token_hash, None);

    Ok(())
}

#[laravel::test]
async fn a_device_revoked_before_the_first_poll_gets_no_token(app: Application) -> laravel::Result<()> {
    let Setup { user, workspace } = setup().await?;
    let started = start(&app, "mac-da-bia").await;
    approve(&app, &user, &started.user_code).await.assert_redirect();
    let device = devices_of(&user).await?.remove(0);
    app.delete(format!("/workspaces/{}/devices/{}", workspace.id, device.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    assert_eq!(poll(&app, &started).await, json!({ "status": "expired" }));
    assert_eq!(Device::find_or_fail(device.id).await?.token_hash, None);

    Ok(())
}

#[laravel::test]
async fn an_unknown_or_malformed_code_shows_the_mismatch_on_the_code_field(app: Application) -> laravel::Result<()> {
    let Setup { user, .. } = setup().await?;

    for code in ["ZZZZ-ZZZZ", "curto", "ABCD-EFG0"] {
        app.get(format!("/devices/pair/{code}"))
            .acting_as(&user)
            .await
            .assert_inertia()
            .component("devices/Pair")
            .equals("errors.code", UNKNOWN);
        approve(&app, &user, code)
            .await
            .assert_inertia()
            .component("devices/Pair")
            .equals("errors.code", UNKNOWN);
    }
    assert!(devices_of(&user).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn checking_a_pending_code_shows_the_device_to_compare_with_the_terminal(
    app: Application,
) -> laravel::Result<()> {
    let Setup { user, .. } = setup().await?;
    let started = start(&app, "mac-da-bia").await;

    app.get(format!("/devices/pair/{}", started.user_code))
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("devices/Pair")
        .equals(
            "request",
            json!({ "hostname": "mac-da-bia", "platform": "macos", "user_code": started.user_code }),
        );

    Ok(())
}

#[laravel::test]
async fn the_pair_page_prefills_the_code_from_the_url(app: Application) -> laravel::Result<()> {
    let Setup { user, .. } = setup().await?;

    app.get("/devices/pair?code=ABCD-EFGH")
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("devices/Pair")
        .equals("code", "ABCD-EFGH");
    app.get("/devices/pair")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("code", "");
    app.get("/devices/pair").await.assert_redirect();

    Ok(())
}

#[laravel::test]
async fn the_eleventh_check_or_approval_in_a_minute_is_throttled_for_that_user(
    app: Application,
) -> laravel::Result<()> {
    let Setup { user, .. } = setup().await?;
    let other = User::factory().create().await?;

    for _ in 0..5 {
        app.get("/devices/pair/ZZZZ-ZZZZ").acting_as(&user).await.assert_ok();
        approve(&app, &user, "ZZZZ-ZZZZ").await.assert_ok();
    }

    app.get("/devices/pair/ZZZZ-ZZZZ")
        .acting_as(&user)
        .await
        .assert_status(429);
    approve(&app, &user, "ZZZZ-ZZZZ").await.assert_status(429);
    app.get("/devices/pair/ZZZZ-ZZZZ").acting_as(&other).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn approving_without_a_workspace_goes_to_create_one_and_otherwise_to_the_last_opened(
    app: Application,
) -> laravel::Result<()> {
    let alone = User::factory().create().await?;
    let started = start(&app, "mac-sem-workspace").await;
    approve(&app, &alone, &started.user_code)
        .await
        .assert_redirect_to("/workspaces/create?device_approved=1");

    let Setup {
        mut user,
        workspace: first,
    } = setup().await?;
    let second = db::transaction(async |tx| create_workspace(tx, &user, "Segunda").await).await?;
    update!(user {
        last_workspace_id: second.id
    })
    .await?;
    let started = start(&app, "mac-da-bia").await;
    approve(&app, &user, &started.user_code)
        .await
        .assert_redirect_to(format!("/workspaces/{}/devices", second.id));
    assert_ne!(first.id, second.id);

    Ok(())
}

#[laravel::test]
async fn the_devices_page_lists_only_the_users_devices_with_the_revoked_last(app: Application) -> laravel::Result<()> {
    let Setup { user, workspace } = setup().await?;
    let other = User::factory().create().await?;
    let revoked = Device::factory().for_(Device::user, &user).revoked().create().await?;
    let online = Device::factory()
        .for_(Device::user, &user)
        .online()
        .with_roots(&["/Users/bia/projetos"])
        .create()
        .await?;
    Device::factory().for_(Device::user, &other).create().await?;

    let page = app
        .get(format!("/workspaces/{}/devices", workspace.id))
        .acting_as(&user)
        .await;

    page.assert_inertia()
        .component("devices/Index")
        .equals(
            "pair_command",
            format!("regents-device pair {}", laravel::config().app.url),
        )
        .satisfies::<Vec<serde_json::Value>>("devices", |devices| {
            devices.iter().map(|device| device["id"].clone()).collect::<Vec<_>>()
                == [json!(online.id), json!(revoked.id)]
                && devices[0]["roots"] == json!(["/Users/bia/projetos"])
                && devices[0]["state"] == json!("online")
                && devices[1]["state"] == json!("revoked")
        });

    Ok(())
}

#[laravel::test]
async fn the_owner_renames_a_device_and_the_name_is_trimmed_and_limited(app: Application) -> laravel::Result<()> {
    let Setup { user, workspace } = setup().await?;
    let device = Device::factory().for_(Device::user, &user).create().await?;
    let url = format!("/workspaces/{}/devices/{}", workspace.id, device.id);

    app.put(&url)
        .acting_as(&user)
        .form([("name", "  Mac do escritório  ")])
        .await
        .assert_redirect_to(format!("/workspaces/{}/devices", workspace.id));
    assert_eq!(Device::find_or_fail(device.id).await?.name, "Mac do escritório");

    app.put(&url)
        .acting_as(&user)
        .form([("name", "   ")])
        .await
        .assert_invalid(&["name"]);
    app.put(&url)
        .acting_as(&user)
        .form([("name", "n".repeat(81))])
        .await
        .assert_invalid(&["name"]);
    assert_eq!(Device::find_or_fail(device.id).await?.name, "Mac do escritório");

    Ok(())
}

#[laravel::test]
async fn another_user_gets_404_when_renaming_or_revoking_the_device(app: Application) -> laravel::Result<()> {
    let Setup { user, workspace } = setup().await?;
    let owner = User::factory().create().await?;
    let device = Device::factory().for_(Device::user, &owner).create().await?;
    let url = format!("/workspaces/{}/devices/{}", workspace.id, device.id);

    app.put(&url)
        .acting_as(&user)
        .form([("name", "Meu agora")])
        .await
        .assert_status(404);
    app.delete(&url).acting_as(&user).await.assert_status(404);

    let device = Device::find_or_fail(device.id).await?;
    assert_ne!(device.name, "Meu agora");
    assert_eq!(device.state, DeviceState::Offline);

    Ok(())
}

#[laravel::test]
async fn revoking_marks_the_device_revoked_and_the_old_token_stops_working(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let Setup { user, workspace } = setup().await?;
    let (device, token) = paired(&app, &user).await?;
    let url = format!("/workspaces/{}/devices/{}", workspace.id, device.id);

    app.delete(&url)
        .acting_as(&user)
        .await
        .assert_redirect_to(format!("/workspaces/{}/devices", workspace.id));
    app.delete(&url).acting_as(&user).await.assert_redirect();

    let device = Device::find_or_fail(device.id).await?;
    assert_eq!((device.state, device.token_hash), (DeviceState::Revoked, None));
    assert!(device.revoked_at.is_some());
    app.delete("/api/device")
        .token(&token)
        .await
        .assert_status(401)
        .assert_json(json!({ "error": "token inválido" }));
    events.assert_dispatched_times::<DeviceUpdated>(1);

    Ok(())
}

#[laravel::test]
async fn unpairing_with_the_token_revokes_the_device_and_answers_204(app: Application) -> laravel::Result<()> {
    let _events = event::fake();
    let Setup { user, .. } = setup().await?;
    let (device, token) = paired(&app, &user).await?;

    app.delete("/api/device").token(&token).await.assert_status(204);

    assert_eq!(Device::find_or_fail(device.id).await?.state, DeviceState::Revoked);

    Ok(())
}

#[laravel::test]
async fn the_device_api_refuses_a_missing_unknown_or_revoked_token(app: Application) -> laravel::Result<()> {
    Device::factory().revoked().with_token("revogado").create().await?;

    app.delete("/api/device").await.assert_status(401);
    app.delete("/api/device").token("desconhecido").await.assert_status(401);
    app.delete("/api/device").token("revogado").await.assert_status(401);

    Ok(())
}

#[laravel::test]
async fn revoking_tells_the_owner_in_each_of_their_workspaces(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let Setup { user, workspace: first } = setup().await?;
    let second = db::transaction(async |tx| create_workspace(tx, &user, "Segunda").await).await?;
    let stranger =
        db::transaction(async |tx| create_workspace(tx, &User::factory().create().await?, "Alheia").await).await?;
    let device = Device::factory().for_(Device::user, &user).online().create().await?;
    app.delete(format!("/workspaces/{}/devices/{}", first.id, device.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    events.assert_dispatched_where::<DeviceUpdated>(|event| {
        event.device_id == device.id
            && event.state == DeviceState::Revoked
            && !event.outdated
            && event.recipients == [(first.id, vec![user.id]), (second.id, vec![user.id])]
            && event
                .recipients
                .iter()
                .all(|(workspace_id, _)| *workspace_id != stranger.id)
    });

    Ok(())
}

async fn next(connection: &mut StreamConnection) -> StreamEnvelope {
    task::timeout(2.seconds(), connection.receiver.recv())
        .await
        .expect("the stream should deliver within 2 s")
        .expect("an envelope")
}

#[laravel::test]
async fn device_updated_reaches_the_owners_streams_in_each_workspace(app: Application) -> laravel::Result<()> {
    // `create_workspace` dispatches `MembershipChanged` asynchronously; suppress setup events so they cannot arrive on the streams below.
    let setup_events = event::fake();
    let Setup { user, workspace: first } = setup().await?;
    let second = db::transaction(async |tx| create_workspace(tx, &user, "Segunda").await).await?;
    let device = Device::factory().for_(Device::user, &user).online().create().await?;
    drop(setup_events);
    let stream = app.resolve::<WorkspaceStream>().await;
    let mut in_first = stream.connect(first.id, user.id, vec![]);
    let mut in_second = stream.connect(second.id, user.id, vec![]);

    app.delete(format!("/workspaces/{}/devices/{}", first.id, device.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    for (connection, workspace) in [(&mut in_first, &first), (&mut in_second, &second)] {
        let envelope = next(connection).await;
        assert_eq!(
            (envelope.workspace_id, envelope.kind.as_str()),
            (workspace.id, "device.updated")
        );
        assert_eq!(
            envelope.data,
            json!({ "id": device.id, "state": "revoked", "outdated": false })
        );
    }

    Ok(())
}

#[laravel::test]
async fn approving_a_pairing_in_the_action_rejects_a_blank_code_and_hands_back_the_device(
    _app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let started = start_pairing(&StartPairing {
        hostname: "mac".to_owned(),
        platform: Platform::Linux,
        daemon_version: "0.1.0".to_owned(),
    })
    .await?;

    assert!(matches!(approve_pairing(&user, "").await, Err(PairingError::Unknown)));
    let device = approve_pairing(&user, &started.user_code).await.expect("approved");
    assert_eq!((device.user_id, device.platform), (user.id, DevicePlatform::Linux));
    assert!(matches!(
        poll_pairing(&started.device_code).await?,
        Some(TokenStatus::Approved { .. })
    ));
    assert_eq!(PairingRequest::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn the_installer_carries_the_address_of_the_instance(app: Application) {
    let address = format!("INSTANCE=${{REGENTS_URL:-{}}}", laravel::config().app.url);

    app.get("/device/install.sh")
        .await
        .assert_ok()
        .assert_see(&address)
        .assert_dont_see("__INSTANCE_URL__");
}
