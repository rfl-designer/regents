use crate::support;

use app::actions::direct_messages::{DirectTarget, open_direct_message};
use app::actions::{budgets, runs};
use app::models::{
    Agent, BoardColumn, BudgetScope, BudgetWindow, DeviceGrant, Message, Run, RunCause, RunStatus, Task,
};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use regents_protocol::run::Tokens;
use serde_json::json;
use support::world::{World, run_count, runs_of, world};

const EXHAUSTED: &str = "@nora não rodou: Budget diário esgotado (1.200 / 1.000) · volta às 00:00";

async fn set_agent_budget(agent: &Agent, tokens: i64, window: BudgetWindow) -> laravel::Result<()> {
    let mut agent = Agent::find_or_fail(agent.id).await?;
    update!(agent {
        budget_tokens: Some(tokens),
        budget_window: Some(window),
    })
    .await?;

    Ok(())
}

async fn set_grant_budget(grant: &DeviceGrant, tokens: i64) -> laravel::Result<()> {
    let mut grant = DeviceGrant::find_or_fail(grant.id).await?;
    update!(grant {
        budget_tokens: Some(tokens),
        budget_window: Some(BudgetWindow::Daily),
    })
    .await?;

    Ok(())
}

/// A finished `Run` of the `Agent` that spent `input` tokens a second ago, which counts in today's window.
async fn spent(agent: &Agent, input: i64) -> laravel::Result<Run> {
    Run::factory()
        .for_(Run::agent, agent)
        .state(move |run, _| {
            run.status(RunStatus::Completed)
                .input_tokens(input)
                .triggered_at(laravel::now().minus(1.seconds()))
        })
        .create()
        .await
}

/// `nora` with a daily `Budget` of 1 000 tokens, 1 200 already spent.
async fn exhausted(world: &World) -> laravel::Result<Agent> {
    let agent = world.agent("nora", "/r").await?;
    set_agent_budget(&agent, 1_000, BudgetWindow::Daily).await?;
    spent(&agent, 1_200).await?;

    Ok(agent)
}

/// The `Message`s of `channel` that no one wrote, oldest first.
async fn notices(channel_id: i64) -> laravel::Result<Vec<Message>> {
    Message::query()
        .filter(Message::channel_id.eq(channel_id) & Message::member_id.is_null() & Message::agent_id.is_null())
        .order_by(Message::sequence)
        .get()
        .await
}

fn bodies(messages: &[Message]) -> Vec<&str> {
    messages.iter().map(|message| message.body.as_str()).collect()
}

#[laravel::test]
async fn a_mention_with_the_agent_budget_exhausted_creates_no_run_and_leaves_one_notice(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = exhausted(&world).await?;

    world.say(&app, &world.general, "@nora oi").await.assert_status(201);

    assert_eq!(runs_of(&agent).await?.len(), 1, "only the finished Run of the window");
    assert_eq!(bodies(&notices(world.general.id).await?), [EXHAUSTED]);

    Ok(())
}

#[laravel::test]
async fn the_notice_reaches_the_client_as_a_message_with_the_system_author(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    exhausted(&world).await?;
    world.say(&app, &world.general, "@nora oi").await.assert_status(201);

    let notice = notices(world.general.id).await?.remove(0);
    assert_eq!((notice.member_id, notice.agent_id), (None, None));
    app.get(world.channel_url(&world.general))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("conversation.messages", 2)
        .equals("conversation.messages.1.author", json!({ "type": "system" }))
        .equals("conversation.messages.1.body", json!(EXHAUSTED));

    Ok(())
}

#[laravel::test]
async fn a_weekly_budget_notice_says_the_day_it_comes_back(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    set_agent_budget(&agent, 1_000, BudgetWindow::Weekly).await?;
    spent(&agent, 1_200).await?;

    world.say(&app, &world.general, "@nora oi").await.assert_status(201);

    let notice = notices(world.general.id).await?.remove(0).body;
    assert!(
        notice.starts_with("@nora não rodou: Budget semanal esgotado (1.200 / 1.000) · volta em ")
            && notice.ends_with(" às 00:00"),
        "{notice}"
    );

    Ok(())
}

#[laravel::test]
async fn a_device_grant_budget_blocks_the_mention_and_the_notice_names_the_device(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    set_grant_budget(&world.grant, 1_000).await?;
    spent(&agent, 1_200).await?;

    world.say(&app, &world.general, "@nora oi").await.assert_status(201);

    assert_eq!(runs_of(&agent).await?.len(), 1);
    assert_eq!(
        bodies(&notices(world.general.id).await?),
        ["@nora não rodou: Budget diário do Device esgotado (1.200 / 1.000) · volta às 00:00"]
    );

    Ok(())
}

#[laravel::test]
async fn the_device_grant_counts_the_runs_of_all_its_agents(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let nora = world.agent("nora", "/r").await?;
    let other = world.agent("outro", "/r").await?;
    set_grant_budget(&world.grant, 1_000).await?;
    spent(&other, 1_200).await?;

    world.say(&app, &world.general, "@nora oi").await.assert_status(201);

    assert!(runs_of(&nora).await?.is_empty());
    assert_eq!(notices(world.general.id).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn a_direct_message_with_the_budget_exhausted_leaves_the_notice_in_the_conversation(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = exhausted(&world).await?;
    let direct = open_direct_message(&world.member, DirectTarget::Agent(agent.clone())).await?;

    world.say(&app, &direct, "oi").await.assert_status(201);

    assert_eq!(runs_of(&agent).await?.len(), 1);
    assert_eq!(bodies(&notices(direct.id).await?), [EXHAUSTED]);
    assert!(notices(world.general.id).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn without_a_budget_the_mention_queues_a_run_and_leaves_no_notice(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    spent(&agent, 5_000_000).await?;

    world.say(&app, &world.general, "@nora oi").await.assert_status(201);

    assert_eq!(runs_of(&agent).await?.len(), 2);
    assert!(notices(world.general.id).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_ceiling_lowered_under_the_consumption_blocks_the_next_trigger_at_once(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    set_agent_budget(&agent, 5_000, BudgetWindow::Daily).await?;
    spent(&agent, 1_200).await?;

    world.say(&app, &world.general, "@nora um").await.assert_status(201);
    assert_eq!(
        (runs_of(&agent).await?.len(), notices(world.general.id).await?.len()),
        (2, 0)
    );

    set_agent_budget(&agent, 1_000, BudgetWindow::Daily).await?;
    world.say(&app, &world.general, "@nora dois").await.assert_status(201);

    assert_eq!(runs_of(&agent).await?.len(), 2, "no third Run");
    assert_eq!(bodies(&notices(world.general.id).await?), [EXHAUSTED]);

    Ok(())
}

#[laravel::test]
async fn a_ceiling_raised_above_the_consumption_frees_the_next_trigger(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = exhausted(&world).await?;
    world.say(&app, &world.general, "@nora um").await.assert_status(201);
    assert_eq!(runs_of(&agent).await?.len(), 1);

    set_agent_budget(&agent, 2_000, BudgetWindow::Daily).await?;
    world.say(&app, &world.general, "@nora dois").await.assert_status(201);

    let runs = runs_of(&agent).await?;
    assert_eq!(
        (runs.len(), runs[1].status),
        (2, RunStatus::Queued),
        "the blocked trigger never queued: only the new one did"
    );
    assert_eq!(notices(world.general.id).await?.len(), 1, "no new notice");

    Ok(())
}

#[laravel::test]
async fn the_queued_runs_of_the_agent_stop_with_the_cause_budget_and_a_notice(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let other = world.channel().await?;
    world.enroll(&other, &agent).await?;
    // The `Device` is offline: the `Run` waits in the queue.
    world.say(&app, &world.general, "@nora um").await.assert_status(201);
    let queued = runs_of(&agent).await?.remove(0);
    assert_eq!(queued.status, RunStatus::Queued);

    set_agent_budget(&agent, 1_000, BudgetWindow::Daily).await?;
    spent(&agent, 1_200).await?;
    world.say(&app, &other, "@nora dois").await.assert_status(201);

    let stopped = Run::find_or_fail(queued.id).await?;
    assert_eq!(
        (stopped.status, stopped.cause),
        (RunStatus::Stopped, Some(RunCause::Budget))
    );
    let cut = stopped.budget_cut.expect("the numbers of the cut").0;
    assert_eq!(
        (cut.scope, cut.window, cut.used, cut.limit),
        (BudgetScope::Agent, BudgetWindow::Daily, 1_200, 1_000)
    );
    assert_eq!(run_count(RunStatus::Queued).await?, 0, "nothing waits");
    assert_eq!(
        bodies(&notices(world.general.id).await?),
        [EXHAUSTED],
        "where the stopped Run was"
    );
    assert_eq!(bodies(&notices(other.id).await?), [EXHAUSTED], "where the trigger was");

    Ok(())
}

#[laravel::test]
async fn a_task_entering_an_agent_column_with_the_budget_exhausted_creates_no_run(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = exhausted(&world).await?;
    let url = world.channel_url(&world.general);
    app.post(format!("{url}/board"))
        .acting_as(&world.owner)
        .json(json!({}))
        .await
        .assert_redirect();
    let backlog = BoardColumn::query()
        .filter(BoardColumn::name.eq("Backlog"))
        .first_or_fail()
        .await?;
    app.post(format!("{url}/columns"))
        .acting_as(&world.owner)
        .json(json!({ "name": "Feito por Nora", "kind": "agent", "agent_id": agent.id, "instruction": "Crie ola.txt.", "next_column_id": backlog.id, "position": 1 }))
        .await
        .assert_redirect();
    let column = BoardColumn::query()
        .filter(BoardColumn::name.eq("Feito por Nora"))
        .first_or_fail()
        .await?;

    app.post(format!("{url}/tasks"))
        .acting_as(&world.owner)
        .json(json!({ "column_id": column.id, "title": "Escrever", "description": "Escreva ola.txt" }))
        .await
        .assert_redirect();

    let task = Task::query().filter(Task::title.eq("Escrever")).first_or_fail().await?;
    assert_eq!(runs_of(&agent).await?.len(), 1, "only the finished Run of the window");
    assert_eq!(bodies(&notices(task.channel_id).await?), [EXHAUSTED]);

    Ok(())
}

#[laravel::test]
async fn a_ceiling_lowered_on_the_agent_screen_stops_the_queued_runs_at_once(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let other = world.channel().await?;
    world.enroll(&other, &agent).await?;
    // The `Device` is offline: both `Run`s wait in the queue.
    world.say(&app, &world.general, "@nora um").await.assert_status(201);
    world.say(&app, &other, "@nora dois").await.assert_status(201);
    spent(&agent, 1_200).await?;

    app.put(format!("/workspaces/{}/agents/{}/budget", world.workspace.id, agent.id))
        .acting_as(&world.owner)
        .json(json!({ "budget_tokens": 1_000, "budget_window": "daily" }))
        .await
        .assert_status(302);

    assert_eq!(run_count(RunStatus::Queued).await?, 0, "nothing waits");
    assert_eq!(bodies(&notices(world.general.id).await?), [EXHAUSTED]);
    assert_eq!(bodies(&notices(other.id).await?), [EXHAUSTED], "one notice per Run");

    Ok(())
}

#[laravel::test]
async fn a_queued_run_never_starts_once_the_budget_ran_out_after_it_queued(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    world.say(&app, &world.general, "@nora um").await.assert_status(201);
    // The `Run` before it reported its usage only at the end, over the ceiling.
    set_agent_budget(&agent, 1_000, BudgetWindow::Daily).await?;
    spent(&agent, 1_200).await?;

    runs::dispatch(world.device.id).await?;

    let queued = runs_of(&agent).await?.remove(0);
    assert_eq!(
        (queued.status, queued.cause),
        (RunStatus::Stopped, Some(RunCause::Budget))
    );
    assert!(queued.started_at.is_none(), "it never left the queue");
    assert_eq!(
        (
            queued.input_tokens,
            queued.cache_write_tokens,
            queued.cache_read_tokens,
            queued.output_tokens
        ),
        (0, 0, 0, 0),
        "a Run that never started spends nothing"
    );
    assert_eq!(queued.budget_cut.expect("the numbers of the cut").0.used, 1_200);
    assert_eq!(bodies(&notices(world.general.id).await?), [EXHAUSTED]);

    Ok(())
}

#[laravel::test]
async fn a_run_that_crosses_midnight_is_cut_by_the_budget_of_the_day_it_started(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    set_agent_budget(&agent, 1_000, BudgetWindow::Daily).await?;
    // 23:58 in São Paulo, and the usage arrives at 00:05 of the next day.
    let started: Timestamp = "2026-12-08T02:58:00Z".parse().expect("an instant");
    let run = Run::factory()
        .for_(Run::agent, &agent)
        .state(move |run, _| run.status(RunStatus::Running).triggered_at(started).started_at(started))
        .create()
        .await?;
    app.travel_to(started + 7.minutes());

    budgets::record_usage(
        run.id,
        &Tokens {
            input: 1_200,
            cache_write: 0,
            cache_read: 0,
            output: 0,
        },
    )
    .await?;

    let cut = Run::find_or_fail(run.id)
        .await?
        .budget_cut
        .expect("cut by the day it started")
        .0;
    assert_eq!((cut.used, cut.limit), (1_200, 1_000));
    let today = budgets::of_agent(&Agent::find_or_fail(agent.id).await?, "America/Sao_Paulo")
        .await?
        .expect("a Budget");
    assert_eq!(today.used, 0, "the Run counts in the day it started");

    Ok(())
}
