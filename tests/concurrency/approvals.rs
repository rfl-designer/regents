use crate::support;

use app::actions::approvals::{DecideError, Decision, decide};
use app::actions::device_channel::Presence;
use app::actions::messages::{PublishTarget, publish_message};
use app::models::{ApprovalRequest, ApprovalState, Member, Workspace};
use laravel::event;
use laravel::testing::prelude::*;
use regents_protocol::channel::{DaemonMessage, ServerMessage};
use regents_protocol::run::{ApprovalAction, ApprovalAsk, RunEvent};
use support::fake_daemon::FakeDaemon;
use support::world::world;

/// No `refresh_database`: each test runs in one transaction there, and the concurrent calls need
/// their own pool connections. This uses the migrated database of `DATABASE_URL`.
fn shared_database() -> Application {
    app::configure().for_testing(env!("CARGO_MANIFEST_DIR")).create()
}

#[laravel::test(app = shared_database)]
async fn two_decisions_at_once_record_one_and_refuse_the_other(_app: Application) -> laravel::Result<()> {
    let _events = event::fake();
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await;
    publish_message(
        &world.member,
        PublishTarget::Conversation(&world.general),
        "@revisor oi",
        laravel::str::uuid(),
    )
    .await?;
    let Some(ServerMessage::RunStart { run_id, .. }) = daemon.recv().await else {
        panic!("expected run.start");
    };
    daemon
        .send(DaemonMessage::Event {
            run_id,
            sequence: 1,
            event: RunEvent::ApprovalRequested(ApprovalAsk {
                key: "call-1".to_owned(),
                part: None,
                action: ApprovalAction::Command {
                    command: "ls".to_owned(),
                },
                reason: None,
                session_rules: vec![],
            }),
        })
        .await;
    assert!(matches!(daemon.recv().await, Some(ServerMessage::Ack { .. })));
    let approval = ApprovalRequest::query()
        .filter(ApprovalRequest::run_id.eq(run_id))
        .first_or_fail()
        .await?;

    let (member, approval_id) = (world.member.clone(), approval.id);
    let checked = laravel::task::spawn(async move {
        let (warm_a, warm_b) = tokio::join!(ApprovalRequest::query().count(), ApprovalRequest::query().count());
        warm_a?;
        warm_b?;
        let (first, second) = tokio::join!(
            decide(approval_id, &member, "Ana", Decision::ApproveOnce),
            decide(approval_id, &member, "Ana", Decision::Reject(None)),
        );

        let (won, lost) = match (first, second) {
            (Ok(won), Err(lost)) | (Err(lost), Ok(won)) => (won, lost),
            other => panic!("exactly one decision must win, got {other:?}"),
        };
        let DecideError::Closed(recorded) = lost else {
            panic!("the loser must get the recorded request");
        };
        assert_eq!((recorded.id, recorded.state), (won.id, won.state));
        assert_ne!(recorded.state, ApprovalState::Pending);
        assert!(matches!(
            daemon.recv().await,
            Some(ServerMessage::ApprovalDecided { .. })
        ));
        assert!(daemon.recv().await.is_none(), "the daemon hears one decision");

        laravel::Result::Ok(())
    })
    .await;

    Member::query()
        .filter(Member::workspace_id.eq(world.workspace.id))
        .delete()
        .await?;
    Workspace::find_or_fail(world.workspace.id).await?.delete().await?;
    world.owner.delete().await?;

    checked.unwrap_or_else(|failure| std::panic::resume_unwind(failure.into_panic()))
}
