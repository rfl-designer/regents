use crate::support;

use std::sync::atomic::{AtomicI64, Ordering};

use app::actions::budget_alerts::warnings_for;
use app::actions::budgets::record_usage;
use app::actions::channels::join_channel;
use app::actions::push_notifications::subscribe;
use app::models::{Agent, BudgetWindow, Channel, DeviceGrant, Member, MemberRole, Message, Run, RunStatus, User};
use laravel::db;
use laravel::http::client::{self, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use regents_protocol::run::Tokens;
use serde_json::Value;
use support::browser::Browser;
use support::world::{World, world};

static SEQUENCE: AtomicI64 = AtomicI64::new(500);

fn endpoint(name: &str) -> String {
    format!("https://push.test/send/{name}")
}

fn requests_to(sent: &[Request], name: &str) -> Vec<Request> {
    let target = endpoint(name);
    sent.iter().filter(|request| request.url() == target).cloned().collect()
}

struct Person {
    user: User,
    member: Member,
    browser: Browser,
}

async fn person(world: &World, name: &'static str, role: MemberRole) -> laravel::Result<Person> {
    let user = User::factory().state(move |user, _| user.name(name)).create().await?;
    let member = Member::factory()
        .for_(Member::workspace, &world.workspace)
        .for_(Member::user, &user)
        .state(move |member, _| member.role(role))
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, &member, &world.general).await).await?;
    let browser = Browser::new();
    subscribe(&user, &endpoint(name), &browser.p256dh, &browser.auth, "Chrome").await?;

    Ok(Person { user, member, browser })
}

async fn with_agent_budget(agent: &Agent, tokens: i64) -> laravel::Result<()> {
    let mut agent = Agent::find_or_fail(agent.id).await?;
    update!(agent {
        budget_tokens: Some(tokens),
        budget_window: Some(BudgetWindow::Daily),
    })
    .await?;

    Ok(())
}

/// A `Running` `Run` of `agent` in `general`.
async fn running(world: &World, agent: &Agent) -> laravel::Result<Run> {
    let channel: &Channel = &world.general;
    let reply = create!(Message {
        channel_id: channel.id,
        agent_id: agent.id,
        sequence: SEQUENCE.fetch_add(1, Ordering::Relaxed),
        body: "",
    })
    .await?;
    let started = laravel::now().timestamp();
    let grant_id = world.grant.id;

    Run::factory()
        .for_(Run::agent, agent)
        .for_(Run::channel, channel)
        .for_(Run::message, &reply)
        .state(move |run, _| {
            run.status(RunStatus::Running)
                .started_at(started)
                .device_grant_id(Some(grant_id))
        })
        .create()
        .await
}

fn tokens(input: u64) -> Tokens {
    Tokens {
        input,
        cache_write: 0,
        cache_read: 0,
        output: 0,
    }
}

#[laravel::test]
async fn crossing_80_percent_makes_an_item_and_no_push_and_100_makes_one_push_per_window(
    app: Application,
) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    with_agent_budget(&agent, 1_000).await?;
    let owner = person(&world, "dono", MemberRole::Owner).await?;
    let first = running(&world, &agent).await?;

    record_usage(first.id, &tokens(800)).await?;

    assert!(http.sent().is_empty(), "80% sends no push");
    let warned = warnings_for(&owner.member, &owner.user).await?;
    assert_eq!(warned.len(), 1);
    assert_eq!((warned[0].percent, warned[0].exhausted), (80, false));

    record_usage(first.id, &tokens(1_000)).await?;
    assert_eq!(requests_to(&http.sent(), "dono").len(), 1, "100% sends one push");
    let notice: Value = serde_json::from_str(&owner.browser.read(requests_to(&http.sent(), "dono")[0].body())).unwrap();
    assert_eq!(notice["title"], "@nora atingiu o Budget");
    let warned = warnings_for(&owner.member, &owner.user).await?;
    assert_eq!((warned[0].percent, warned[0].exhausted), (100, true));

    let second = running(&world, &agent).await?;
    record_usage(second.id, &tokens(300)).await?;
    assert_eq!(
        requests_to(&http.sent(), "dono").len(),
        1,
        "crossing again in the same window sends nothing"
    );

    app.travel(1.days());
    assert!(
        warnings_for(&owner.member, &owner.user).await?.is_empty(),
        "the window turned"
    );
    let third = running(&world, &agent).await?;
    record_usage(third.id, &tokens(1_000)).await?;
    assert_eq!(requests_to(&http.sent(), "dono").len(), 2, "a new window sends again");

    Ok(())
}

#[laravel::test]
async fn the_agent_budget_goes_to_owners_and_admins_and_the_grant_budget_to_the_device_owner(
    _app: Application,
) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let (admin, plain) = (
        person(&world, "admin", MemberRole::Admin).await?,
        person(&world, "membro", MemberRole::Member).await?,
    );
    let device_owner = Browser::new();
    subscribe(
        &world.owner,
        &endpoint("ana"),
        &device_owner.p256dh,
        &device_owner.auth,
        "Chrome",
    )
    .await?;

    with_agent_budget(&agent, 1_000).await?;
    let run = running(&world, &agent).await?;
    record_usage(run.id, &tokens(1_000)).await?;

    assert_eq!(requests_to(&http.sent(), "ana").len(), 1, "the Owner of the Workspace");
    assert_eq!(requests_to(&http.sent(), "admin").len(), 1);
    assert_eq!(
        requests_to(&http.sent(), "membro").len(),
        0,
        "a plain Member sets no ceiling"
    );
    assert!(warnings_for(&plain.member, &plain.user).await?.is_empty());
    assert_eq!(warnings_for(&admin.member, &admin.user).await?.len(), 1);

    let other = world.agent("duda", "/r").await?;
    let mut grant = DeviceGrant::find_or_fail(world.grant.id).await?;
    update!(grant {
        budget_tokens: Some(5_000),
        budget_window: Some(BudgetWindow::Weekly),
    })
    .await?;
    let run = running(&world, &other).await?;
    record_usage(run.id, &tokens(5_000)).await?;

    assert_eq!(requests_to(&http.sent(), "ana").len(), 2, "the owner of the Device");
    assert_eq!(
        requests_to(&http.sent(), "admin").len(),
        1,
        "an Admin does not own the Device"
    );
    let own = Member::query()
        .filter(Member::workspace_id.eq(world.workspace.id) & Member::user_id.eq(world.owner.id))
        .first_or_fail()
        .await?;
    let kinds: Vec<_> = warnings_for(&own, &world.owner)
        .await?
        .iter()
        .map(|item| item.exhausted)
        .collect();
    assert_eq!(kinds, [true, true]);
    assert_eq!(
        warnings_for(&admin.member, &admin.user).await?.len(),
        1,
        "only the Agent budget"
    );

    Ok(())
}

#[laravel::test]
async fn two_crossings_at_once_leave_one_push_and_a_do_not_disturb_keeps_none_for_later(
    _app: Application,
) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    with_agent_budget(&agent, 1_000).await?;
    let owner = person(&world, "dono", MemberRole::Owner).await?;
    let (one, two) = (running(&world, &agent).await?, running(&world, &agent).await?);

    let used = tokens(1_000);
    let (a, b) = tokio::join!(record_usage(one.id, &used), record_usage(two.id, &used));
    a?;
    b?;
    assert_eq!(requests_to(&http.sent(), "dono").len(), 1);

    let mut quiet = owner.user.clone();
    update!(quiet {
        dnd_until: laravel::now().timestamp() + 1.hours()
    })
    .await?;
    let tomorrow = world.agent("duda", "/r").await?;
    with_agent_budget(&tomorrow, 100).await?;
    let run = running(&world, &tomorrow).await?;
    record_usage(run.id, &tokens(100)).await?;
    assert_eq!(
        requests_to(&http.sent(), "dono").len(),
        1,
        "nothing leaves inside the DoNotDisturb"
    );

    Ok(())
}
