use app::actions::channels::join_channel;
use app::actions::read_markers::{unread_count, unread_counts};
use app::actions::workspaces::create_workspace;
use app::events::ReadMarkerUpdated;
use app::models::{Agent, Channel, Member, Message, ReadMarker, User, Workspace};
use laravel::db;
use laravel::event;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

struct Setup {
    user: User,
    member: Member,
    workspace: Workspace,
    general: i64,
    /// Another `Member` of the `Workspace` in `general`, who writes the `Message`s the `user` reads.
    other: User,
}

async fn setup() -> laravel::Result<Setup> {
    let user = User::factory().create().await?;
    let workspace = db::transaction(async |tx| create_workspace(tx, &user, "Orquestra").await).await?;
    let member = member_of(&user, &workspace).await?;
    let general = workspace
        .default_channel_id
        .expect("every workspace has a default channel");
    let other = Member::factory().for_(Member::workspace, &workspace).create().await?;
    join(&other, general).await?;
    let other = User::find_or_fail(other.user_id).await?;

    Ok(Setup {
        user,
        member,
        workspace,
        general,
        other,
    })
}

async fn join(member: &Member, channel_id: i64) -> laravel::Result<()> {
    let channel = Channel::find_or_fail(channel_id).await?;
    db::transaction(async |tx| join_channel(tx, member, &channel).await).await
}

fn channel_url(workspace: &Workspace, channel_id: i64) -> String {
    format!("/workspaces/{}/channels/{channel_id}", workspace.id)
}

/// Publishes a `Message` over HTTP, so the sequence and the author's `ReadMarker` are the real ones.
async fn publish(app: &Application, author: &User, workspace: &Workspace, channel_id: i64) -> Message {
    let response = app
        .post(format!("{}/messages", channel_url(workspace, channel_id)))
        .acting_as(author)
        .json(json!({ "body": "Oi", "client_id": laravel::str::uuid() }))
        .await;
    response.assert_status(201);
    let id = response.json()["message"]["id"]
        .as_i64()
        .expect("the message has an id");

    Message::find_or_fail(id).await.expect("the message exists")
}

async fn advance(
    app: &Application,
    user: &User,
    workspace: &Workspace,
    channel_id: i64,
    message: &Message,
) -> TestResponse {
    app.put(format!("{}/read-marker", channel_url(workspace, channel_id)))
        .acting_as(user)
        .json(json!({ "message_id": message.id }))
        .await
}

async fn mark_unread(
    app: &Application,
    user: &User,
    workspace: &Workspace,
    channel_id: i64,
    message: &Message,
) -> TestResponse {
    app.post(format!("{}/unread", channel_url(workspace, channel_id)))
        .acting_as(user)
        .json(json!({ "message_id": message.id }))
        .await
}

async fn marker(member: &Member, channel_id: i64) -> laravel::Result<Option<i64>> {
    Ok(ReadMarker::query()
        .filter(ReadMarker::member_id.eq(member.id) & ReadMarker::channel_id.eq(channel_id))
        .first_or_fail()
        .await?
        .last_read_sequence)
}

#[laravel::test]
async fn advancing_to_an_older_message_keeps_the_marker(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        member,
        workspace,
        general,
        other,
    } = setup().await?;
    let first = publish(&app, &other, &workspace, general).await;
    let second = publish(&app, &other, &workspace, general).await;

    advance(&app, &user, &workspace, general, &second).await.assert_ok();
    advance(&app, &user, &workspace, general, &first)
        .await
        .assert_ok()
        .assert_exact_json(json!({
            "channel_id": general,
            "sequence": 2,
            "message_id": second.id,
            "unread_count": 0,
        }));
    assert_eq!(marker(&member, general).await?, Some(2));

    Ok(())
}

#[laravel::test]
async fn marking_the_first_message_unread_empties_the_marker(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        member,
        workspace,
        general,
        other,
    } = setup().await?;
    let first = publish(&app, &other, &workspace, general).await;
    let second = publish(&app, &other, &workspace, general).await;
    advance(&app, &user, &workspace, general, &second).await.assert_ok();

    mark_unread(&app, &user, &workspace, general, &first)
        .await
        .assert_ok()
        .assert_exact_json(json!({
            "channel_id": general,
            "sequence": null,
            "message_id": null,
            "unread_count": 2,
        }));
    assert_eq!(marker(&member, general).await?, None);

    Ok(())
}

#[laravel::test]
async fn marking_a_message_before_the_marker_unread_moves_it_back(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        member,
        workspace,
        general,
        other,
    } = setup().await?;
    let first = publish(&app, &other, &workspace, general).await;
    let second = publish(&app, &other, &workspace, general).await;
    let third = publish(&app, &other, &workspace, general).await;
    advance(&app, &user, &workspace, general, &third).await.assert_ok();

    mark_unread(&app, &user, &workspace, general, &second)
        .await
        .assert_ok()
        .assert_exact_json(json!({
            "channel_id": general,
            "sequence": 1,
            "message_id": first.id,
            "unread_count": 2,
        }));
    assert_eq!(marker(&member, general).await?, Some(1));

    Ok(())
}

#[laravel::test]
async fn a_message_of_another_channel_is_refused_with_404(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        member,
        workspace,
        general,
        other,
    } = setup().await?;
    let elsewhere = Channel::factory().for_(Channel::workspace, &workspace).create().await?;
    join(&member, elsewhere.id).await?;
    let foreign = publish(&app, &user, &workspace, elsewhere.id).await;
    publish(&app, &other, &workspace, general).await;
    let events = event::fake();

    advance(&app, &user, &workspace, general, &foreign)
        .await
        .assert_not_found();
    mark_unread(&app, &user, &workspace, general, &foreign)
        .await
        .assert_not_found();
    assert_eq!(marker(&member, general).await?, None);
    events.assert_nothing_dispatched();

    // The same `Message` in its own `Channel` is accepted.
    mark_unread(&app, &user, &workspace, elsewhere.id, &foreign)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn the_unread_count_ignores_the_members_own_messages(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        workspace,
        general,
        other,
        ..
    } = setup().await?;
    let theirs = publish(&app, &other, &workspace, general).await;
    publish(&app, &user, &workspace, general).await;

    mark_unread(&app, &user, &workspace, general, &theirs)
        .await
        .assert_ok()
        .assert_json_path("sequence", json!(null))
        .assert_json_path("unread_count", 1);

    Ok(())
}

#[laravel::test]
async fn read_marker_updated_goes_only_to_the_member_with_the_right_count(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        workspace,
        general,
        other,
        ..
    } = setup().await?;
    let first = publish(&app, &other, &workspace, general).await;
    let second = publish(&app, &other, &workspace, general).await;
    publish(&app, &other, &workspace, general).await;
    let events = event::fake();

    advance(&app, &user, &workspace, general, &second).await.assert_ok();
    events.assert_dispatched_where::<ReadMarkerUpdated>(|event| {
        event.workspace_id == workspace.id
            && event.user_id == user.id
            && event.channel_id == general
            && event.sequence == Some(2)
            && event.message_id == Some(second.id)
            && event.unread_count == 1
    });

    mark_unread(&app, &user, &workspace, general, &second).await.assert_ok();
    events.assert_dispatched_where::<ReadMarkerUpdated>(|event| {
        event.user_id == user.id
            && event.sequence == Some(1)
            && event.message_id == Some(first.id)
            && event.unread_count == 2
    });

    events.assert_dispatched_times::<ReadMarkerUpdated>(2);
    events.assert_not_dispatched_where::<ReadMarkerUpdated>(|event| event.user_id != user.id);

    Ok(())
}

#[laravel::test]
async fn the_shell_counts_the_unread_messages_of_each_channel(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        member,
        workspace,
        general,
        other,
    } = setup().await?;
    let second = Channel::factory().for_(Channel::workspace, &workspace).create().await?;
    join(&member, second.id).await?;
    join(&member_of(&other, &workspace).await?, second.id).await?;
    publish(&app, &other, &workspace, general).await;
    publish(&app, &other, &workspace, general).await;
    publish(&app, &user, &workspace, second.id).await;
    publish(&app, &other, &workspace, second.id).await;

    app.get(channel_url(&workspace, general))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("shell.channels", 2)
        .contains(
            "shell.channels",
            json!({ "id": general, "name": "geral", "visibility": "public", "unread_count": 2, "mention_count": 0, "notification_level": "mentions", "muted_until": null }),
        )
        .contains(
            "shell.channels",
            json!({ "id": second.id, "name": second.name, "visibility": "public", "unread_count": 1, "mention_count": 0, "notification_level": "mentions", "muted_until": null }),
        );

    Ok(())
}

#[laravel::test]
async fn a_message_of_an_agent_is_unread_for_every_member(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        member,
        workspace,
        general,
        other,
    } = setup().await?;
    let agent = Agent::factory().for_(Agent::workspace, &workspace).create().await?;
    publish(&app, &user, &workspace, general).await;
    create!(Message {
        channel_id: general,
        agent_id: agent.id,
        sequence: 2,
        body: "",
    })
    .await?;
    let other = member_of(&other, &workspace).await?;

    assert_eq!(unread_count(member.id, general).await?, 1);
    assert_eq!(unread_count(other.id, general).await?, 2);
    assert_eq!(unread_counts(member.id).await?.get(&general), Some(&1));
    assert_eq!(unread_counts(other.id).await?.get(&general), Some(&2));

    Ok(())
}

async fn member_of(user: &User, workspace: &Workspace) -> laravel::Result<Member> {
    Member::query()
        .filter(Member::workspace_id.eq(workspace.id) & Member::user_id.eq(user.id))
        .first_or_fail()
        .await
}

#[laravel::test(app = app::testing::without_workspace)]
async fn read_marker_routes_are_hidden_with_the_workspace_flag_off(app: Application) {
    let url = "/workspaces/1/channels/1";

    app.put(format!("{url}/read-marker"))
        .json(json!({ "message_id": 1 }))
        .await
        .assert_not_found();
    app.post(format!("{url}/unread"))
        .json(json!({ "message_id": 1 }))
        .await
        .assert_not_found();
}
