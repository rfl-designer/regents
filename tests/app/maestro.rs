use crate::support;

use app::actions::agents::{AgentError, NewAgent, create_agent};
use app::actions::audit_events::HOST_CLI;
use app::actions::channels::create_channel;
use app::actions::maestro::{DEFAULT_INSTRUCTIONS, MAESTRO_DESCRIPTION, create_every_maestro};
use app::models::{
    Agent, AgentChannelParticipant, AgentCli, AgentColor, AgentEyes, AgentShape, AuditAction, AuditEvent, AuditSubject,
    AutonomyLevel, Channel, ChannelVisibility, ConversationKind, Kit, Workspace,
};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;
use support::world::{runs_of, world};

async fn maestros() -> laravel::Result<Vec<Agent>> {
    Agent::query()
        .filter(Agent::is_maestro.eq(true))
        .order_by(Agent::id)
        .get()
        .await
}

async fn channels_of(agent: &Agent) -> laravel::Result<Vec<i64>> {
    let mut ids: Vec<i64> = AgentChannelParticipant::query()
        .filter(AgentChannelParticipant::agent_id.eq(agent.id))
        .get()
        .await?
        .into_iter()
        .map(|row| row.channel_id)
        .collect();
    ids.sort_unstable();

    Ok(ids)
}

async fn created_events_of(agent: &Agent) -> laravel::Result<Vec<AuditEvent>> {
    AuditEvent::query()
        .filter(
            AuditEvent::subject_type.eq(AuditSubject::Agent)
                & AuditEvent::subject_id.eq(agent.id)
                & AuditEvent::action.eq(AuditAction::Created),
        )
        .get()
        .await
}

/// A `Workspace` from before the `Maestro`: a public and a private `Channel`, a `Thread` and a `DirectMessage`.
async fn old_workspace() -> laravel::Result<(Workspace, Vec<i64>, Vec<i64>)> {
    let workspace = Workspace::factory().create().await?;
    let public = Channel::factory().for_(Channel::workspace, &workspace).create().await?;
    let private = Channel::factory()
        .for_(Channel::workspace, &workspace)
        .private()
        .create()
        .await?;
    let thread = create!(Channel {
        workspace_id: workspace.id,
        name: "thread",
        visibility: ChannelVisibility::Public,
        kind: ConversationKind::Thread,
        root_channel_id: public.id,
    })
    .await?;
    let direct = create!(Channel {
        workspace_id: workspace.id,
        name: "a:1:2",
        visibility: ChannelVisibility::Private,
        kind: ConversationKind::Direct,
    })
    .await?;
    let mut inside = vec![public.id, private.id];
    inside.sort_unstable();

    Ok((workspace, inside, vec![thread.id, direct.id]))
}

#[laravel::test]
async fn the_migration_gives_every_workspace_a_maestro_in_all_its_channels(_app: Application) -> laravel::Result<()> {
    let (first, first_channels, first_outside) = old_workspace().await?;
    let (second, second_channels, _) = old_workspace().await?;

    db::transaction(async |tx| create_every_maestro(tx).await).await?;

    let maestros = maestros().await?;
    assert_eq!(
        maestros.iter().map(|maestro| maestro.workspace_id).collect::<Vec<_>>(),
        [first.id, second.id]
    );
    let maestro = &maestros[0];
    assert_eq!(
        (
            maestro.name.as_str(),
            maestro.description.as_deref(),
            maestro.instructions.as_deref(),
            maestro.instructions_revision,
            maestro.device_grant_id,
            maestro.root.as_str(),
            maestro.cli,
            maestro.autonomy,
            maestro.kit_shape,
        ),
        (
            "maestro",
            Some(MAESTRO_DESCRIPTION),
            Some(DEFAULT_INSTRUCTIONS),
            1,
            None,
            "",
            AgentCli::Claude,
            AutonomyLevel::Supervised,
            AgentShape::Maestro,
        )
    );
    assert_eq!(channels_of(maestro).await?, first_channels);
    assert!(first_outside.iter().all(|id| !first_channels.contains(id)));
    assert_eq!(channels_of(&maestros[1]).await?, second_channels);
    let events = created_events_of(maestro).await?;
    assert_eq!(events.len(), 1);
    assert_eq!((events[0].user_id, events[0].user_name.as_str()), (None, HOST_CLI));
    let after = events[0].after.as_ref().expect("the created fields").0.clone();
    assert_eq!(after["name"], "maestro");
    assert!(after.get("kit").is_none(), "the Maestro has no kit to show");

    Ok(())
}

#[laravel::test]
async fn the_migration_run_twice_leaves_the_same_state(_app: Application) -> laravel::Result<()> {
    let (_, channels, _) = old_workspace().await?;
    db::transaction(async |tx| create_every_maestro(tx).await).await?;

    db::transaction(async |tx| create_every_maestro(tx).await).await?;

    let maestros = maestros().await?;
    assert_eq!(maestros.len(), 1);
    assert_eq!(channels_of(&maestros[0]).await?, channels);
    assert_eq!(created_events_of(&maestros[0]).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn an_archived_agent_named_maestro_fails_the_migration_and_nothing_is_written(
    _app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    old_workspace().await?;
    let (second, _, _) = old_workspace().await?;
    let mut taken = Agent::factory()
        .for_(Agent::workspace, &second)
        .for_(Agent::device_grant, &world.grant)
        .state(|agent, _| agent.name("maestro"))
        .create()
        .await?;
    update!(taken {
        archived_at: Some(laravel::now().timestamp()),
    })
    .await?;
    let before = maestros().await?.len();

    let failed = db::transaction(async |tx| create_every_maestro(tx).await).await;

    let error = failed.expect_err("an Agent named maestro stops the migration");
    assert_eq!(
        error.to_string(),
        format!(
            "The workspace {} (id {}) already has an Agent named maestro (id {}). Rename that Agent, then run the migration again.",
            second.name, second.id, taken.id
        )
    );
    assert_eq!(maestros().await?.len(), before, "only the Maestro of the World");

    Ok(())
}

#[laravel::test]
async fn nobody_creates_another_agent_named_maestro_or_with_its_kit(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let mut device = world.device.clone();
    update!(device {
        state: app::models::DeviceState::Online,
        inventory: Some(laravel::db::Json(regents_protocol::inventory::Inventory {
            claude: regents_protocol::inventory::CliInventory {
                installed: true,
                version: Some("2.0.1".to_owned()),
                logged_in: true,
            },
            ..Default::default()
        })),
    })
    .await?;
    let input = |name: &str, kit: Kit| NewAgent {
        name: name.to_owned(),
        description: None,
        instructions: None,
        device_grant_id: world.grant.id,
        root: "/r".to_owned(),
        cli: AgentCli::Claude,
        model: None,
        kit,
        invite_default: false,
        autonomy: None,
    };
    let free = Kit {
        shape: AgentShape::Square,
        color: AgentColor::Lime,
        eyes: AgentEyes::Moon,
    };

    let named = create_agent(&world.owner, &world.member, input("Maestro", free)).await;
    let kitted = create_agent(
        &world.owner,
        &world.member,
        input(
            "nora",
            Kit {
                shape: AgentShape::Maestro,
                color: AgentColor::Lime,
                eyes: AgentEyes::Moon,
            },
        ),
    )
    .await;
    let screen = app
        .post(format!("/workspaces/{}/agents", world.workspace.id))
        .acting_as(&world.owner)
        .json(json!({
            "name": "maestro",
            "device_grant_id": world.grant.id,
            "root": "/r",
            "model": "",
            "kit": free,
            "invite_default": false,
        }))
        .await;

    assert!(matches!(named, Err(AgentError::NameTaken)));
    assert!(matches!(kitted, Err(AgentError::KitTaken)));
    screen.assert_invalid_messages(&[("name", "Já existe um Agent com este nome.")]);
    assert_eq!(maestros().await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn a_new_channel_public_or_private_has_the_maestro_even_without_a_device(
    _app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let maestro = world.maestro().await?;
    assert!(!maestro.is_bound());

    let public = create_channel(&world.member, "lancamento", ChannelVisibility::Public)
        .await
        .expect("a new channel");
    let private = create_channel(&world.member, "rh", ChannelVisibility::Private)
        .await
        .expect("a new channel");

    let channels = channels_of(&maestro).await?;
    assert_eq!(channels, [world.general.id, public.id, private.id]);

    Ok(())
}

#[laravel::test]
async fn a_mention_of_the_maestro_without_a_device_starts_no_run_and_says_why(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let maestro = world.maestro().await?;

    world
        .say(&app, &world.general, "@maestro crie um canal")
        .await
        .assert_status(201);

    assert!(runs_of(&maestro).await?.is_empty());
    let notices: Vec<String> = app::models::Message::query()
        .filter(
            app::models::Message::channel_id.eq(world.general.id)
                & app::models::Message::member_id.is_null()
                & app::models::Message::agent_id.is_null(),
        )
        .get()
        .await?
        .into_iter()
        .map(|message| message.body)
        .collect();
    assert_eq!(notices, ["Um Owner ou Admin precisa ligar o maestro a um Device."]);

    Ok(())
}

/// Scenario 26: archiving the `Maestro` or taking it out of a `Channel` is refused with a notice, and an edit keeps its
/// name, description and kit.
#[laravel::test]
async fn nobody_archives_removes_or_renames_the_maestro(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let maestro = world.bind_maestro().await?;
    let page = format!("/workspaces/{}/agents/{}", world.workspace.id, maestro.id);
    let conversation = world.channel_url(&world.general);

    let archived = app
        .post(format!("{page}/archive"))
        .acting_as(&world.owner)
        .json(json!({}))
        .await;
    archived.assert_redirect_to(&page);
    app.get(&page)
        .acting_as(&world.owner)
        .with_cookies_from(&archived)
        .await
        .assert_inertia()
        .flash("error", "O maestro não pode ser arquivado.")
        .equals("agent.is_maestro", true)
        .equals("agent.archived", false);
    assert!(Agent::find_or_fail(maestro.id).await?.archived_at.is_none());

    let removed = app
        .delete(format!("{conversation}/agents/{}", maestro.id))
        .acting_as(&world.owner)
        .await;
    removed.assert_redirect_to(&conversation);
    app.get(&conversation)
        .acting_as(&world.owner)
        .with_cookies_from(&removed)
        .await
        .assert_inertia()
        .flash("error", "O maestro não sai dos Channels.")
        .equals("conversation.agents.0.name", "maestro")
        .equals("conversation.agents.0.is_maestro", true);
    assert_eq!(channels_of(&maestro).await?, vec![world.general.id]);

    let kit = Kit {
        shape: AgentShape::Wide,
        color: AgentColor::Mint,
        eyes: AgentEyes::Moon,
    };
    app.put(&page)
        .acting_as(&world.owner)
        .json(json!({
            "name": "chefe",
            "description": "Outro papel.",
            "root": "/r",
            "model": "",
            "kit": kit,
            "autonomy": "supervised",
        }))
        .await
        .assert_redirect();
    let edited = Agent::find_or_fail(maestro.id).await?;
    assert_eq!(edited.name, "maestro");
    assert_eq!(edited.description.as_deref(), Some(MAESTRO_DESCRIPTION));
    assert_eq!(edited.kit(), maestro.kit());
    assert_eq!(
        edited.root, "/r",
        "the rest of the edit follows the rule of every Agent"
    );

    Ok(())
}

#[laravel::test]
async fn a_refusal_of_the_maestro_reads_in_english_for_an_english_member(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let maestro = world.maestro().await?;
    let mut owner = world.owner.clone();
    update!(owner {
        locale: app::models::Locale::En
    })
    .await?;
    let page = format!("/workspaces/{}/agents/{}", world.workspace.id, maestro.id);

    let archived = app
        .post(format!("{page}/archive"))
        .acting_as(&owner)
        .json(json!({}))
        .await;
    app.get(&page)
        .acting_as(&owner)
        .with_cookies_from(&archived)
        .await
        .assert_inertia()
        .flash("error", "The maestro cannot be archived.");

    Ok(())
}
