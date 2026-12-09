mod support;

use app::actions::channels::join_channel;
use app::actions::direct_messages::{DirectTarget, open_direct_message};
use app::actions::notification_levels::{choose, default_level, effective_level, level_wants};
use app::models::{
    Channel, ConversationKind, Member, MemberRole, Message, NotificationChoice, NotificationLevel, User,
};
use laravel::db;
use laravel::testing::prelude::*;
use support::world::{World, world};

use NotificationLevel::{All, Mentions, Nothing};

#[test]
fn the_default_of_a_conversation_follows_its_kind_and_the_involvement() {
    assert_eq!(default_level(ConversationKind::Channel, false), Mentions);
    assert_eq!(default_level(ConversationKind::Direct, false), All);
    assert_eq!(default_level(ConversationKind::Thread, true), All);
    assert_eq!(default_level(ConversationKind::Thread, false), Mentions);
    // Being involved changes only a `Thread`.
    assert_eq!(default_level(ConversationKind::Channel, true), Mentions);
}

#[test]
fn a_level_wants_a_message_by_its_mention() {
    assert!(level_wants(All, false));
    assert!(level_wants(Mentions, true));
    assert!(!level_wants(Mentions, false));
    assert!(!level_wants(Nothing, true));
}

async fn person(world: &World, name: &'static str) -> laravel::Result<(User, Member)> {
    let user = User::factory().state(move |user, _| user.name(name)).create().await?;
    let member = Member::factory()
        .for_(Member::workspace, &world.workspace)
        .for_(Member::user, &user)
        .state(|member, _| member.role(MemberRole::Member))
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, &member, &world.general).await).await?;

    Ok((user, member))
}

async fn root_message(world: &World, app: &Application, body: &str) -> laravel::Result<Message> {
    let response = world.say(app, &world.general, body).await;
    response.assert_status(201);

    Message::find_or_fail(response.json()["message"]["id"].as_i64().expect("a message id")).await
}

async fn reply_as(
    world: &World,
    app: &Application,
    user: &User,
    parent: &Message,
    body: &str,
) -> laravel::Result<Channel> {
    app.post(format!(
        "{}/messages/{}/replies",
        world.channel_url(&world.general),
        parent.id
    ))
    .acting_as(user)
    .json(json!({ "body": body, "client_id": laravel::str::uuid() }))
    .await
    .assert_status(201);

    Channel::query()
        .filter(Channel::parent_message_id.eq(parent.id))
        .first_or_fail()
        .await
}

fn level_url(world: &World, channel: &Channel) -> String {
    format!("{}/notification-level", world.channel_url(channel))
}

#[laravel::test]
async fn a_channel_defaults_to_mentions_and_a_direct_message_to_all(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (_, bia) = person(&world, "Bia").await?;

    let channel = effective_level(&bia, &world.general).await?;
    let direct = open_direct_message(&world.member, DirectTarget::Member(bia.clone())).await?;
    let direct = effective_level(&bia, &direct).await?;

    assert_eq!((channel.level, channel.is_default), (Mentions, true));
    assert_eq!((direct.level, direct.is_default), (All, true));

    Ok(())
}

#[laravel::test]
async fn a_thread_is_all_where_the_member_wrote_or_was_mentioned_and_mentions_elsewhere(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Bia").await?;
    let (_, caio) = person(&world, "Caio").await?;
    let (_, dora) = person(&world, "Dora").await?;
    let root = root_message(&world, &app, "começa aqui").await?;
    let thread = reply_as(&world, &app, &bia_user, &root, "respondo @caio").await?;

    assert_eq!(thread.kind, ConversationKind::Thread);
    assert_eq!(effective_level(&bia, &thread).await?.level, All, "wrote in it");
    assert_eq!(effective_level(&caio, &thread).await?.level, All, "mentioned in it");
    assert_eq!(effective_level(&dora, &thread).await?.level, Mentions, "only reads it");
    assert_eq!(effective_level(&bia, &world.general).await?.level, Mentions);

    Ok(())
}

#[laravel::test]
async fn the_thread_of_a_task_a_member_created_is_all_for_that_member(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Bia").await?;
    let (_, caio) = person(&world, "Caio").await?;
    app.post(format!("{}/board", world.channel_url(&world.general)))
        .acting_as(&world.owner)
        .json(json!({}))
        .await
        .assert_redirect();
    let backlog = app::models::BoardColumn::query()
        .filter(app::models::BoardColumn::name.eq("Backlog"))
        .first_or_fail()
        .await?;
    app.post(format!("{}/tasks", world.channel_url(&world.general)))
        .acting_as(&bia_user)
        .json(json!({ "column_id": backlog.id, "title": "Arrumar a casa" }))
        .await
        .assert_redirect();
    let task = app::models::Task::query().first_or_fail().await?;
    let thread = Channel::find_or_fail(task.channel_id).await?;

    assert!(thread.is_task_thread());
    assert_eq!(effective_level(&bia, &thread).await?.level, All);
    assert_eq!(effective_level(&caio, &thread).await?.level, Mentions);

    Ok(())
}

#[laravel::test]
async fn a_choice_wins_over_the_default_and_clearing_it_brings_the_default_back(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Bia").await?;

    app.put(level_url(&world, &world.general))
        .acting_as(&bia_user)
        .json(json!({ "level": "nothing" }))
        .await
        .assert_status(200);
    app.put(level_url(&world, &world.general))
        .acting_as(&bia_user)
        .json(json!({ "level": "all" }))
        .await
        .assert_status(200);

    let chosen = effective_level(&bia, &world.general).await?;
    assert_eq!((chosen.level, chosen.is_default), (All, false));
    assert_eq!(NotificationChoice::query().count().await?, 1, "one row for the pair");

    app.delete(level_url(&world, &world.general))
        .acting_as(&bia_user)
        .await
        .assert_status(200);
    app.delete(level_url(&world, &world.general))
        .acting_as(&bia_user)
        .await
        .assert_status(200);

    let back = effective_level(&bia, &world.general).await?;
    assert_eq!((back.level, back.is_default), (Mentions, true));
    assert_eq!(NotificationChoice::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn only_a_participant_chooses_and_only_for_themselves(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Bia").await?;
    let (stranger_user, stranger) = {
        let user = User::factory().create().await?;
        let member = Member::factory()
            .for_(Member::workspace, &world.workspace)
            .for_(Member::user, &user)
            .state(|member, _| member.role(MemberRole::Member))
            .create()
            .await?;
        (user, member)
    };
    let private = world.channel().await?;

    app.put(level_url(&world, &world.general))
        .json(json!({ "level": "all" }))
        .await
        .assert_status(401);
    app.put(level_url(&world, &private))
        .acting_as(&stranger_user)
        .json(json!({ "level": "all" }))
        .await
        .assert_status(404);
    app.put(level_url(&world, &world.general))
        .acting_as(&bia_user)
        .json(json!({ "level": "muito" }))
        .await
        .assert_status(422);
    assert_eq!(NotificationChoice::query().count().await?, 0);

    app.put(level_url(&world, &world.general))
        .acting_as(&bia_user)
        .json(json!({ "level": "nothing", "member_id": world.member.id }))
        .await
        .assert_status(200);

    let mine = NotificationChoice::query()
        .filter(NotificationChoice::member_id.eq(bia.id))
        .first_or_fail()
        .await?;
    assert_eq!((mine.channel_id, mine.level), (world.general.id, Nothing));
    assert_eq!(NotificationChoice::query().count().await?, 1, "the owner got none");
    assert_eq!(effective_level(&stranger, &world.general).await?.level, Mentions);

    Ok(())
}

#[laravel::test]
async fn the_shell_carries_the_level_and_counts_a_mention_apart_from_the_unread(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Ana Demo").await?;
    let second = world.channel().await?;
    db::transaction(async |tx| join_channel(tx, &bia, &second).await).await?;
    let direct = open_direct_message(&world.member, DirectTarget::Member(bia.clone())).await?;
    world.say(&app, &world.general, "bom dia").await.assert_status(201);
    world
        .say(&app, &world.general, "olha @ana-demo")
        .await
        .assert_status(201);
    world
        .say(&app, &world.general, "de novo @ana-demo")
        .await
        .assert_status(201);
    world.say(&app, &second, "sem ninguém").await.assert_status(201);
    world.say(&app, &direct, "oi").await.assert_status(201);
    choose(&bia, &second, Nothing).await?;

    app.get(world.channel_url(&world.general))
        .acting_as(&bia_user)
        .await
        .assert_inertia()
        .contains(
            "shell.channels",
            json!({ "id": world.general.id, "name": world.general.name, "visibility": "public", "unread_count": 3, "mention_count": 2, "notification_level": "mentions" }),
        )
        .contains(
            "shell.channels",
            json!({ "id": second.id, "name": second.name, "visibility": "public", "unread_count": 1, "mention_count": 0, "notification_level": "nothing" }),
        )
        .equals("shell.direct_messages.0.unread_count", 1)
        .equals("shell.direct_messages.0.mention_count", 0)
        .equals("shell.direct_messages.0.notification_level", "all");

    Ok(())
}

#[laravel::test]
async fn the_conversation_shows_the_level_and_the_members_a_mention_can_name(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "João Silva").await?;
    let (_, outsider) = {
        let user = User::factory().state(|user, _| user.name("Fora")).create().await?;
        let member = Member::factory()
            .for_(Member::workspace, &world.workspace)
            .for_(Member::user, &user)
            .state(|member, _| member.role(MemberRole::Member))
            .create()
            .await?;
        (user, member)
    };
    let _ = outsider;

    app.get(world.channel_url(&world.general))
        .acting_as(&bia_user)
        .await
        .assert_inertia()
        .equals("conversation.notification_level.level", "mentions")
        .equals("conversation.notification_level.is_default", true)
        .has_count("conversation.members", 1)
        .equals("conversation.members.0.name", "Ana")
        .equals("conversation.members.0.handle", "ana");

    choose(&bia, &world.general, All).await?;
    app.get(world.channel_url(&world.general))
        .acting_as(&bia_user)
        .await
        .assert_inertia()
        .equals("conversation.notification_level.level", "all")
        .equals("conversation.notification_level.is_default", false);

    Ok(())
}
