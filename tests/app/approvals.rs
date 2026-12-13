use crate::support;

use app::actions::channels::join_channel;
use app::actions::device_channel::Presence;
use app::actions::device_grants::update_grant;
use app::actions::direct_messages::{DirectTarget, open_direct_message};
use app::actions::members::remove_member;
use app::actions::runs::stop;
use app::events::{AgentUpdated, ApprovalUpdated, RunUpdated};
use app::models::{
    AgentActivity, ApprovalKind, ApprovalRequest, ApprovalScope, ApprovalState, Channel, ConversationKind, Device,
    DeviceGrant, Member, MemberRole, Run, User,
};
use laravel::model::update;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::{db, event};
use regents_protocol::channel::{DaemonMessage, Decision, Hello, PendingApproval, ServerMessage};
use regents_protocol::run::{ApprovalAction, ApprovalAsk, RunEvent};
use serde_json::Value;
use support::fake_daemon::FakeDaemon;
use support::world::{World, world};

/// A `Run` of `revisor` (root `/r`) that the daemon already started, in `general` or in another `Channel`.
struct Live {
    world: World,
    daemon: FakeDaemon,
    run: Run,
    channel: Channel,
    next: i64,
}

async fn live(app: &Application) -> laravel::Result<Live> {
    let world = world().await?;
    let channel = world.general.clone();
    let talker = world.owner.clone();

    started_in(app, world, channel, talker).await
}

/// The `Run` starts in `channel`, where `talker` mentions the `Agent`.
async fn started_in(app: &Application, world: World, channel: Channel, talker: User) -> laravel::Result<Live> {
    let agent = world.agent_outside("revisor", "/r").await?;
    world.enroll(&channel, &agent).await?;
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");
    world
        .say_as(app, &talker, &channel, "@revisor oi", laravel::str::uuid())
        .await
        .assert_status(201);
    let Some(ServerMessage::RunStart { run_id, .. }) = daemon.recv().await else {
        panic!("expected run.start");
    };
    let run = Run::find_or_fail(run_id).await?;

    Ok(Live {
        world,
        daemon,
        run,
        channel,
        next: 1,
    })
}

/// The `Run` starts in the `DirectMessage` of `talker` with the `Agent`, which has no `Channel`.
async fn started_direct(app: &Application, world: World, talker: &Member, user: &User) -> laravel::Result<Live> {
    let agent = world.agent_outside("revisor", "/r").await?;
    let channel = open_direct_message(talker, DirectTarget::Agent(agent)).await?;
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");
    world
        .say_as(app, user, &channel, "oi", laravel::str::uuid())
        .await
        .assert_status(201);
    let Some(ServerMessage::RunStart { run_id, .. }) = daemon.recv().await else {
        panic!("expected run.start");
    };
    let run = Run::find_or_fail(run_id).await?;

    Ok(Live {
        world,
        daemon,
        run,
        channel,
        next: 1,
    })
}

/// A member of the `Workspace` who participates in `channel`.
async fn participant(world: &World, channel: &Channel, role: MemberRole) -> laravel::Result<User> {
    let member = Member::factory()
        .for_(Member::workspace, &world.workspace)
        .state(move |member, _| member.role(role))
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, &member, channel).await).await?;

    User::find_or_fail(member.user_id).await
}

fn command(key: &str, session_rules: &[&str]) -> RunEvent {
    RunEvent::ApprovalRequested(ApprovalAsk {
        key: key.to_owned(),
        part: Some(0),
        action: ApprovalAction::Command {
            command: "npm test".to_owned(),
        },
        reason: Some("roda os testes".to_owned()),
        session_rules: session_rules.iter().map(|rule| (*rule).to_owned()).collect(),
    })
}

impl Live {
    /// Sends the event with the next sequence and waits for its `ack`.
    async fn send(&mut self, event: RunEvent) {
        let sequence = self.next;
        self.next += 1;
        self.daemon
            .send(DaemonMessage::Event {
                run_id: self.run.id,
                sequence,
                event,
            })
            .await;
        assert_eq!(
            self.daemon.recv().await,
            Some(ServerMessage::Ack {
                run_id: self.run.id,
                sequence
            })
        );
    }

    async fn ask(&mut self, key: &str, session_rules: &[&str]) -> laravel::Result<ApprovalRequest> {
        self.send(command(key, session_rules)).await;

        request(self.run.id, key).await
    }
}

async fn decide(app: &Application, live: &Live, user: &User, approval: &ApprovalRequest, body: Value) -> TestResponse {
    app.post(format!(
        "/workspaces/{}/approvals/{}/decision",
        live.world.workspace.id, approval.id
    ))
    .acting_as(user)
    .json(body)
    .await
}

async fn request(run_id: i64, key: &str) -> laravel::Result<ApprovalRequest> {
    ApprovalRequest::query()
        .filter(ApprovalRequest::run_id.eq(run_id) & ApprovalRequest::key.eq(key))
        .first_or_fail()
        .await
}

async fn reload(approval: &ApprovalRequest) -> laravel::Result<ApprovalRequest> {
    ApprovalRequest::find_or_fail(approval.id).await
}

async fn unlock(world: &World) -> laravel::Result<()> {
    let mut grant = DeviceGrant::find_or_fail(world.grant.id).await?;
    update!(grant {
        approvals_locked: false
    })
    .await?;

    Ok(())
}

fn decided(run: &Run, key: &str, decision: Decision, message: Option<&str>) -> ServerMessage {
    ServerMessage::ApprovalDecided {
        run_id: run.id,
        key: key.to_owned(),
        decision,
        message: message.map(str::to_owned),
    }
}

#[laravel::test]
async fn an_approval_request_opens_once_with_a_30_minute_deadline(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let events = event::fake();

    let approval = live.ask("call-1", &["Bash(npm test:*)"]).await?;
    live.send(command("call-1", &["Bash(npm test:*)"])).await;

    assert_eq!(ApprovalRequest::query().count().await?, 1);
    assert_eq!(approval.state, ApprovalState::Pending);
    assert_eq!(approval.kind, ApprovalKind::Command);
    assert_eq!(
        approval.action.0,
        ApprovalAction::Command {
            command: "npm test".to_owned()
        }
    );
    assert_eq!(approval.cli_reason.as_deref(), Some("roda os testes"));
    assert_eq!(approval.session_rules.0, vec!["Bash(npm test:*)".to_owned()]);
    assert_eq!(approval.part_index, Some(0));
    assert_eq!(approval.message_id, live.run.message_id);
    assert_eq!(
        (approval.device_name.as_str(), approval.root.as_str()),
        ("mac-da-ana", "/r")
    );
    let minutes = (approval.expires_at.as_second() - laravel::now().timestamp().as_second()) / 60;
    assert!(
        (29..=30).contains(&minutes),
        "the deadline is 30 minutes away, got {minutes}"
    );
    events.assert_dispatched_where::<ApprovalUpdated>(|event| {
        event
            .groups
            .iter()
            .any(|(_, payload)| payload.id == approval.id && payload.can_decide)
    });

    Ok(())
}

#[laravel::test]
async fn a_request_of_a_stopping_run_is_born_cancelled_and_the_daemon_hears_nothing(
    app: Application,
) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let mut run = Run::find_or_fail(live.run.id).await?;
    update!(run { stopping: true }).await?;

    let approval = live.ask("call-1", &[]).await?;

    assert_eq!(approval.state, ApprovalState::Cancelled);
    assert!(live.daemon.recv().await.is_none());

    Ok(())
}

#[laravel::test]
async fn approving_once_records_who_decided_and_tells_the_daemon(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let approval = live.ask("call-1", &[]).await?;
    let events = event::fake();

    decide(
        &app,
        &live,
        &live.world.owner,
        &approval,
        json!({ "decision": "approve_once" }),
    )
    .await
    .assert_status(200)
    .assert_json_path("approval.state", "approved")
    .assert_json_path("approval.scope", "once")
    .assert_json_path("approval.decided_by", "Ana");

    let saved = reload(&approval).await?;
    assert_eq!(
        (saved.state, saved.scope),
        (ApprovalState::Approved, Some(ApprovalScope::Once))
    );
    assert_eq!(saved.decided_by_member_id, Some(live.world.member.id));
    assert_eq!(saved.decided_by_name.as_deref(), Some("Ana"));
    assert!(saved.decided_at.is_some());
    assert_eq!(
        live.daemon.recv().await,
        Some(decided(&live.run, "call-1", Decision::ApproveOnce, None))
    );
    events.assert_dispatched_where::<ApprovalUpdated>(|event| {
        event
            .groups
            .iter()
            .any(|(_, payload)| payload.id == approval.id && payload.state == ApprovalState::Approved)
    });

    Ok(())
}

#[laravel::test]
async fn approving_the_run_needs_a_session_scope(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let without = live.ask("call-1", &[]).await?;
    let with = live.ask("call-2", &["Bash(npm test:*)"]).await?;
    let body = json!({ "decision": "approve_run" });

    decide(&app, &live, &live.world.owner, &without, body.clone())
        .await
        .assert_status(422);
    assert_eq!(reload(&without).await?.state, ApprovalState::Pending);
    decide(&app, &live, &live.world.owner, &with, body)
        .await
        .assert_status(200)
        .assert_json_path("approval.scope", "run");

    assert_eq!(reload(&with).await?.scope, Some(ApprovalScope::Run));
    assert_eq!(
        live.daemon.recv().await,
        Some(decided(&live.run, "call-2", Decision::ApproveRun, None))
    );

    Ok(())
}

#[laravel::test]
async fn rejecting_sends_the_reason_to_the_daemon(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let with = live.ask("call-1", &[]).await?;
    let without = live.ask("call-2", &[]).await?;

    decide(
        &app,
        &live,
        &live.world.owner,
        &with,
        json!({ "decision": "reject", "reason": "perigoso" }),
    )
    .await
    .assert_status(200)
    .assert_json_path("approval.state", "rejected")
    .assert_json_path("approval.rejection_reason", "perigoso");
    decide(
        &app,
        &live,
        &live.world.owner,
        &without,
        json!({ "decision": "reject" }),
    )
    .await
    .assert_status(200);

    assert_eq!(
        live.daemon.recv().await,
        Some(decided(
            &live.run,
            "call-1",
            Decision::Reject,
            Some("Rejected by Ana: perigoso")
        ))
    );
    assert_eq!(
        live.daemon.recv().await,
        Some(decided(&live.run, "call-2", Decision::Reject, Some("Rejected by Ana")))
    );

    Ok(())
}

#[laravel::test]
async fn a_malformed_decision_is_refused_and_changes_nothing(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let approval = live.ask("call-1", &["Bash(npm test:*)"]).await?;
    let long = "x".repeat(1001);

    for body in [
        json!({ "decision": "reject", "reason": long }),
        json!({ "decision": "approve_once", "reason": "motivo" }),
        json!({ "decision": "approve_all" }),
    ] {
        decide(&app, &live, &live.world.owner, &approval, body)
            .await
            .assert_status(422)
            .assert_json_path_where("error", |error: String| !error.is_empty());
    }
    decide(
        &app,
        &live,
        &live.world.owner,
        &approval,
        json!({ "decision": "reject", "reason": "x".repeat(1000) }),
    )
    .await
    .assert_status(200);

    Ok(())
}

#[laravel::test]
async fn a_second_decision_gets_the_recorded_request_with_a_409(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let approval = live.ask("call-1", &[]).await?;

    decide(
        &app,
        &live,
        &live.world.owner,
        &approval,
        json!({ "decision": "approve_once" }),
    )
    .await
    .assert_status(200);
    decide(
        &app,
        &live,
        &live.world.owner,
        &approval,
        json!({ "decision": "reject" }),
    )
    .await
    .assert_status(409)
    .assert_json_path("approval.state", "approved");

    assert_eq!(
        live.daemon.recv().await,
        Some(decided(&live.run, "call-1", Decision::ApproveOnce, None))
    );
    assert!(live.daemon.recv().await.is_none(), "the daemon hears one decision");

    Ok(())
}

#[laravel::test]
async fn deciding_after_the_deadline_expires_the_request_and_rejects_it_in_the_daemon(
    app: Application,
) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let approval = live.ask("call-1", &[]).await?;
    app.travel(31.minutes());

    decide(
        &app,
        &live,
        &live.world.owner,
        &approval,
        json!({ "decision": "approve_once" }),
    )
    .await
    .assert_status(409)
    .assert_json_path("approval.state", "expired");

    let saved = reload(&approval).await?;
    assert_eq!(saved.state, ApprovalState::Expired);
    assert!(saved.decided_at.is_some());
    assert_eq!(saved.decided_by_member_id, None);
    assert_eq!(
        live.daemon.recv().await,
        Some(decided(
            &live.run,
            "call-1",
            Decision::Reject,
            Some("expired without an answer")
        ))
    );

    Ok(())
}

#[laravel::test]
async fn with_the_lock_on_only_the_device_owner_decides(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let general = world.general.clone();
    let inside = participant(&world, &general, MemberRole::Member).await?;
    let outside = participant(&world, &world.channel().await?, MemberRole::Admin).await?;
    let talker = world.owner.clone();
    let mut live = started_in(&app, world, general, talker).await?;
    let approval = live.ask("call-1", &[]).await?;
    let body = json!({ "decision": "approve_once" });

    decide(&app, &live, &inside, &approval, body.clone())
        .await
        .assert_status(403);
    decide(&app, &live, &outside, &approval, body.clone())
        .await
        .assert_status(404);
    assert_eq!(reload(&approval).await?.state, ApprovalState::Pending);
    decide(&app, &live, &live.world.owner, &approval, body)
        .await
        .assert_status(200);

    Ok(())
}

#[laravel::test]
async fn without_the_lock_a_participant_decides_and_an_outsider_does_not(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    unlock(&world).await?;
    let general = world.general.clone();
    let inside = participant(&world, &general, MemberRole::Member).await?;
    let (_, outside) = world.other_members().await?;
    let talker = world.owner.clone();
    let mut live = started_in(&app, world, general, talker).await?;
    let approval = live.ask("call-1", &[]).await?;
    let body = json!({ "decision": "approve_once" });

    decide(&app, &live, &outside, &approval, body.clone())
        .await
        .assert_status(404);
    decide(&app, &live, &inside, &approval, body).await.assert_status(200);

    let saved = reload(&approval).await?;
    assert_eq!(
        saved.decided_by_member_id,
        Member::query()
            .filter(Member::user_id.eq(inside.id))
            .first_or_fail()
            .await
            .map(|member| Some(member.id))?
    );

    Ok(())
}

#[laravel::test]
async fn the_device_owner_outside_the_channel_decides_and_does_not_see_a_private_channel(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let private = Channel::factory()
        .private()
        .for_(Channel::workspace, &world.workspace)
        .create()
        .await?;
    let inside = participant(&world, &private, MemberRole::Member).await?;
    let mut live = started_in(&app, world, private.clone(), inside.clone()).await?;
    let events = event::fake();

    let approval = live.ask("call-1", &[]).await?;

    events.assert_dispatched_where::<ApprovalUpdated>(|event| {
        let owner = event.groups.iter().find(|(users, _)| users == &[live.world.owner.id]);
        let others = event.groups.iter().find(|(users, _)| users == &[inside.id]);
        owner.is_some_and(|(_, payload)| {
            payload.channel.is_none()
                && payload.can_decide
                && payload.owner_name == "Ana"
                && payload.conversation_label == "Channel privado"
        }) && others.is_some_and(|(_, payload)| {
            payload.channel.as_ref().is_some_and(|channel| channel.id == private.id) && !payload.can_decide
        })
    });
    decide(
        &app,
        &live,
        &live.world.owner,
        &approval,
        json!({ "decision": "approve_once" }),
    )
    .await
    .assert_status(200);

    Ok(())
}

#[laravel::test]
async fn the_device_owner_outside_a_public_channel_sees_its_name(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let public = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .create()
        .await?;
    let inside = participant(&world, &public, MemberRole::Member).await?;
    let mut live = started_in(&app, world, public.clone(), inside).await?;
    let events = event::fake();

    live.ask("call-1", &[]).await?;

    events.assert_dispatched_where::<ApprovalUpdated>(|event| {
        event.groups.iter().any(|(users, payload)| {
            users == &[live.world.owner.id] && payload.channel.as_ref().is_some_and(|channel| channel.id == public.id)
        })
    });

    Ok(())
}

#[laravel::test]
async fn a_request_of_another_workspace_is_a_404(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let approval = live.ask("call-1", &[]).await?;
    let stranger = world().await?;

    app.post(format!(
        "/workspaces/{}/approvals/{}/decision",
        stranger.workspace.id, approval.id
    ))
    .acting_as(&stranger.owner)
    .json(json!({ "decision": "approve_once" }))
    .await
    .assert_status(404);
    assert_eq!(reload(&approval).await?.state, ApprovalState::Pending);

    Ok(())
}

#[laravel::test]
async fn the_conversation_props_and_the_older_pages_carry_the_requests(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let approval = live.ask("call-1", &[]).await?;
    let channel_url = live.world.channel_url(&live.channel);

    app.get(&channel_url)
        .acting_as(&live.world.owner)
        .await
        .assert_inertia()
        .equals("conversation.messages.0.approvals", Value::Null)
        .equals("conversation.messages.1.approvals.0.id", approval.id)
        .equals("conversation.messages.1.approvals.0.state", "pending")
        .equals("conversation.messages.1.approvals.0.can_decide", true)
        .equals("conversation.messages.1.approvals.0.agent.name", "revisor");
    app.get(format!("{channel_url}/messages"))
        .acting_as(&live.world.owner)
        .await
        .assert_status(200)
        .assert_json_path("messages.1.approvals.0.id", approval.id)
        .assert_json_path("messages.1.approvals.0.channel.id", live.channel.id);

    Ok(())
}

fn hello_claiming(run: &Run, key: &str) -> DaemonMessage {
    match FakeDaemon::default_hello() {
        DaemonMessage::Hello(hello) => DaemonMessage::Hello(Hello {
            approvals: vec![PendingApproval {
                run_id: run.id,
                key: key.to_owned(),
            }],
            ..hello
        }),
        other => unreachable!("{other:?}"),
    }
}

#[laravel::test]
async fn the_expiry_task_expires_a_due_request_once_and_rejects_it_in_the_daemon(
    app: Application,
) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let approval = live.ask("call-1", &[]).await?;
    app.travel(31.minutes());
    let events = event::fake();

    app.tick("approval-expiry").await?;
    app.tick("approval-expiry").await?;

    let saved = reload(&approval).await?;
    assert_eq!(saved.state, ApprovalState::Expired);
    assert!(saved.decided_at.is_some());
    assert_eq!(saved.decided_by_member_id, None);
    assert_eq!(
        live.daemon.recv().await,
        Some(decided(
            &live.run,
            "call-1",
            Decision::Reject,
            Some("expired without an answer")
        ))
    );
    assert!(live.daemon.recv().await.is_none());
    events.assert_dispatched_times::<ApprovalUpdated>(1);
    events.assert_dispatched_where::<ApprovalUpdated>(|event| {
        event
            .groups
            .iter()
            .any(|(_, payload)| payload.id == approval.id && payload.state == ApprovalState::Expired)
    });

    Ok(())
}

#[laravel::test]
async fn the_expiry_task_leaves_a_request_within_its_deadline(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let approval = live.ask("call-1", &[]).await?;
    app.travel(29.minutes());

    app.tick("approval-expiry").await?;

    assert_eq!(reload(&approval).await?.state, ApprovalState::Pending);
    assert!(live.daemon.recv().await.is_none());

    Ok(())
}

#[laravel::test]
async fn a_hello_gets_again_the_decision_that_was_lost_in_a_drop(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let approval = live.ask("call-1", &[]).await?;
    decide(
        &app,
        &live,
        &live.world.owner,
        &approval,
        json!({ "decision": "approve_once" }),
    )
    .await
    .assert_status(200);
    live.daemon.disconnect();
    assert!(live.daemon.closed().await);

    let mut second = FakeDaemon::connect(&live.world.device, Presence::default());
    second.send(hello_claiming(&live.run, "call-1")).await;

    assert!(matches!(second.recv().await, Some(ServerMessage::Welcome { .. })));
    assert_eq!(
        second.recv().await,
        Some(decided(&live.run, "call-1", Decision::ApproveOnce, None))
    );

    Ok(())
}

#[laravel::test]
async fn a_hello_gets_nothing_for_a_cancelled_unknown_or_foreign_request(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let mut approval = live.ask("call-1", &[]).await?;
    update!(approval {
        state: ApprovalState::Cancelled
    })
    .await?;
    live.daemon.disconnect();
    assert!(live.daemon.closed().await);

    let mut second = FakeDaemon::connect(&live.world.device, Presence::default());
    second.send(hello_claiming(&live.run, "call-1")).await;
    assert!(matches!(second.recv().await, Some(ServerMessage::Welcome { .. })));
    assert!(second.recv().await.is_none());

    let mut third = FakeDaemon::connect(&live.world.device, Presence::default());
    third.send(hello_claiming(&live.run, "never-asked")).await;
    assert!(matches!(third.recv().await, Some(ServerMessage::Welcome { .. })));
    assert!(third.recv().await.is_none());

    let mut approved = reload(&approval).await?;
    update!(approved {
        state: ApprovalState::Approved
    })
    .await?;
    let other = Device::factory()
        .for_(Device::user, &live.world.owner)
        .state(|device, _| device.name("outro-mac"))
        .create()
        .await?;
    let mut foreign = FakeDaemon::connect(&other, Presence::default());
    foreign.send(hello_claiming(&live.run, "call-1")).await;
    assert!(matches!(foreign.recv().await, Some(ServerMessage::Welcome { .. })));
    assert!(foreign.recv().await.is_none());

    Ok(())
}

fn awaiting(events: &event::EventFake, agent_id: i64, activity: AgentActivity, user_id: i64) {
    events.assert_dispatched_where::<AgentUpdated>(|event| {
        event.agent_id == agent_id && event.activity == activity && event.recipient_user_ids.contains(&user_id)
    });
}

fn pending_of_run(events: &event::EventFake, run_id: i64, pending: i64) {
    events.assert_dispatched_where::<RunUpdated>(|event| {
        event.payload.id == run_id && event.payload.pending_approvals == pending
    });
}

#[laravel::test]
async fn a_pending_request_makes_the_agent_await_approval_until_it_is_decided(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let (_, outside) = live.world.other_members().await?;
    let agent_id = live.run.agent_id;
    let events = event::fake();

    let approval = live.ask("call-1", &[]).await?;

    awaiting(&events, agent_id, AgentActivity::AwaitingApproval, outside.id);
    pending_of_run(&events, live.run.id, 1);
    let events = event::fake();
    decide(
        &app,
        &live,
        &live.world.owner,
        &approval,
        json!({ "decision": "approve_once" }),
    )
    .await
    .assert_status(200);
    awaiting(&events, agent_id, AgentActivity::Running, outside.id);
    pending_of_run(&events, live.run.id, 0);

    Ok(())
}

#[laravel::test]
async fn expiring_a_request_puts_the_agent_back_to_running(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    live.ask("call-1", &[]).await?;
    app.travel(31.minutes());
    let events = event::fake();

    app.tick("approval-expiry").await?;

    awaiting(&events, live.run.agent_id, AgentActivity::Running, live.world.owner.id);
    pending_of_run(&events, live.run.id, 0);

    Ok(())
}

#[laravel::test]
async fn stopping_the_run_cancels_the_request_and_puts_the_agent_back_to_running(
    app: Application,
) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    live.ask("call-1", &[]).await?;
    let events = event::fake();

    stop(&live.run).await?;

    awaiting(&events, live.run.agent_id, AgentActivity::Running, live.world.owner.id);
    pending_of_run(&events, live.run.id, 0);

    Ok(())
}

#[laravel::test]
async fn the_shell_lists_only_the_requests_the_member_can_decide(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let general = world.general.clone();
    let inside = participant(&world, &general, MemberRole::Member).await?;
    let talker = world.owner.clone();
    let mut live = started_in(&app, world, general, talker).await?;
    let approval = live.ask("call-1", &[]).await?;
    let url = live.world.channel_url(&live.channel);

    app.get(&url)
        .acting_as(&live.world.owner)
        .await
        .assert_inertia()
        .has_count("shell.attention", 1)
        .equals("shell.attention.0.id", approval.id)
        .equals("shell.attention.0.can_decide", true)
        .equals("shell.attention.0.agent.name", "revisor");
    app.get(&url)
        .acting_as(&inside)
        .await
        .assert_inertia()
        .has_count("shell.attention", 0);
    unlock(&live.world).await?;
    app.get(&url)
        .acting_as(&inside)
        .await
        .assert_inertia()
        .has_count("shell.attention", 1)
        .equals("shell.attention.0.id", approval.id);

    Ok(())
}

#[laravel::test]
async fn the_shell_of_the_owner_outside_a_private_channel_lists_the_request_without_the_channel(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let private = Channel::factory()
        .private()
        .for_(Channel::workspace, &world.workspace)
        .create()
        .await?;
    let inside = participant(&world, &private, MemberRole::Member).await?;
    let general_url = world.channel_url(&world.general);
    let mut live = started_in(&app, world, private, inside).await?;
    let approval = live.ask("call-1", &[]).await?;

    app.get(&general_url)
        .acting_as(&live.world.owner)
        .await
        .assert_inertia()
        .has_count("shell.attention", 1)
        .equals("shell.attention.0.id", approval.id)
        .equals("shell.attention.0.channel", Value::Null);

    Ok(())
}

#[laravel::test]
async fn the_shell_lists_the_requests_in_order_of_deadline(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let first = live.ask("call-1", &[]).await?;
    app.travel(5.minutes());
    let second = live.ask("call-2", &[]).await?;
    let mut sooner = reload(&second).await?;
    update!(sooner {
        expires_at: first.expires_at - 1.minutes()
    })
    .await?;

    app.get(live.world.channel_url(&live.channel))
        .acting_as(&live.world.owner)
        .await
        .assert_inertia()
        .equals("shell.attention.0.id", second.id)
        .equals("shell.attention.1.id", first.id);

    Ok(())
}

#[laravel::test]
async fn unlocking_the_approvals_lets_a_participant_decide_at_once(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let general = world.general.clone();
    let inside = participant(&world, &general, MemberRole::Member).await?;
    let talker = world.owner.clone();
    let mut live = started_in(&app, world, general, talker).await?;
    let approval = live.ask("call-1", &[]).await?;
    let grant = DeviceGrant::find_or_fail(live.world.grant.id).await?;
    let events = event::fake();

    update_grant(&live.world.owner, &grant, grant.autonomy_cap, true, None).await?;
    events.assert_dispatched_times::<ApprovalUpdated>(0);
    update_grant(&live.world.owner, &grant, grant.autonomy_cap, false, None).await?;

    events.assert_dispatched_times::<ApprovalUpdated>(1);
    events.assert_dispatched_where::<ApprovalUpdated>(|event| {
        event
            .groups
            .iter()
            .any(|(users, payload)| users.contains(&inside.id) && payload.id == approval.id && payload.can_decide)
    });
    decide(&app, &live, &inside, &approval, json!({ "decision": "approve_once" }))
        .await
        .assert_status(200);

    Ok(())
}

/// A `Member` of the `Workspace` outside every `Channel`, with their user.
async fn bystander(world: &World, role: MemberRole) -> laravel::Result<(User, Member)> {
    let member = Member::factory()
        .for_(Member::workspace, &world.workspace)
        .state(move |member, _| member.role(role))
        .create()
        .await?;

    Ok((User::find_or_fail(member.user_id).await?, member))
}

#[laravel::test]
async fn removing_the_member_cancels_the_request_and_stops_the_run_of_a_direct_message(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = bystander(&world, MemberRole::Member).await?;
    let mut live = started_direct(&app, world, &bia, &bia_user).await?;
    let approval = live.ask("call-1", &[]).await?;

    remove_member(&live.world.owner, &bia)
        .await
        .expect("the member is removed");

    assert_eq!(
        Run::find_or_fail(live.run.id).await?.status,
        app::models::RunStatus::Stopped
    );
    assert_eq!(reload(&approval).await?.state, ApprovalState::Cancelled);
    assert_eq!(
        live.daemon.recv().await,
        Some(ServerMessage::RunStop { run_id: live.run.id })
    );

    Ok(())
}

#[laravel::test]
async fn without_the_lock_only_the_member_of_the_direct_message_decides_and_the_label_follows_the_viewer(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    unlock(&world).await?;
    let (bia_user, bia) = bystander(&world, MemberRole::Member).await?;
    let (other, _) = bystander(&world, MemberRole::Admin).await?;
    let mut live = started_direct(&app, world, &bia, &bia_user).await?;
    let events = event::fake();

    let approval = live.ask("call-1", &[]).await?;

    events.assert_dispatched_where::<ApprovalUpdated>(|event| {
        let owner = event.groups.iter().find(|(users, _)| users == &[live.world.owner.id]);
        let talker = event.groups.iter().find(|(users, _)| users == &[bia_user.id]);
        owner.is_some_and(|(_, payload)| {
            payload.channel.is_none()
                && payload.can_decide
                && payload.conversation_label == "DirectMessage"
                && payload.conversation_kind == ConversationKind::Direct
        }) && talker.is_some_and(|(_, payload)| {
            payload
                .channel
                .as_ref()
                .is_some_and(|channel| channel.id == live.channel.id)
                && payload.can_decide
                && payload.conversation_label == "DirectMessage com @revisor"
        })
    });
    let body = json!({ "decision": "approve_once" });
    decide(&app, &live, &other, &approval, body.clone())
        .await
        .assert_status(404);
    decide(&app, &live, &bia_user, &approval, body).await.assert_status(200);
    assert_eq!(reload(&approval).await?.state, ApprovalState::Approved);

    Ok(())
}

#[laravel::test]
async fn the_shell_lists_the_request_of_a_direct_message_the_member_can_decide(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    unlock(&world).await?;
    let (bia_user, bia) = bystander(&world, MemberRole::Member).await?;
    let home = world.channel_url(&world.general);
    let mut live = started_direct(&app, world, &bia, &bia_user).await?;
    let approval = live.ask("call-1", &[]).await?;

    app.get(&home)
        .acting_as(&bia_user)
        .await
        .assert_inertia()
        .has_count("shell.attention", 1)
        .equals("shell.attention.0.id", approval.id)
        .equals("shell.attention.0.can_decide", true)
        .equals("shell.attention.0.conversation_label", "DirectMessage com @revisor");
    app.get(&home)
        .acting_as(&live.world.owner)
        .await
        .assert_inertia()
        .equals("shell.attention.0.channel", Value::Null)
        .equals("shell.attention.0.conversation_label", "DirectMessage");

    Ok(())
}

#[laravel::test]
async fn the_shell_carries_the_direct_message_of_each_agent_even_without_a_message(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent_outside("revisor", "/r").await?;
    let home = world.channel_url(&world.general);

    app.get(&home)
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("shell.agents.0.direct_message_id", Value::Null);
    let direct = open_direct_message(&world.member, DirectTarget::Agent(agent)).await?;

    app.get(&home)
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("shell.agents.0.direct_message_id", direct.id)
        .has_count("shell.direct_messages", 0);

    Ok(())
}
