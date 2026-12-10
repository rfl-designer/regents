use app::actions::channels::join_channel;
use app::actions::read_markers::unread_count;
use app::actions::workspaces::create_workspace;
use app::events::{MessageCreated, ReadMarkerUpdated};
use app::models::{Channel, Member, Message, ReadMarker, User, Workspace};
use laravel::db;
use laravel::event;
use laravel::str::Uuid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

struct Setup {
    user: User,
    member: Member,
    workspace: Workspace,
    general: i64,
}

async fn setup() -> laravel::Result<Setup> {
    let user = User::factory().create().await?;
    let workspace = db::transaction(async |tx| create_workspace(tx, &user, "Orquestra").await).await?;
    let member = member_of(&user, &workspace).await?;
    let general = workspace
        .default_channel_id
        .expect("every workspace has a default channel");

    Ok(Setup {
        user,
        member,
        workspace,
        general,
    })
}

async fn member_of(user: &User, workspace: &Workspace) -> laravel::Result<Member> {
    Member::query()
        .filter(Member::workspace_id.eq(workspace.id) & Member::user_id.eq(user.id))
        .first_or_fail()
        .await
}

/// A new `Member` of the `Workspace` who joined `channel_id`.
async fn participant(workspace: &Workspace, channel_id: i64) -> laravel::Result<(User, Member)> {
    let member = Member::factory().for_(Member::workspace, workspace).create().await?;
    let channel = Channel::find_or_fail(channel_id).await?;
    db::transaction(async |tx| join_channel(tx, &member, &channel).await).await?;

    Ok((User::find_or_fail(member.user_id).await?, member))
}

fn messages_url(workspace: &Workspace, channel_id: i64) -> String {
    format!("/workspaces/{}/channels/{channel_id}/messages", workspace.id)
}

async fn publish(
    app: &Application,
    user: &User,
    workspace: &Workspace,
    channel_id: i64,
    body: &str,
    client_id: Uuid,
) -> TestResponse {
    app.post(messages_url(workspace, channel_id))
        .acting_as(user)
        .json(json!({ "body": body, "client_id": client_id }))
        .await
}

#[laravel::test]
async fn publishing_stores_the_message_advances_the_read_marker_and_dispatches_once(
    app: Application,
) -> laravel::Result<()> {
    let Setup {
        user,
        member,
        workspace,
        general,
    } = setup().await?;
    let events = event::fake();

    let response = publish(
        &app,
        &user,
        &workspace,
        general,
        "Olá, **orquestra**",
        laravel::str::uuid(),
    )
    .await;

    response
        .assert_status(201)
        .assert_json_path("message.sequence", 1)
        .assert_json_path("message.body", "Olá, **orquestra**")
        .assert_json_path(
            "message.author",
            json!({ "type": "member", "member_id": member.id, "name": user.name }),
        );
    let message = Message::query()
        .filter(Message::channel_id.eq(general))
        .first_or_fail()
        .await?;
    assert_eq!((message.member_id, message.sequence), (Some(member.id), 1));
    let marker = ReadMarker::query()
        .filter(ReadMarker::member_id.eq(member.id) & ReadMarker::channel_id.eq(general))
        .first_or_fail()
        .await?;
    assert_eq!(marker.last_read_sequence, Some(1));

    events.assert_dispatched_times::<MessageCreated>(1);
    events.assert_dispatched_where::<MessageCreated>(|event| {
        event.workspace_id == workspace.id && event.payload.id == message.id && event.recipient_user_ids == [user.id]
    });
    events.assert_dispatched_times::<ReadMarkerUpdated>(1);
    events.assert_dispatched_where::<ReadMarkerUpdated>(|event| {
        event.user_id == user.id
            && event.channel_id == general
            && event.sequence == Some(1)
            && event.message_id == Some(message.id)
            && event.unread_count == 0
    });

    app.get(format!("/workspaces/{}/channels/{general}", workspace.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("conversation.messages", 1)
        .equals(
            "conversation.read_marker",
            json!({ "sequence": 1, "message_id": message.id }),
        );

    Ok(())
}

#[laravel::test]
async fn the_same_client_id_channel_and_body_return_the_same_message(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        workspace,
        general,
        ..
    } = setup().await?;
    let client_id = laravel::str::uuid();
    let events = event::fake();

    let first = publish(&app, &user, &workspace, general, "Oi", client_id).await;
    let again = publish(&app, &user, &workspace, general, "Oi", client_id).await;

    first.assert_status(201);
    again
        .assert_status(200)
        .assert_json_path("message.id", first.json()["message"]["id"].clone());
    app.assert_database_count("messages", 1).await;
    events.assert_dispatched_times::<MessageCreated>(1);

    Ok(())
}

#[laravel::test]
async fn the_same_client_id_with_another_body_or_channel_conflicts(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        member,
        workspace,
        general,
    } = setup().await?;
    let other = Channel::factory().for_(Channel::workspace, &workspace).create().await?;
    db::transaction(async |tx| join_channel(tx, &member, &other).await).await?;
    let client_id = laravel::str::uuid();
    publish(&app, &user, &workspace, general, "Oi", client_id)
        .await
        .assert_status(201);
    let events = event::fake();

    for (channel_id, body) in [(general, "Outro texto"), (other.id, "Oi")] {
        publish(&app, &user, &workspace, channel_id, body, client_id)
            .await
            .assert_status(409)
            .assert_exact_json(json!({ "error": "client_id já usado com outro conteúdo" }));
    }

    app.assert_database_count("messages", 1).await;
    assert_eq!(Channel::find_or_fail(other.id).await?.last_sequence, 0);
    events.assert_nothing_dispatched();

    Ok(())
}

#[laravel::test]
async fn consecutive_messages_in_a_channel_get_increasing_sequences(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        workspace,
        general,
        ..
    } = setup().await?;

    for sequence in [1, 2] {
        publish(&app, &user, &workspace, general, "Oi", laravel::str::uuid())
            .await
            .assert_status(201)
            .assert_json_path("message.sequence", sequence);
    }
    assert_eq!(Channel::find_or_fail(general).await?.last_sequence, 2);

    Ok(())
}

#[laravel::test]
async fn the_same_client_id_from_another_member_creates_another_message(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        workspace,
        general,
        ..
    } = setup().await?;
    let (other, _) = participant(&workspace, general).await?;
    let client_id = laravel::str::uuid();

    for author in [&user, &other] {
        publish(&app, author, &workspace, general, "Oi", client_id)
            .await
            .assert_status(201);
    }
    app.assert_database_count("messages", 2).await;

    Ok(())
}

#[laravel::test]
async fn non_participants_get_404_and_nothing_is_dispatched(app: Application) -> laravel::Result<()> {
    let Setup { workspace, general, .. } = setup().await?;
    let outsider = Member::factory().for_(Member::workspace, &workspace).create().await?;
    let outsider = User::find_or_fail(outsider.user_id).await?;
    let stranger = User::factory().create().await?;
    let events = event::fake();

    for user in [&outsider, &stranger] {
        publish(&app, user, &workspace, general, "Oi", laravel::str::uuid())
            .await
            .assert_not_found();
    }
    // A public `Channel` is read without joining it; another `Workspace` reads nothing.
    app.get(messages_url(&workspace, general))
        .acting_as(&outsider)
        .await
        .assert_ok();
    app.get(messages_url(&workspace, general))
        .acting_as(&stranger)
        .await
        .assert_not_found();

    app.assert_database_count("messages", 0).await;
    events.assert_nothing_dispatched();

    Ok(())
}

#[laravel::test]
async fn author_fields_in_the_body_are_ignored(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        member,
        workspace,
        general,
    } = setup().await?;
    let (_, other) = participant(&workspace, general).await?;

    app.post(messages_url(&workspace, general))
        .acting_as(&user)
        .json(json!({
            "body": "Oi",
            "client_id": laravel::str::uuid(),
            "member_id": other.id,
            "author": { "member_id": other.id, "name": "Impostor" },
        }))
        .await
        .assert_status(201)
        .assert_json_path("message.author.member_id", member.id);
    app.assert_database_has("messages", json!({ "member_id": member.id }))
        .await;
    app.assert_database_missing("messages", json!({ "member_id": other.id }))
        .await;

    Ok(())
}

#[laravel::test]
async fn the_body_is_stored_as_sent_with_its_edge_whitespace(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        workspace,
        general,
        ..
    } = setup().await?;
    let body = "  ```\n  code\n```\n  ";

    publish(&app, &user, &workspace, general, body, laravel::str::uuid())
        .await
        .assert_status(201)
        .assert_json_path("message.body", body);
    let message = Message::query()
        .filter(Message::channel_id.eq(general))
        .first_or_fail()
        .await?;
    assert_eq!(message.body, body);

    Ok(())
}

#[laravel::test]
async fn the_body_needs_1_to_40000_characters_and_the_client_id_a_uuid(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        workspace,
        general,
        ..
    } = setup().await?;

    for body in [
        "".to_owned(),
        "   \n ".to_owned(),
        " \n\t ".to_owned(),
        "\u{00A0}\u{00A0}".to_owned(),
        "oi\u{0000}".to_owned(),
        "o\u{0000}i".to_owned(),
        "é".repeat(40_001),
    ] {
        publish(&app, &user, &workspace, general, &body, laravel::str::uuid())
            .await
            .assert_invalid(&["body"]);
    }
    app.post(messages_url(&workspace, general))
        .acting_as(&user)
        .json(json!({ "body": "Oi", "client_id": "nope" }))
        .await
        .assert_invalid(&["client_id"]);
    app.assert_database_count("messages", 0).await;

    publish(
        &app,
        &user,
        &workspace,
        general,
        &"é".repeat(40_000),
        laravel::str::uuid(),
    )
    .await
    .assert_status(201);

    Ok(())
}

#[laravel::test]
async fn joining_a_channel_with_messages_starts_the_read_marker_at_the_newest(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        workspace,
        general,
        ..
    } = setup().await?;
    for _ in 0..2 {
        publish(&app, &user, &workspace, general, "Oi", laravel::str::uuid())
            .await
            .assert_status(201);
    }

    let (_, newcomer) = participant(&workspace, general).await?;

    let marker = ReadMarker::query()
        .filter(ReadMarker::member_id.eq(newcomer.id) & ReadMarker::channel_id.eq(general))
        .first_or_fail()
        .await?;
    assert_eq!(marker.last_read_sequence, Some(2));
    assert_eq!(unread_count(newcomer.id, general).await?, 0);

    Ok(())
}

#[laravel::test]
async fn the_conversation_shows_the_newest_50_and_pages_back_with_before(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        member,
        workspace,
        general,
    } = setup().await?;
    Message::factory()
        .for_(Message::channel, &Channel::find_or_fail(general).await?)
        .for_(Message::member, &member)
        .count(101)
        .sequence(|message, _, index| message.sequence(index as i64 + 1))
        .create()
        .await?;

    app.get(format!("/workspaces/{}/channels/{general}", workspace.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("conversation.messages", 50)
        .equals("conversation.messages.0.sequence", 52)
        .equals("conversation.messages.49.sequence", 101)
        .equals("conversation.has_older", true);

    let page = format!("{}?before=52", messages_url(&workspace, general));
    app.get(page)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("messages", 50)
        .assert_json_path("messages.0.sequence", 2)
        .assert_json_path("messages.49.sequence", 51)
        .assert_json_path("has_older", true);

    let last = format!("{}?before=2", messages_url(&workspace, general));
    app.get(last)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("messages", 1)
        .assert_json_path("messages.0.sequence", 1)
        .assert_json_path("has_older", false);

    Ok(())
}

#[laravel::test(app = app::testing::without_workspace)]
async fn message_routes_are_hidden_with_the_workspace_flag_off(app: Application) {
    let url = "/workspaces/1/channels/1/messages";

    app.get(url).await.assert_not_found();
    app.post(url).form([("body", "oi")]).await.assert_not_found();
}
