use crate::support;

use app::actions::channels::join_channel;
use app::actions::direct_messages::{DirectTarget, open_direct_message};
use app::actions::notification_levels::{choose, default_level, effective_level, level_wants};
use app::models::{
    Channel, ConversationKind, Member, MemberRole, Message, NotificationChoice, NotificationLevel, User,
};
use laravel::db;
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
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
    assert_eq!((mine.channel_id, mine.level), (world.general.id, Some(Nothing)));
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
            json!({ "id": world.general.id, "name": world.general.name, "visibility": "public", "unread_count": 3, "mention_count": 2, "notification_level": "mentions", "muted_until": null }),
        )
        .contains(
            "shell.channels",
            json!({ "id": second.id, "name": second.name, "visibility": "public", "unread_count": 1, "mention_count": 0, "notification_level": "nothing", "muted_until": null }),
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

fn instant(text: &str) -> Timestamp {
    text.parse().unwrap()
}

async fn mute_for(app: &Application, world: &World, user: &User, duration: &str) {
    app.put(level_url(world, &world.general))
        .acting_as(user)
        .json(json!({ "level": "nothing", "for": duration }))
        .await
        .assert_status(200);
}

#[laravel::test]
async fn a_mute_for_an_hour_counts_until_its_instant_and_then_the_default_returns(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Bia").await?;
    app.travel_to(instant("2026-12-09T12:00:00Z"));

    mute_for(&app, &world, &bia_user, "1h").await;

    let muted = effective_level(&bia, &world.general).await?;
    assert_eq!((muted.level, muted.is_default), (Nothing, false));
    assert_eq!(muted.until, Some(instant("2026-12-09T13:00:00Z")));

    app.travel(59.minutes());
    assert_eq!(effective_level(&bia, &world.general).await?.level, Nothing);

    app.travel(2.minutes());
    let back = effective_level(&bia, &world.general).await?;
    assert_eq!((back.level, back.is_default, back.until), (Mentions, true, None));
    assert_eq!(NotificationChoice::query().count().await?, 1, "read, never swept");

    Ok(())
}

#[laravel::test]
async fn turning_a_timed_mute_back_on_keeps_the_level_the_member_had_chosen(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Bia").await?;
    app.travel_to(instant("2026-12-09T12:00:00Z"));
    choose(&bia, &world.general, All).await?;
    mute_for(&app, &world, &bia_user, "1h").await;

    app.delete(level_url(&world, &world.general))
        .acting_as(&bia_user)
        .await
        .assert_status(200);

    let back = effective_level(&bia, &world.general).await?;
    assert_eq!((back.level, back.is_default, back.until), (All, false, None));
    assert_eq!(NotificationChoice::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn a_timed_mute_ends_in_the_level_the_member_had_chosen(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Bia").await?;
    app.travel_to(instant("2026-12-09T12:00:00Z"));
    choose(&bia, &world.general, All).await?;

    mute_for(&app, &world, &bia_user, "1h").await;

    let muted = effective_level(&bia, &world.general).await?;
    assert_eq!(
        (muted.level, muted.until),
        (Nothing, Some(instant("2026-12-09T13:00:00Z")))
    );
    app.travel(61.minutes());
    let back = effective_level(&bia, &world.general).await?;
    assert_eq!((back.level, back.is_default, back.until), (All, false, None));
    assert_eq!(NotificationChoice::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn choosing_a_level_during_a_timed_mute_ends_the_mute(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Bia").await?;
    app.travel_to(instant("2026-12-09T12:00:00Z"));
    mute_for(&app, &world, &bia_user, "8h").await;

    choose(&bia, &world.general, Mentions).await?;

    let now = effective_level(&bia, &world.general).await?;
    assert_eq!((now.level, now.is_default, now.until), (Mentions, false, None));

    Ok(())
}

#[laravel::test]
async fn a_mute_for_8_hours_and_a_mute_without_end(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Bia").await?;
    app.travel_to(instant("2026-12-09T12:00:00Z"));

    mute_for(&app, &world, &bia_user, "8h").await;
    assert_eq!(
        effective_level(&bia, &world.general).await?.until,
        Some(instant("2026-12-09T20:00:00Z"))
    );

    app.put(level_url(&world, &world.general))
        .acting_as(&bia_user)
        .json(json!({ "level": "nothing" }))
        .await
        .assert_status(200);
    app.travel(400.days());
    let forever = effective_level(&bia, &world.general).await?;
    assert_eq!((forever.level, forever.until), (Nothing, None));

    Ok(())
}

#[laravel::test]
async fn muting_until_tomorrow_always_ends_at_08_of_the_next_day_in_the_zone_of_the_user(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Bia").await?;
    let mut bia_user = bia_user;
    update!(bia_user {
        timezone: "Asia/Tokyo".to_owned()
    })
    .await?;

    app.travel_to(instant("2026-12-11T23:30:00Z"));
    mute_for(&app, &world, &bia_user, "tomorrow").await;
    assert_eq!(
        effective_level(&bia, &world.general).await?.until,
        Some(instant("2026-12-12T23:00:00Z")),
        "Saturday 08:30 in Tokyo: Sunday 08:00"
    );

    app.travel_to(instant("2026-12-12T16:00:00Z"));
    mute_for(&app, &world, &bia_user, "tomorrow").await;
    assert_eq!(
        effective_level(&bia, &world.general).await?.until,
        Some(instant("2026-12-13T23:00:00Z")),
        "01:00 in Tokyo: the next day, 31 hours away"
    );

    app.travel_to(instant("2026-12-11T22:50:00Z"));
    mute_for(&app, &world, &bia_user, "tomorrow").await;
    assert_eq!(
        effective_level(&bia, &world.general).await?.until,
        Some(instant("2026-12-12T23:00:00Z")),
        "07:50 in Tokyo: tomorrow 08:00, not 10 minutes"
    );

    Ok(())
}

#[laravel::test]
async fn a_bad_duration_or_a_duration_with_another_level_is_refused_and_stores_nothing(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, _) = person(&world, "Bia").await?;

    for body in [
        json!({ "level": "nothing", "for": "2h" }),
        json!({ "level": "all", "for": "1h" }),
    ] {
        app.put(level_url(&world, &world.general))
            .acting_as(&bia_user)
            .json(body)
            .await
            .assert_status(422);
    }

    assert_eq!(NotificationChoice::query().count().await?, 0);

    for (body, field, message) in [
        (
            json!({ "level": "loud" }),
            "level",
            "Escolha o nível: Todas, Menções ou Nada.",
        ),
        (
            json!({ "level": "nothing", "for": "2h" }),
            "for",
            "Escolha 1 hora, 8 horas ou até amanhã.",
        ),
    ] {
        app.put(level_url(&world, &world.general))
            .acting_as(&bia_user)
            .json(body)
            .await
            .assert_invalid_messages(&[(field, message)]);
    }

    Ok(())
}

#[laravel::test]
async fn choosing_another_level_drops_the_end_and_a_mute_does_not_touch_another_member(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Bia").await?;
    let (_, caio) = person(&world, "Caio").await?;
    app.travel_to(instant("2026-12-09T12:00:00Z"));
    mute_for(&app, &world, &bia_user, "1h").await;

    assert_eq!(effective_level(&caio, &world.general).await?.level, Mentions);

    app.put(level_url(&world, &world.general))
        .acting_as(&bia_user)
        .json(json!({ "level": "all" }))
        .await
        .assert_status(200);
    app.travel(2.hours());

    let chosen = effective_level(&bia, &world.general).await?;
    assert_eq!((chosen.level, chosen.is_default, chosen.until), (All, false, None));

    Ok(())
}

#[laravel::test]
async fn the_shell_says_until_when_a_conversation_is_muted_and_whether_the_flag_is_on(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, _) = person(&world, "Bia").await?;
    app.travel_to(instant("2026-12-09T12:00:00Z"));
    mute_for(&app, &world, &bia_user, "1h").await;

    app.get(world.channel_url(&world.general))
        .acting_as(&bia_user)
        .await
        .assert_inertia()
        .equals("shell.channel_mute", true)
        .equals("shell.channels.0.notification_level", "nothing")
        .equals("shell.channels.0.muted_until", "2026-12-09T13:00:00Z")
        .equals("conversation.notification_level.until", "2026-12-09T13:00:00Z");

    app.travel(61.minutes());
    app.get(world.channel_url(&world.general))
        .acting_as(&bia_user)
        .await
        .assert_inertia()
        .equals("shell.channels.0.notification_level", "mentions")
        .equals("shell.channels.0.muted_until", serde_json::Value::Null);

    Ok(())
}

#[laravel::test(app = app::testing::without_channel_mute)]
async fn with_the_mute_flag_off_the_shell_says_so(app: Application) -> laravel::Result<()> {
    let world = world().await?;

    app.get(world.channel_url(&world.general))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("shell.channel_mute", false);

    Ok(())
}
