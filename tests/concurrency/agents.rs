use std::time::Duration;

use app::actions::agent_instructions::{InstructionsError, write};
use app::actions::agents::{AgentError, NewAgent, create_agent};
use app::models::{
    Agent, AgentCli, AgentColor, AgentEyes, AgentShape, Device, DeviceGrant, Kit, Member, User, Workspace,
};
use laravel::db::Json;
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::{db, event};
use regents_protocol::inventory::{CliInventory, Inventory};

/// No `refresh_database`: each test runs in one transaction there, and the two writers need their own pool
/// connections. This uses the migrated database of `DATABASE_URL`.
fn shared_database() -> Application {
    app::configure().for_testing(env!("CARGO_MANIFEST_DIR")).create()
}

struct Rows {
    workspace: Workspace,
    owner: User,
    member: Member,
    device: Device,
    grant: DeviceGrant,
}

async fn rows() -> laravel::Result<Rows> {
    let workspace = Workspace::factory().create().await?;
    let owner = User::factory().create().await?;
    let member = Member::factory()
        .owner()
        .for_(Member::workspace, &workspace)
        .for_(Member::user, &owner)
        .create()
        .await?;
    let mut device = Device::factory()
        .for_(Device::user, &owner)
        .online()
        .with_roots(&["/a"])
        .create()
        .await?;
    update!(device {
        inventory: Json(Inventory {
            mcp_servers: vec![],
            claude: CliInventory {
                installed: true,
                version: None,
                logged_in: true,
            },
            ..Default::default()
        }),
    })
    .await?;
    let grant = DeviceGrant::factory()
        .for_(DeviceGrant::device, &device)
        .for_(DeviceGrant::workspace, &workspace)
        .with_folders(&["/a/b"])
        .create()
        .await?;

    Ok(Rows {
        workspace,
        owner,
        member,
        device,
        grant,
    })
}

/// A spawned task turns a failed assertion into an error, so the rows are deleted before it panics again.
async fn checked_then_deleted(
    checked: Result<laravel::Result<()>, tokio::task::JoinError>,
    rows: Rows,
) -> laravel::Result<()> {
    rows.workspace.delete().await?;
    rows.device.delete().await?;
    rows.owner.delete().await?;

    checked.unwrap_or_else(|failure| std::panic::resume_unwind(failure.into_panic()))
}

fn attempt(grant: &DeviceGrant, name: &str, eyes: AgentEyes) -> NewAgent {
    NewAgent {
        name: name.to_owned(),
        description: None,
        instructions: None,
        device_grant_id: grant.id,
        root: "/a/b".to_owned(),
        cli: AgentCli::Claude,
        model: None,
        kit: Kit {
            shape: AgentShape::Square,
            color: AgentColor::Pink,
            eyes,
        },
        invite_default: false,
        autonomy: None,
    }
}

async fn agents_in(workspace_id: i64) -> laravel::Result<u64> {
    Agent::query()
        .filter(Agent::workspace_id.eq(workspace_id))
        .count()
        .await
}

#[laravel::test(app = shared_database)]
async fn two_creations_with_the_same_name_or_kit_leave_one_agent_each(_app: Application) -> laravel::Result<()> {
    let _events = event::fake();
    let rows = rows().await?;
    let (member, grant, owner, workspace_id) = (
        rows.member.clone(),
        rows.grant.clone(),
        rows.owner.clone(),
        rows.workspace.id,
    );

    let checked = laravel::task::spawn(async move {
        let racing = |name: &'static str, eyes: AgentEyes| {
            let (member, grant, owner) = (member.clone(), grant.clone(), owner.clone());
            laravel::task::spawn(async move { create_agent(&owner, &member, attempt(&grant, name, eyes)).await })
        };
        let same_name = [racing("revisor", AgentEyes::Grain), racing("revisor", AgentEyes::Bean)];
        let same_kit = [racing("um", AgentEyes::Moon), racing("dois", AgentEyes::Moon)];

        let mut outcomes = Vec::new();
        for task in same_name.into_iter().chain(same_kit) {
            outcomes.push(task.await?);
        }
        let created = outcomes.iter().filter(|outcome| outcome.is_ok()).count();
        let taken = outcomes
            .iter()
            .filter(|outcome| matches!(outcome, Err(AgentError::NameTaken | AgentError::KitTaken)))
            .count();
        assert_eq!((created, taken), (2, 2), "{outcomes:?}");
        assert_eq!(agents_in(workspace_id).await?, 2);

        laravel::Result::Ok(())
    })
    .await;

    checked_then_deleted(checked, rows).await
}

#[laravel::test(app = shared_database)]
async fn a_creation_waits_for_a_revocation_in_flight_and_then_sees_the_grant_revoked(
    _app: Application,
) -> laravel::Result<()> {
    let _events = event::fake();
    let rows = rows().await?;
    let owner = rows.owner.clone();
    let (member, grant, device_id, workspace_id) = (
        rows.member.clone(),
        rows.grant.clone(),
        rows.device.id,
        rows.workspace.id,
    );

    let checked = laravel::task::spawn(async move {
        let mut revocation = db::begin().await?;
        db::query!(revocation, "SELECT id FROM devices WHERE id = {device_id} FOR UPDATE")
            .select()
            .await?;
        let (grant_id, now) = (grant.id, laravel::now());
        db::query!(
            revocation,
            "UPDATE device_grants SET revoked_at = {now} WHERE id = {grant_id}"
        )
        .update()
        .await?;

        let mut creation = laravel::task::spawn(async move {
            create_agent(&owner, &member, attempt(&grant, "revisor", AgentEyes::Grain)).await
        });
        let early = tokio::time::timeout(Duration::from_millis(300), &mut creation).await;
        assert!(
            early.is_err(),
            "create_agent should wait for the Device lock: {early:?}"
        );

        revocation.commit().await?;
        let created = creation.await?;
        assert!(matches!(created, Err(AgentError::GrantUnavailable)), "{created:?}");
        assert_eq!(agents_in(workspace_id).await?, 0);

        laravel::Result::Ok(())
    })
    .await;

    checked_then_deleted(checked, rows).await
}

#[laravel::test(app = shared_database)]
async fn two_writes_of_the_instructions_on_the_same_base_keep_the_first_and_refuse_the_second(
    _app: Application,
) -> laravel::Result<()> {
    let rows = rows().await?;
    let agent = Agent::factory()
        .for_(Agent::workspace, &rows.workspace)
        .for_(Agent::device_grant, &rows.grant)
        .create()
        .await?;
    let owner = rows.owner.clone();

    let checked = laravel::task::spawn(async move {
        let agent_id = agent.id;
        // Holds the row, so both writes are in flight before either one reads the revision.
        let mut holder = db::begin().await?;
        db::query!(holder, "SELECT id FROM agents WHERE id = {agent_id} FOR UPDATE")
            .select()
            .await?;
        let writing = |text: &'static str| {
            let (owner, agent) = (owner.clone(), agent.clone());
            laravel::task::spawn(async move { write(&owner, &agent, text, 0).await })
        };
        let mut first = writing("A primeira.");
        let early = tokio::time::timeout(Duration::from_millis(300), &mut first).await;
        assert!(early.is_err(), "write should wait for the Agent lock: {early:?}");
        let second = writing("A segunda.");
        tokio::time::sleep(Duration::from_millis(300)).await;
        holder.commit().await?;

        let outcomes = [first.await??, second.await??];
        let kept = Agent::find_or_fail(agent_id).await?;
        assert_eq!(kept.instructions_revision, 1);
        let kept = kept.instructions;
        match &outcomes {
            [Ok(1), Err(InstructionsError::Conflict { text, revision: 1 })]
            | [Err(InstructionsError::Conflict { text, revision: 1 }), Ok(1)] => assert_eq!(text, &kept),
            other => panic!("one write should win and the other conflict: {other:?}"),
        }
        let winner = if outcomes[0].is_ok() {
            "A primeira."
        } else {
            "A segunda."
        };
        assert_eq!(kept.as_deref(), Some(winner));

        laravel::Result::Ok(())
    })
    .await;

    checked_then_deleted(checked, rows).await
}
