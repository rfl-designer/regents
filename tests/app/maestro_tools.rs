use app::actions::members::remove_member;
use app::actions::mentions::handle_of;
use app::models::{
    Agent, AgentChannelParticipant, AuditEvent, AuditSubject, Board, BoardColumn, Channel, ChannelParticipant,
    ChannelVisibility, InteractivePlan, InterviewStyle, Member, Routine, Task, User,
};
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::json;
use support::world::runs_of;

use crate::support;

use crate::maestro_reach::{Asker, LiveMaestro, bia, live_maestro, refused, text};

async fn handle(member: &Member) -> laravel::Result<String> {
    let user = User::find_or_fail(member.user_id).await?;

    Ok(handle_of(&user.name, &user.email, member.id))
}

async fn agent_in(channel: &Channel, agent: &Agent) -> laravel::Result<bool> {
    AgentChannelParticipant::query()
        .filter(AgentChannelParticipant::channel_id.eq(channel.id) & AgentChannelParticipant::agent_id.eq(agent.id))
        .exists()
        .await
}

async fn member_in(channel: &Channel, member: &Member) -> laravel::Result<bool> {
    ChannelParticipant::query()
        .filter(ChannelParticipant::channel_id.eq(channel.id) & ChannelParticipant::member_id.eq(member.id))
        .exists()
        .await
}

fn said(live_reply: &serde_json::Value, expected: &str) {
    assert_eq!(live_reply["isError"], serde_json::Value::Null, "{live_reply}");
    assert_eq!(text(live_reply), expected);
}

impl LiveMaestro {
    async fn tool_names(&mut self) -> Vec<String> {
        self.definitions()
            .await
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect()
    }
}

/// Scenarios 13 and 21: the channel has Ana as its creator and participant and the `Maestro` inside; the same name
/// again creates nothing.
#[laravel::test]
async fn create_channel_makes_the_member_its_creator(app: Application) -> laravel::Result<()> {
    let mut live = live_maestro(&app, Asker::Ana).await?;
    let names = live.tool_names().await;
    for tool in [
        "create_channel",
        "invite_to_channel",
        "remove_from_channel",
        "create_board",
        "create_column",
        "move_task",
        "create_routine",
        "create_agent",
    ] {
        assert!(names.iter().any(|name| name == tool), "{names:?}");
    }

    let arguments = json!({ "name": "Lançamento", "visibility": "private" });
    said(
        &live.call("create_channel", arguments.clone()).await,
        "Created #lancamento (private).",
    );
    let channel = Channel::query()
        .filter(Channel::name.eq("lancamento"))
        .first_or_fail()
        .await?;
    assert_eq!(channel.creator_member_id, Some(live.world.member.id));
    assert_eq!(channel.visibility, ChannelVisibility::Private);
    assert!(member_in(&channel, &live.world.member).await?);
    assert!(agent_in(&channel, &live.world.maestro().await?).await?);

    refused(
        &live.call("create_channel", arguments).await,
        "A channel with this name already exists.",
    );
    assert_eq!(
        Channel::query().filter(Channel::name.eq("lancamento")).count().await?,
        1
    );
    refused(
        &live
            .call("create_channel", json!({ "name": "!!", "visibility": "public" }))
            .await,
        "Use letters, numbers and hyphens.",
    );
    refused(
        &live
            .call("create_channel", json!({ "name": "outro", "visibility": "secreto" }))
            .await,
        "visibility is public or private.",
    );

    Ok(())
}

/// Scenarios 14 and 21: an `Agent` in a public channel, a `Member` in a private one, each once; a `Member` in a public
/// channel and a paused `Agent` refused; Bia invites only where she is.
#[laravel::test]
async fn invite_to_channel_does_what_the_member_could_do(app: Application) -> laravel::Result<()> {
    let mut live = live_maestro(&app, Asker::Ana).await?;
    let revisor = live.world.agent_outside("revisor", "/r").await?;
    let (_, bia) = bia(&live.world).await?;
    let bia_handle = handle(&bia).await?;
    let produto = live.produto.clone();
    let rh = live.rh.clone();

    let invite = json!({ "channel": "#produto", "who": "@revisor" });
    said(
        &live.call("invite_to_channel", invite.clone()).await,
        "Invited @revisor to #produto.",
    );
    assert!(agent_in(&produto, &revisor).await?);
    said(&live.call("invite_to_channel", invite).await, "Already in #produto.");

    let invite = json!({ "channel": "rh", "who": bia_handle });
    let added = live.call("invite_to_channel", invite.clone()).await;
    assert!(
        text(&added).starts_with("Added ") && text(&added).ends_with(" to #rh."),
        "{added}"
    );
    assert!(member_in(&rh, &bia).await?);
    said(&live.call("invite_to_channel", invite).await, "Already in #rh.");
    let with_at = json!({ "channel": "rh", "who": format!("@{bia_handle}") });
    said(&live.call("invite_to_channel", with_at).await, "Already in #rh.");

    refused(
        &live
            .call("invite_to_channel", json!({ "channel": "#produto", "who": bia_handle }))
            .await,
        "Members join public channels by themselves.",
    );
    assert!(!member_in(&produto, &bia).await?);
    let mut paused = live.world.agent_outside("pausado", "/r").await?;
    update!(paused {
        paused_at: Some(laravel::now())
    })
    .await?;
    refused(
        &live
            .call("invite_to_channel", json!({ "channel": "#produto", "who": "@pausado" }))
            .await,
        "This Agent is paused.",
    );
    refused(
        &live
            .call("invite_to_channel", json!({ "channel": "#produto", "who": "@ninguem" }))
            .await,
        "There is no agent named @ninguem.",
    );

    Ok(())
}

/// The other half of scenario 14: Bia invites only to a channel she is in, and a private one she is not in does not
/// exist for her.
#[laravel::test]
async fn invite_to_channel_refuses_where_the_member_is_not(app: Application) -> laravel::Result<()> {
    let mut live = live_maestro(&app, Asker::Bia).await?;
    let revisor = live.world.agent_outside("revisor", "/r").await?;

    refused(
        &live
            .call("invite_to_channel", json!({ "channel": "#produto", "who": "@revisor" }))
            .await,
        "You are not in that conversation.",
    );
    refused(
        &live
            .call("invite_to_channel", json!({ "channel": "#rh", "who": "@revisor" }))
            .await,
        "There is no channel named #rh.",
    );
    assert!(!agent_in(&live.produto, &revisor).await?);

    Ok(())
}

/// Scenarios 15 and 21: an `Agent` leaves once; the `Maestro` and a `Member` stay.
#[laravel::test]
async fn remove_from_channel_takes_out_only_an_agent(app: Application) -> laravel::Result<()> {
    let mut live = live_maestro(&app, Asker::Ana).await?;
    let revisor = live.world.agent_outside("revisor", "/r").await?;
    let produto = live.produto.clone();
    live.world.enroll(&produto, &revisor).await?;
    let (_, bia) = bia(&live.world).await?;
    let bia_handle = handle(&bia).await?;

    let remove = json!({ "channel": "#produto", "agent": "@revisor" });
    said(
        &live.call("remove_from_channel", remove.clone()).await,
        "Removed @revisor from #produto.",
    );
    assert!(!agent_in(&produto, &revisor).await?);
    said(&live.call("remove_from_channel", remove).await, "Not in #produto.");
    refused(
        &live
            .call(
                "remove_from_channel",
                json!({ "channel": "#produto", "agent": "@maestro" }),
            )
            .await,
        "The maestro does not leave the channels.",
    );
    assert!(agent_in(&produto, &live.world.maestro().await?).await?);
    refused(
        &live
            .call(
                "remove_from_channel",
                json!({ "channel": "#geral", "agent": bia_handle }),
            )
            .await,
        "A Member cannot remove another Member.",
    );
    assert!(member_in(&live.world.general, &bia).await?);

    let mut outside = live_maestro(&app, Asker::Bia).await?;
    let revisor = outside.world.agent_outside("revisor", "/r").await?;
    let produto = outside.produto.clone();
    outside.world.enroll(&produto, &revisor).await?;
    refused(
        &outside
            .call(
                "remove_from_channel",
                json!({ "channel": "#produto", "agent": "@revisor" }),
            )
            .await,
        "You are not in that conversation.",
    );
    assert!(agent_in(&produto, &revisor).await?);

    Ok(())
}

/// Scenario 9d: two `Member`s with the handle `joao-silva`: the tool lists both and takes the id.
#[laravel::test]
async fn an_ambiguous_handle_lists_the_candidates_and_the_id_decides(app: Application) -> laravel::Result<()> {
    let mut live = live_maestro(&app, Asker::Ana).await?;
    let mut twins = Vec::new();
    for email in ["joao.silva@um.test", "joao.silva@dois.test"] {
        let member = Member::factory()
            .for_(Member::workspace, &live.world.workspace)
            .state(|member, _| member.role(app::models::MemberRole::Member))
            .create()
            .await?;
        let mut user = User::find_or_fail(member.user_id).await?;
        update!(user {
            name: "João Silva",
            email: email,
        })
        .await?;
        twins.push(member);
    }

    let ambiguous = live
        .call("invite_to_channel", json!({ "channel": "#rh", "who": "joao-silva" }))
        .await;
    assert_eq!(ambiguous["isError"], true);
    let message = text(&ambiguous);
    assert!(message.starts_with("Ambiguous name joao-silva: "), "{message}");
    for (member, email) in twins.iter().zip(["joao.silva@um.test", "joao.silva@dois.test"]) {
        assert!(
            message.contains(&format!("João Silva ({email}, id {})", member.id)),
            "{message}"
        );
    }
    assert!(message.ends_with(". Use the id."));
    assert!(!member_in(&live.rh, &twins[0]).await?);

    let by_id = live
        .call(
            "invite_to_channel",
            json!({ "channel": "#rh", "who": twins[1].id.to_string() }),
        )
        .await;
    said(&by_id, "Added João Silva to #rh.");
    assert!(member_in(&live.rh, &twins[1]).await? && !member_in(&live.rh, &twins[0]).await?);

    Ok(())
}

/// Scenario 20: with no origin `Member`, every management tool refuses.
#[laravel::test]
async fn with_no_origin_member_the_tools_refuse(app: Application) -> laravel::Result<()> {
    let mut live = live_maestro(&app, Asker::Bia).await?;
    let (_, bia) = bia(&live.world).await?;
    remove_member(&live.world.owner, &bia).await.expect("Bia leaves");

    for (tool, arguments) in [
        ("create_channel", json!({ "name": "orfao", "visibility": "public" })),
        ("invite_to_channel", json!({ "channel": "#geral", "who": "@maestro" })),
        (
            "remove_from_channel",
            json!({ "channel": "#geral", "agent": "@maestro" }),
        ),
        ("create_board", json!({ "channel": "#geral" })),
        (
            "create_column",
            json!({ "channel": "#geral", "name": "Nova", "kind": "passive" }),
        ),
        ("move_task", json!({ "channel": "#geral", "task": 1, "column": "Done" })),
        (
            "create_routine",
            json!({ "name": "R", "instruction": "x", "agent": "@maestro", "destination": "#geral", "cron": "0 9 * * *" }),
        ),
        (
            "create_agent",
            json!({ "name": "orfa", "description": "x", "instructions": "x", "device": "mac-da-ana", "root": "/r/orfa", "cli": "claude" }),
        ),
    ] {
        refused(&live.call(tool, arguments).await, "This request has no origin Member.");
    }
    assert_eq!(Channel::query().filter(Channel::name.eq("orfao")).count().await?, 0);

    Ok(())
}

/// Scenarios 16 and 21: the creator of a channel gives it a `Board` (twice: one `Board`); an ordinary `Member` who did
/// not create the channel is refused.
#[laravel::test]
async fn create_board_follows_who_configures_the_channel(app: Application) -> laravel::Result<()> {
    let mut live = live_maestro(&app, Asker::Bia).await?;
    said(
        &live
            .call("create_channel", json!({ "name": "da-bia", "visibility": "public" }))
            .await,
        "Created #da-bia (public).",
    );
    let own = Channel::query()
        .filter(Channel::name.eq("da-bia"))
        .first_or_fail()
        .await?;

    for _ in 0..2 {
        said(
            &live.call("create_board", json!({ "channel": "#da-bia" })).await,
            "#da-bia has a board.",
        );
    }
    assert_eq!(Board::query().filter(Board::channel_id.eq(own.id)).count().await?, 1);
    refused(
        &live.call("create_board", json!({ "channel": "#geral" })).await,
        "Only an Owner, an Admin or the channel creator can configure its board.",
    );
    refused(
        &live
            .call(
                "create_column",
                json!({ "channel": "#geral", "name": "Nova", "kind": "passive" }),
            )
            .await,
        "Only an Owner, an Admin or the channel creator can configure its board.",
    );
    let general = live.world.general.id;
    assert_eq!(Board::query().filter(Board::channel_id.eq(general)).count().await?, 0);

    Ok(())
}

/// Scenarios 16, 17 and 21: an `Agent` column with an `Agent` of the channel, once; one with an `Agent` outside is
/// refused; a move to it starts the `Run` of the `Agent` with Ana as who moved, and the same move again changes nothing.
#[laravel::test]
async fn a_column_of_an_agent_and_a_move_start_its_run(app: Application) -> laravel::Result<()> {
    let mut live = live_maestro(&app, Asker::Ana).await?;
    let revisor = live.world.agent_outside("revisor", "/r").await?;
    let produto = live.produto.clone();
    live.world.enroll(&produto, &revisor).await?;
    live.world.agent_outside("distante", "/r").await?;

    let column = json!({
        "channel": "#produto", "name": "Revisão", "kind": "agent", "agent": "@revisor",
        "instruction": "Revise o texto.", "next": "Done",
    });
    said(
        &live.call("create_column", column.clone()).await,
        "Created the column Revisão in #produto.",
    );
    refused(
        &live.call("create_column", column).await,
        "A column with this name already exists.",
    );
    assert_eq!(
        BoardColumn::query()
            .filter(BoardColumn::name.eq("Revisão"))
            .count()
            .await?,
        1
    );
    refused(
        &live
            .call(
                "create_column",
                json!({ "channel": "#produto", "name": "Longe", "kind": "agent", "agent": "@distante", "instruction": "x", "next": "Done" }),
            )
            .await,
        "Pick an Agent invited to this channel.",
    );
    refused(
        &live
            .call(
                "create_column",
                json!({ "channel": "#produto", "name": "Nada", "kind": "agent", "agent": "@revisor", "next": "Fim" }),
            )
            .await,
        "The destination must be another column of this board.",
    );

    live.call(
        "create_task",
        json!({ "channel": "#produto", "title": "Texto do site" }),
    )
    .await;
    let task = Task::query()
        .filter(Task::title.eq("Texto do site"))
        .first_or_fail()
        .await?;
    let mut task_moved = task.clone();
    update!(task_moved {
        moved_by_member_id: None::<i64>
    })
    .await?;
    let moved = live
        .call(
            "move_task",
            json!({ "channel": "#produto", "task": task.id, "column": "Revisão" }),
        )
        .await;
    said(&moved, &format!("Moved task {} to Revisão.", task.id));
    let task = Task::find_or_fail(task.id).await?;
    assert_eq!(task.moved_by_member_id, Some(live.world.member.id));
    let runs = runs_of(&revisor).await?;
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].channel_id, task.channel_id);
    assert_eq!(runs[0].origin_member_id, Some(live.world.member.id));

    let again = live
        .call(
            "move_task",
            json!({ "channel": "#produto", "task": task.id, "column": "Revisão" }),
        )
        .await;
    said(&again, &format!("Task {} is already in Revisão.", task.id));
    assert_eq!(runs_of(&revisor).await?.len(), 1);

    let mut outside = live_maestro(&app, Asker::Bia).await?;
    refused(
        &outside
            .call(
                "move_task",
                json!({ "channel": "#produto", "task": task.id, "column": "Done" }),
            )
            .await,
        "You are not in that conversation.",
    );

    Ok(())
}

fn routine(destination: &str, agent: &str) -> serde_json::Value {
    json!({ "name": "Resumo", "instruction": "Resuma a semana.", "agent": agent, "destination": destination, "cron": "0 9 * * 1" })
}

async fn last_audit(kind: AuditSubject) -> laravel::Result<AuditEvent> {
    AuditEvent::query()
        .filter(AuditEvent::subject_type.eq(kind))
        .order_by(AuditEvent::id.desc())
        .first_or_fail()
        .await
}

/// Scenarios 18, 21 and 21a: the `Routine` has Ana as its creator and an `AuditEvent` through the `Maestro`; the same
/// call again creates a 2nd `Routine`; `dm` opens the `DirectMessage` of Ana with the `Agent`.
#[laravel::test]
async fn create_routine_is_of_the_member_through_the_maestro(app: Application) -> laravel::Result<()> {
    let mut live = live_maestro(&app, Asker::Ana).await?;

    let created = live.call("create_routine", routine("#produto", "@maestro")).await;
    assert!(text(&created).starts_with("Created the routine Resumo"), "{created}");
    let first = Routine::query().order_by(Routine::id.desc()).first_or_fail().await?;
    assert_eq!(first.creator_member_id, live.world.member.id);
    assert_eq!(first.channel_id, live.produto.id);
    let audit = last_audit(AuditSubject::Routine).await?;
    assert_eq!(audit.user_id, Some(live.world.owner.id));
    assert_eq!(audit.user_name, "Ana");
    assert_eq!(audit.via.map(|via| via.0), Some(vec!["maestro".to_owned()]));

    live.call("create_routine", routine("#produto", "@maestro")).await;
    assert_eq!(Routine::query().filter(Routine::name.eq("Resumo")).count().await?, 2);

    let revisor = live.world.agent_outside("revisor", "/r").await?;
    let direct = live.call("create_routine", routine("dm", "@revisor")).await;
    assert!(
        text(&direct).ends_with("in the direct message with @revisor."),
        "{direct}"
    );
    let opened = Channel::query()
        .filter(Channel::direct_key.eq(format!("a:{}:{}", live.world.member.id, revisor.id).as_str()))
        .first_or_fail()
        .await?;
    let last = Routine::query().order_by(Routine::id.desc()).first_or_fail().await?;
    assert_eq!((last.channel_id, last.agent_id), (opened.id, revisor.id));

    refused(
        &live.call("create_routine", routine("#produto", "@revisor")).await,
        "This Agent is not in the chosen destination.",
    );
    let often =
        json!({ "name": "R", "instruction": "x", "agent": "@maestro", "destination": "#produto", "cron": "* * * * *" });
    let refusal = live.call("create_routine", often).await;
    assert_eq!(refusal["isError"], true);
    assert!(text(&refusal).contains("15 minutes"), "{refusal}");

    let mut bia = live_maestro(&app, Asker::Bia).await?;
    refused(
        &bia.call("create_routine", routine("#rh", "@maestro")).await,
        "There is no destination named #rh.",
    );

    Ok(())
}

fn new_agent(name: &str) -> serde_json::Value {
    json!({
        "name": name, "description": "Revisa textos.", "instructions": "Revise com cuidado.",
        "device": "mac-da-ana", "root": "/r/textos", "cli": "claude",
    })
}

/// Scenarios 19, 21 and 5: Bia may not create an `Agent`; Ana creates it in no `Channel`, through the `Maestro`; the
/// same name again, and `maestro`, are names in use.
#[laravel::test]
async fn create_agent_needs_an_owner_or_an_admin(app: Application) -> laravel::Result<()> {
    let mut bia = live_maestro(&app, Asker::Bia).await?;
    refused(
        &bia.call("create_agent", new_agent("escritor")).await,
        "Only an Owner or an Admin can create an Agent.",
    );
    assert_eq!(Agent::query().filter(Agent::name.eq("escritor")).count().await?, 0);

    let mut live = live_maestro(&app, Asker::Ana).await?;
    let created = live.call("create_agent", new_agent("escritor")).await;
    said(
        &created,
        "Created @escritor. It is in no channel: invite it with invite_to_channel.",
    );
    let agent = Agent::query()
        .filter(Agent::name.eq("escritor") & Agent::workspace_id.eq(live.world.workspace.id))
        .first_or_fail()
        .await?;
    assert_eq!(
        AgentChannelParticipant::query()
            .filter(AgentChannelParticipant::agent_id.eq(agent.id))
            .count()
            .await?,
        0
    );
    let audit = last_audit(AuditSubject::Agent).await?;
    assert_eq!((audit.subject_id, audit.user_id), (agent.id, Some(live.world.owner.id)));
    assert_eq!(audit.via.map(|via| via.0), Some(vec!["maestro".to_owned()]));

    for name in ["escritor", "maestro"] {
        let again = live.call("create_agent", new_agent(name)).await;
        assert_eq!(again["isError"], true);
        assert_eq!(text(&again), "An Agent with this name already exists.");
    }
    refused(
        &live
            .call("create_agent", json!({ "name": "x", "description": "x", "instructions": "x", "device": "pc", "root": "/r/x", "cli": "claude" }))
            .await,
        "There is no device named pc.",
    );

    Ok(())
}

/// Scenario 19, the chain: `bela` mentioned the `Maestro`, so the `AuditEvent` is through `maestro` and `bela`.
#[laravel::test]
async fn in_a_chain_the_audit_names_the_agent_that_asked(app: Application) -> laravel::Result<()> {
    let mut live = live_maestro(&app, Asker::Chain).await?;
    assert_eq!(live.run.origin_member_id, Some(live.world.member.id));

    said(
        &live.call("create_agent", new_agent("escritor")).await,
        "Created @escritor. It is in no channel: invite it with invite_to_channel.",
    );
    let audit = last_audit(AuditSubject::Agent).await?;
    assert_eq!(
        audit.via.map(|via| via.0),
        Some(vec!["maestro".to_owned(), "bela".to_owned()])
    );

    Ok(())
}

#[laravel::test]
async fn the_definition_of_move_task_offers_the_two_styles(app: Application) -> laravel::Result<()> {
    let mut live = live_maestro(&app, Asker::Ana).await?;
    let definitions = live.definitions().await;
    let tool = definitions
        .iter()
        .find(|tool| tool["name"] == "move_task")
        .expect("the tool move_task");
    let style = &tool["inputSchema"]["properties"]["style"];

    assert_eq!(style["enum"], json!(["alinhar", "desbravar"]));
    let description = style["description"].as_str().expect("a description");
    assert!(
        !description.contains("grill") && !description.contains("wayfinder"),
        "{description}"
    );

    Ok(())
}

/// Spec #200, 4.2: the `Maestro` moves a `Task` to the InteractivePlan as the `Member` who asked, with the style.
#[laravel::test]
async fn move_task_takes_the_style_of_the_interactive_plan(app: Application) -> laravel::Result<()> {
    let mut live = live_maestro(&app, Asker::Ana).await?;
    live.call("create_task", json!({ "channel": "#produto", "title": "Login" }))
        .await;
    let task = Task::query().filter(Task::title.eq("Login")).first_or_fail().await?;

    refused(
        &live
            .call(
                "move_task",
                json!({ "channel": "#produto", "task": task.id, "column": "InteractivePlan", "style": "x" }),
            )
            .await,
        "style is one of: alinhar, desbravar.",
    );
    said(
        &live
            .call(
                "move_task",
                json!({ "channel": "#produto", "task": task.id, "column": "InteractivePlan", "style": "desbravar" }),
            )
            .await,
        &format!("Moved task {} to InteractivePlan.", task.id),
    );
    let plan = InteractivePlan::query()
        .filter(InteractivePlan::task_id.eq(task.id))
        .first_or_fail()
        .await?;
    assert_eq!(plan.style, InterviewStyle::Desbravar);

    Ok(())
}
