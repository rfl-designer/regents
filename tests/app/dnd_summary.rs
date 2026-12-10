use crate::support;

use app::actions::channels::join_channel;
use app::actions::direct_messages::{DirectTarget, open_direct_message};
use app::actions::notification_levels::choose;
use app::actions::read_markers::advance;
use app::actions::workspaces::create_workspace;
use app::models::{
    ApprovalKind, ApprovalRequest, ApprovalState, Channel, ChannelVisibility, Member, MemberRole, Message,
    NotificationLevel, Run, RunStatus, User,
};
use laravel::db::{self, Json};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use regents_protocol::run::ApprovalAction;
use serde_json::{Value, json};
use support::world::{World, world};

/// The manual period of Ana ends at 10:00; the summary looks at the 24 hours before it.
const ENDS: &str = "2026-12-12T10:00:00Z";
const BEFORE_THE_PERIOD: &str = "2026-12-11T08:00:00Z";
const DURING: &str = "2026-12-12T09:00:00Z";
const AFTER: &str = "2026-12-12T10:30:00Z";
const NOW: &str = "2026-12-12T11:00:00Z";

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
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

async fn manual_period_until(user: &User, until: &str) -> laravel::Result<()> {
    let mut user = User::find_or_fail(user.id).await?;
    update!(user { dnd_until: at(until) }).await?;

    Ok(())
}

async fn summary(app: &Application, world: &World) -> Value {
    summary_for(app, world, &world.owner).await
}

async fn summary_for(app: &Application, world: &World, user: &User) -> Value {
    let user = User::find_or_fail(user.id).await.expect("the user exists");
    let page = app.get(world.channel_url(&world.general)).acting_as(&user).await;

    page.assert_inertia()
        .prop("shell.dnd_summary")
        .cloned()
        .unwrap_or(Value::Null)
}

async fn approval(run: &Run, key: &'static str, state: ApprovalState, expires_at: &str) -> laravel::Result<()> {
    create!(ApprovalRequest {
        run_id: run.id,
        message_id: run.message_id,
        key: key,
        kind: ApprovalKind::Command,
        action: Json(ApprovalAction::Command {
            command: "ls".to_owned()
        }),
        state: state,
        expires_at: at(expires_at),
        device_name: "mac-da-ana",
        root: "/r",
    })
    .await?;

    Ok(())
}

#[laravel::test]
async fn it_counts_what_arrived_in_the_period_for_each_workspace_and_in_total(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (bia, bia_member) = person(&world, "Bia").await?;
    let agent = world.agent("revisor", "/r").await?;
    let direct = open_direct_message(&bia_member, DirectTarget::Member(world.member.clone())).await?;
    manual_period_until(&world.owner, ENDS).await?;

    app.travel_to(at(BEFORE_THE_PERIOD));
    world
        .say_as(&app, &bia, &world.general, "antes @ana", laravel::str::uuid())
        .await
        .assert_status(201);

    app.travel_to(at(DURING));
    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);
    world
        .say_as(&app, &bia, &world.general, "oi @ana", laravel::str::uuid())
        .await
        .assert_status(201);
    world
        .say_as(&app, &bia, &world.general, "de novo @ana", laravel::str::uuid())
        .await
        .assert_status(201);
    world
        .say_as(&app, &bia, &direct, "psiu", laravel::str::uuid())
        .await
        .assert_status(201);
    let mut run = Run::query().filter(Run::agent_id.eq(agent.id)).first_or_fail().await?;
    update!(run {
        status: RunStatus::Failed,
        finished_at: laravel::now(),
    })
    .await?;
    approval(&run, "live", ApprovalState::Pending, "2026-12-12T12:00:00Z").await?;
    approval(&run, "late", ApprovalState::Pending, "2026-12-12T09:30:00Z").await?;
    approval(&run, "gone", ApprovalState::Expired, "2026-12-12T09:30:00Z").await?;
    approval(&run, "done", ApprovalState::Approved, "2026-12-12T09:30:00Z").await?;
    let (scope, subject_id, now) = ("agent", agent.id, laravel::now());
    db::query!(
        "INSERT INTO budget_alerts (scope, subject_id, window_ends_at, created_at, updated_at)
         VALUES ({scope}, {subject_id}, {now}, {now}, {now})"
    )
    .insert()
    .await?;

    let second = db::transaction(async |tx| create_workspace(tx, &world.owner, "Segunda").await).await?;
    let caio = Member::factory()
        .for_(Member::workspace, &second)
        .state(|member, _| member.role(MemberRole::Member))
        .create()
        .await?;
    let second_general = Channel::find_or_fail(second.default_channel_id.expect("a default channel")).await?;
    db::transaction(async |tx| join_channel(tx, &caio, &second_general).await).await?;
    let direct = Message::factory()
        .for_(Message::channel, &second_general)
        .for_(Message::member, &caio)
        .state(|message, _| message.sequence(1).body("oi @ana"))
        .create()
        .await?;
    app::actions::mentions::record(direct.id, &direct.body).await?;

    app.travel_to(at(AFTER));
    world
        .say_as(&app, &bia, &world.general, "depois @ana", laravel::str::uuid())
        .await
        .assert_status(201);
    app.travel_to(at(NOW));

    let summary = summary(&app, &world).await;

    assert_eq!(summary["to"], ENDS);
    assert_eq!(summary["from"], Value::Null);
    assert_eq!(
        summary["totals"],
        json!({
            "approvals": 4, "approvals_pending": 1, "approvals_expired": 2, "approvals_decided": 1,
            "mentions": 3, "direct_messages": 1, "run_failures": 1, "budgets": 1
        })
    );
    let workspaces = summary["workspaces"].as_array().expect("a list");
    assert_eq!(workspaces.len(), 2);
    assert_eq!(workspaces[0]["name"], "Orquestra");
    assert_eq!(workspaces[0]["mentions"], 2);
    assert_eq!(workspaces[0]["approvals"], 4);
    assert_eq!(workspaces[1]["workspace_id"], second.id);
    assert_eq!(workspaces[1]["name"], "Segunda");
    assert_eq!(workspaces[1]["mentions"], 1);
    assert_eq!(workspaces[1]["approvals"], 0);

    Ok(())
}

#[laravel::test]
async fn a_mention_in_a_private_channel_the_member_is_not_in_does_not_count(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (bia, bia_member) = person(&world, "Bia").await?;
    let secret = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .state(|channel, _| channel.visibility(ChannelVisibility::Private))
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, &bia_member, &secret).await).await?;
    manual_period_until(&world.owner, ENDS).await?;

    app.travel_to(at(DURING));
    world
        .say_as(&app, &bia, &secret, "segredo @ana", laravel::str::uuid())
        .await
        .assert_status(201);
    world
        .say_as(&app, &bia, &world.general, "aberto @ana", laravel::str::uuid())
        .await
        .assert_status(201);
    app.travel_to(at(NOW));

    assert_eq!(summary(&app, &world).await["totals"]["mentions"], 1);

    Ok(())
}

#[laravel::test]
async fn a_conversation_set_to_nothing_and_a_message_already_read_do_not_count(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia, bia_member) = person(&world, "Bia").await?;
    let quiet = world.channel().await?;
    db::transaction(async |tx| join_channel(tx, &bia_member, &quiet).await).await?;
    choose(&world.member, &quiet, NotificationLevel::Nothing).await?;
    manual_period_until(&world.owner, ENDS).await?;

    app.travel_to(at(DURING));
    world
        .say_as(&app, &bia, &quiet, "psiu @ana", laravel::str::uuid())
        .await
        .assert_status(201);
    world
        .say_as(&app, &bia, &world.general, "lida @ana", laravel::str::uuid())
        .await
        .assert_status(201);
    let read = Message::query()
        .filter(Message::channel_id.eq(world.general.id))
        .order_by(Message::sequence.desc())
        .first_or_fail()
        .await?;
    advance(&world.member, &world.general, &read).await?;
    world
        .say_as(&app, &bia, &world.general, "nova @ana", laravel::str::uuid())
        .await
        .assert_status(201);
    app.travel_to(at(NOW));

    assert_eq!(summary(&app, &world).await["totals"]["mentions"], 1);

    Ok(())
}

#[laravel::test]
async fn nothing_arrived_while_it_held_so_the_summary_is_null(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    manual_period_until(&world.owner, ENDS).await?;
    app.travel_to(at(NOW));

    assert_eq!(summary(&app, &world).await, Value::Null);

    Ok(())
}

#[laravel::test]
async fn while_the_period_holds_there_is_no_summary(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (bia, _) = person(&world, "Bia").await?;
    manual_period_until(&world.owner, "2026-12-12T12:00:00Z").await?;
    app.travel_to(at(DURING));
    world
        .say_as(&app, &bia, &world.general, "oi @ana", laravel::str::uuid())
        .await
        .assert_status(201);
    app.travel_to(at(NOW));

    assert_eq!(summary(&app, &world).await, Value::Null);

    Ok(())
}

#[laravel::test]
async fn a_period_that_ended_more_than_a_day_ago_has_no_summary(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (bia, _) = person(&world, "Bia").await?;
    manual_period_until(&world.owner, "2026-12-11T10:00:00Z").await?;
    app.travel_to(at("2026-12-11T09:00:00Z"));
    world
        .say_as(&app, &bia, &world.general, "oi @ana", laravel::str::uuid())
        .await
        .assert_status(201);
    app.travel_to(at("2026-12-12T10:00:01Z") + 1.hours());

    assert_eq!(summary(&app, &world).await, Value::Null);

    Ok(())
}

#[laravel::test(app = app::testing::without_dnd_summary)]
async fn the_flag_off_sends_no_summary(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (bia, _) = person(&world, "Bia").await?;
    manual_period_until(&world.owner, ENDS).await?;
    app.travel_to(at(DURING));
    world
        .say_as(&app, &bia, &world.general, "oi @ana", laravel::str::uuid())
        .await
        .assert_status(201);
    app.travel_to(at(NOW));

    assert_eq!(summary(&app, &world).await, Value::Null);

    Ok(())
}

#[laravel::test]
async fn a_request_the_user_may_not_decide_is_not_counted_for_them(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (bia, _) = person(&world, "Bia").await?;
    let agent = world.agent("revisor", "/r").await?;
    manual_period_until(&world.owner, ENDS).await?;
    manual_period_until(&bia, ENDS).await?;

    app.travel_to(at(DURING));
    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);
    let run = Run::query().filter(Run::agent_id.eq(agent.id)).first_or_fail().await?;
    approval(&run, "live", ApprovalState::Pending, "2026-12-12T12:00:00Z").await?;
    app.travel_to(at(NOW));

    assert_eq!(
        summary(&app, &world).await["totals"]["approvals"],
        1,
        "the owner of the Device decides"
    );
    assert_eq!(
        summary_for(&app, &world, &bia).await,
        Value::Null,
        "the lock keeps Bia out"
    );

    Ok(())
}
