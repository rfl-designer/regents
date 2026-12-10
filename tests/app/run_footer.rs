use crate::support;

use app::models::{Agent, BudgetScope, BudgetWindow, Exhaustion, Message, Run, RunCause, RunStatus};
use laravel::db::Json;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;
use support::world::{World, world};

/// A reply of `agent` in `general` with the `Run` it asked for, which the test then moves to the status it needs.
async fn reply(world: &World, agent: &Agent, sequence: i64) -> laravel::Result<(Message, Run)> {
    let message = create!(Message {
        channel_id: world.general.id,
        agent_id: agent.id,
        sequence: sequence,
        body: "",
    })
    .await?;
    let run = Run::factory()
        .for_(Run::agent, agent)
        .for_(Run::channel, &world.general)
        .for_(Run::message, &message)
        .create()
        .await?;

    Ok((message, run))
}

/// The `run` of the `Message` of `messages` that carries the `Run` `run_id`, as the conversation receives it.
fn run_in(messages: &Value, run_id: i64) -> Value {
    messages["messages"]
        .as_array()
        .expect("the messages of the page")
        .iter()
        .find(|message| message["run"]["id"] == run_id)
        .map(|message| message["run"].clone())
        .expect("a Message carrying the Run")
}

#[laravel::test]
async fn the_message_of_each_run_sends_its_status_cause_and_tokens(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let now: Timestamp = laravel::now().into();

    let (_, queued) = reply(&world, &agent, 100).await?;
    let mut queued_stop = Run::find_or_fail(queued.id).await?;
    update!(queued_stop {
        status: RunStatus::Stopped,
        cause: RunCause::Member,
        finished_at: now,
    })
    .await?;

    let (_, budget) = reply(&world, &agent, 101).await?;
    let mut budget_stop = Run::find_or_fail(budget.id).await?;
    update!(budget_stop {
        status: RunStatus::Stopped,
        cause: RunCause::Budget,
        budget_cut: Some(Json(Box::new(Exhaustion {
            scope: BudgetScope::Agent,
            window: BudgetWindow::Daily,
            used: 1_200,
            limit: 1_000,
            resets_at: now,
            timezone: "America/Sao_Paulo".to_owned(),
        }))),
        finished_at: now,
    })
    .await?;

    let (_, failed) = reply(&world, &agent, 102).await?;
    let mut failed_run = Run::find_or_fail(failed.id).await?;
    update!(failed_run {
        status: RunStatus::Failed,
        error: Some("modelo inválido".to_owned()),
        input_tokens: 1,
        cache_write_tokens: 2,
        cache_read_tokens: 3,
        output_tokens: 4,
        started_at: Some(now),
        finished_at: now,
    })
    .await?;

    let (_, lost) = reply(&world, &agent, 103).await?;
    let mut lost_run = Run::find_or_fail(lost.id).await?;
    update!(lost_run {
        status: RunStatus::Interrupted,
        cause: RunCause::ProcessLost,
        started_at: Some(now),
        finished_at: now,
    })
    .await?;

    let (_, away) = reply(&world, &agent, 104).await?;
    let mut away_run = Run::find_or_fail(away.id).await?;
    update!(away_run {
        status: RunStatus::Interrupted,
        cause: RunCause::DeviceAway,
        started_at: Some(now),
        finished_at: now,
    })
    .await?;

    let (_, waiting) = reply(&world, &agent, 105).await?;

    let response = app
        .get(format!(
            "/workspaces/{}/channels/{}/messages",
            world.workspace.id, world.general.id
        ))
        .acting_as(&world.owner)
        .await;
    response.assert_ok();
    let messages = response.json();

    let run = run_in(&messages, queued.id);
    assert_eq!(
        (
            run["status"].as_str(),
            run["cause"].as_str(),
            run["started_at"].is_null()
        ),
        (Some("stopped"), Some("member"), true),
        "stopped in the queue, before it started"
    );
    assert_eq!(
        (run["tokens"]["input"].as_i64(), run["tokens"]["output"].as_i64()),
        (Some(0), Some(0)),
        "zero tokens"
    );

    let run = run_in(&messages, budget.id);
    assert_eq!(
        (run["status"].as_str(), run["cause"].as_str()),
        (Some("stopped"), Some("budget"))
    );
    assert_eq!(
        (run["budget"]["used"].as_i64(), run["budget"]["limit"].as_i64()),
        (Some(1_200), Some(1_000)),
        "the numbers of the cut"
    );

    let run = run_in(&messages, failed.id);
    assert_eq!(
        (run["status"].as_str(), run["cause"].is_null(), run["error"].as_str()),
        (Some("failed"), true, Some("modelo inválido"))
    );
    assert_eq!(run["tokens"]["cache_read"].as_i64(), Some(3));

    let run = run_in(&messages, lost.id);
    assert_eq!(
        (run["status"].as_str(), run["cause"].as_str()),
        (Some("interrupted"), Some("process_lost"))
    );
    let run = run_in(&messages, away.id);
    assert_eq!(
        (run["status"].as_str(), run["cause"].as_str()),
        (Some("interrupted"), Some("device_away"))
    );

    let run = run_in(&messages, waiting.id);
    assert_eq!(
        (run["status"].as_str(), run["tokens"].is_null()),
        (Some("queued"), true),
        "no tokens before the end"
    );

    Ok(())
}
