use crate::support;

use app::actions::routines::fire_now;
use app::models::{
    Agent, AgentChannelParticipant, AuditAction, AuditEvent, AuditSubject, BoardColumn, Channel, FiringOutcome, Member,
    Message, Run, RunStatus, RunTrigger, User,
};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::json;
use support::world::{World, runs_of, world};

const RETRY_REFUSED: &str = "Este Agent está arquivado.";
const FIRING_DROPPED: &str = "O Agent está arquivado.";
const INVITE_REFUSED: &str = "Este Agent está arquivado.";
const TRIGGER: &str = "Crie o arquivo ola.txt.";

fn archive_url(world: &World, agent: &Agent) -> String {
    format!("/workspaces/{}/agents/{}/archive", world.workspace.id, agent.id)
}

fn agent_url(world: &World, agent: &Agent) -> String {
    format!("/workspaces/{}/agents/{}", world.workspace.id, agent.id)
}

async fn archive(app: &Application, world: &World, agent: &Agent) -> TestResponse {
    app.post(archive_url(world, agent))
        .acting_as(&world.owner)
        .json(json!({}))
        .await
}

async fn archive_events(agent: &Agent) -> laravel::Result<Vec<AuditEvent>> {
    AuditEvent::query()
        .filter(
            AuditEvent::subject_type.eq(AuditSubject::Agent)
                & AuditEvent::subject_id.eq(agent.id)
                & AuditEvent::action.eq(AuditAction::Archived),
        )
        .get()
        .await
}

/// A `Run` of `agent` in `channel` that failed, triggered by `trigger`.
async fn failed_run(agent: &Agent, channel: &Channel, trigger: &Message) -> laravel::Result<Run> {
    let reply = create!(Message {
        channel_id: channel.id,
        agent_id: agent.id,
        sequence: 101,
        body: "Não consegui.",
    })
    .await?;
    let run = Run::factory()
        .for_(Run::agent, agent)
        .for_(Run::channel, channel)
        .for_(Run::message, &reply)
        .state(|run, _| {
            run.status(RunStatus::Failed)
                .agent_name("nora".to_owned())
                .device_name("mac-da-ana".to_owned())
                .error(Some("token vencido".to_owned()))
        })
        .create()
        .await?;
    create!(RunTrigger {
        run_id: run.id,
        message_id: trigger.id,
    })
    .await?;

    Ok(run)
}

#[laravel::test]
async fn archiving_keeps_the_row_and_writes_one_audit_event(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;

    archive(&app, &world, &agent).await.assert_redirect();

    let kept = Agent::find_or_fail(agent.id).await?;
    assert!(kept.archived_at.is_some(), "the row stays, archived");
    let events = archive_events(&agent).await?;
    assert_eq!(events.len(), 1, "one AuditEvent of the archive");
    assert_eq!(events[0].user_id, Some(world.owner.id));
    assert_eq!(events[0].subject_name, "nora");
    assert_eq!(
        events[0].before.as_ref().map(|json| json.0.clone()),
        Some(json!({ "archived": false }))
    );
    assert_eq!(
        events[0].after.as_ref().map(|json| json.0.clone()),
        Some(json!({ "archived": true }))
    );

    archive(&app, &world, &agent).await.assert_redirect();
    assert_eq!(archive_events(&agent).await?.len(), 1, "archiving again writes nothing");

    Ok(())
}

#[laravel::test]
async fn a_common_member_cannot_archive_an_agent(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let visitor = User::factory().create().await?;
    Member::factory()
        .for_(Member::workspace, &world.workspace)
        .for_(Member::user, &visitor)
        .create()
        .await?;

    app.post(archive_url(&world, &agent))
        .acting_as(&visitor)
        .json(json!({}))
        .await
        .assert_status(403);

    assert!(Agent::find_or_fail(agent.id).await?.archived_at.is_none());
    assert!(archive_events(&agent).await?.is_empty(), "no AuditEvent");

    Ok(())
}

#[laravel::test]
async fn a_mention_of_an_archived_agent_creates_no_run(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    archive(&app, &world, &agent).await.assert_redirect();

    world
        .say(&app, &world.general, "@nora crie o arquivo ola.txt")
        .await
        .assert_status(201);

    assert!(runs_of(&agent).await?.is_empty(), "a mention starts no Run");

    Ok(())
}

#[laravel::test]
async fn a_task_entering_the_column_of_an_archived_agent_creates_no_run(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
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
        .json(json!({ "name": "Feito por Nora", "kind": "agent", "agent_id": agent.id, "instruction": TRIGGER, "next_column_id": backlog.id, "position": 1 }))
        .await
        .assert_redirect();
    let column = BoardColumn::query()
        .filter(BoardColumn::name.eq("Feito por Nora"))
        .first_or_fail()
        .await?;
    archive(&app, &world, &agent).await.assert_redirect();

    app.post(format!("{url}/tasks"))
        .acting_as(&world.owner)
        .json(json!({ "column_id": column.id, "title": "Escrever", "description": "Escreva ola.txt" }))
        .await
        .assert_redirect();

    assert!(
        runs_of(&agent).await?.is_empty(),
        "a Column of an archived Agent starts no Run"
    );

    Ok(())
}

#[laravel::test]
async fn a_routine_of_an_archived_agent_is_dropped_with_a_reason_and_no_run(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let routine = world.routine(&agent, "Resuma.").await?;
    archive(&app, &world, &agent).await.assert_redirect();

    let firing = fire_now(&routine).await.expect("the firing is recorded");

    assert_eq!(firing.outcome, Some(FiringOutcome::Dropped));
    assert_eq!(firing.reason.as_deref(), Some(FIRING_DROPPED));
    assert!(runs_of(&agent).await?.is_empty(), "a Routine starts no Run");

    Ok(())
}

#[laravel::test]
async fn a_retry_of_an_archived_agent_is_refused_and_creates_no_run(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let trigger = create!(Message {
        channel_id: world.general.id,
        member_id: Some(world.member.id),
        sequence: 100,
        body: TRIGGER,
    })
    .await?;
    let failed = failed_run(&agent, &world.general, &trigger).await?;
    archive(&app, &world, &agent).await.assert_redirect();

    app.post(format!(
        "/workspaces/{}/channels/{}/runs/{}/retries",
        world.workspace.id, world.general.id, failed.id
    ))
    .acting_as(&world.owner)
    .json(json!({}))
    .await
    .assert_status(409)
    .assert_json_path("error", RETRY_REFUSED);

    assert_eq!(runs_of(&agent).await?.len(), 1, "no new Run");

    Ok(())
}

#[laravel::test]
async fn an_archived_agent_leaves_the_agent_lists_and_cannot_join_a_channel(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let nora = world.agent("nora", "/r").await?;
    let bia = world.agent("bia", "/b").await?;
    let lia = world.agent_outside("lia", "/l").await?;
    archive(&app, &world, &nora).await.assert_redirect();
    let url = world.channel_url(&world.general);

    app.get(&url)
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("conversation.agents", 2)
        .equals("conversation.agents.0.id", bia.id)
        .equals("conversation.agents.1.name", "maestro")
        .has_count("conversation.addable_agents", 1)
        .equals("conversation.addable_agents.0.id", lia.id)
        .has_count("shell.agents", 3);

    let other = world.channel().await?;
    app.post(format!("{}/agents", world.channel_url(&other)))
        .acting_as(&world.owner)
        .json(json!({ "agent_id": nora.id }))
        .await
        .assert_status(422)
        .assert_json_path("errors.agent_id.0", INVITE_REFUSED);
    let joined = AgentChannelParticipant::query()
        .filter(AgentChannelParticipant::channel_id.eq(other.id) & AgentChannelParticipant::agent_id.eq(nora.id))
        .count()
        .await?;
    assert_eq!(joined, 0, "the archived Agent is not invited");

    app.get(format!("/workspaces/{}/direct-messages/create", world.workspace.id))
        .acting_as(&world.owner)
        .await
        .assert_json_count_at("agents", 3);
    app.get(format!("/workspaces/{}/routines", world.workspace.id))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("agents", 2)
        .equals("agents.0.id", bia.id)
        .equals("agents.1.name", "maestro");
    app.get(format!("/workspaces/{}/devices", world.workspace.id))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("devices.0.grants.0.agents", 2);

    Ok(())
}

#[laravel::test]
async fn the_page_and_the_runs_tab_of_an_archived_agent_open_by_its_link(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    archive(&app, &world, &agent).await.assert_redirect();

    app.get(agent_url(&world, &agent))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("agent.archived", true);
    app.get(format!("{}/runs", agent_url(&world, &agent)))
        .acting_as(&world.owner)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn a_message_of_an_archived_agent_says_so_in_its_author(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    create!(Message {
        channel_id: world.general.id,
        agent_id: agent.id,
        sequence: 1,
        body: "Oi.",
    })
    .await?;
    let url = world.channel_url(&world.general);

    app.get(&url)
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("conversation.messages.0.author.archived", false);
    archive(&app, &world, &agent).await.assert_redirect();

    app.get(&url)
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("conversation.messages.0.author.archived", true);

    Ok(())
}
