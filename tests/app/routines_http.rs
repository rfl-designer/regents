use crate::support;

use app::actions::channel_agents::remove_agent;
use app::actions::channels::{join_channel, leave_channel};
use app::actions::direct_messages::{DirectTarget, open_direct_message};
use app::actions::members::remove_member;
use app::actions::routines::fire_due;
use app::models::{
    Agent, BudgetWindow, Channel, FiringOutcome, Member, MemberRole, Message, Routine, RoutineFiring, Run, RunStatus,
    User,
};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::json;
use support::world::{World, world};

const TOO_FREQUENT: &str = "O intervalo mínimo entre duas execuções é 15 minutos.";
const OPEN: &str = "Esta Routine já tem uma execução pendente ou em andamento.";

/// A `Member` of the `Workspace` with `role`, who participates in `general` like everyone the `World` adds.
async fn member_as(world: &World, role: MemberRole) -> laravel::Result<(User, Member)> {
    let user = User::factory().create().await?;
    let member = Member::factory()
        .for_(Member::workspace, &world.workspace)
        .for_(Member::user, &user)
        .state(move |member, _| member.role(role))
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, &member, &world.general).await).await?;

    Ok((user, member))
}

fn base(world: &World) -> String {
    format!("/workspaces/{}/routines", world.workspace.id)
}

fn url(world: &World, routine: &Routine) -> String {
    format!("{}/{}", base(world), routine.id)
}

fn form(agent: &Agent, channel: &Channel) -> serde_json::Value {
    json!({
        "name": "Resumo da manhã",
        "instruction": "Resuma o dia anterior.",
        "agent_id": agent.id,
        "channel_id": channel.id,
        "cron": "0 9 * * *",
    })
}

async fn routines() -> laravel::Result<Vec<Routine>> {
    Routine::query().order_by(Routine::id).get().await
}

async fn reload(routine: &Routine) -> laravel::Result<Routine> {
    Routine::find_or_fail(routine.id).await
}

async fn firings_of(routine: &Routine) -> laravel::Result<Vec<RoutineFiring>> {
    RoutineFiring::query()
        .filter(RoutineFiring::routine_id.eq(routine.id))
        .order_by(RoutineFiring::id)
        .get()
        .await
}

/// A `Routine` of `member` in `general` with the `Agent` `nora`, paused or not.
async fn routine_by(world: &World, member: &Member) -> laravel::Result<Routine> {
    let agent = match Agent::query().filter(Agent::name.eq("nora")).first().await? {
        Some(agent) => agent,
        None => world.agent("nora", "/r").await?,
    };
    let mut routine = world.routine(&agent, "Resuma o dia anterior.").await?;
    update!(routine {
        creator_member_id: member.id,
        next_at: laravel::now().timestamp() + 3.hours(),
    })
    .await?;

    // PostgreSQL keeps microseconds; the Linux clock gives nanoseconds.
    reload(&routine).await
}

async fn private_channel(world: &World, members: &[&Member]) -> laravel::Result<Channel> {
    let channel = Channel::factory()
        .private()
        .for_(Channel::workspace, &world.workspace)
        .create()
        .await?;
    for member in members {
        db::transaction(async |tx| join_channel(tx, member, &channel).await).await?;
    }

    Ok(channel)
}

#[laravel::test]
async fn a_member_who_sees_the_channel_and_the_agent_there_creates_a_routine(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let (user, member) = member_as(&world, MemberRole::Member).await?;

    let response = app
        .post(base(&world))
        .acting_as(&user)
        .json(form(&agent, &world.general))
        .await;

    let stored = routines().await?;
    assert_eq!(stored.len(), 1);
    let routine = &stored[0];
    assert_eq!(
        (
            routine.name.as_str(),
            routine.instruction.as_str(),
            routine.agent_id,
            routine.channel_id,
            routine.cron.as_str(),
            routine.creator_member_id,
            routine.paused_at,
        ),
        (
            "Resumo da manhã",
            "Resuma o dia anterior.",
            agent.id,
            world.general.id,
            "0 9 * * *",
            member.id,
            None
        )
    );
    assert!(routine.next_at > laravel::now().timestamp());
    response.assert_redirect_to(url(&world, routine));

    Ok(())
}

#[laravel::test]
async fn a_guest_goes_to_the_login(app: Application) -> laravel::Result<()> {
    let world = world().await?;

    app.get(base(&world)).await.assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn an_agent_that_is_not_in_the_channel_cannot_be_the_target(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let outside = world.agent_outside("bia", "/r").await?;

    app.post(base(&world))
        .acting_as(&world.owner)
        .json(form(&outside, &world.general))
        .await
        .assert_status(403);

    assert!(routines().await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_private_channel_the_member_is_not_in_is_a_404_and_stores_nothing(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let secret = private_channel(&world, &[&world.member]).await?;
    world.enroll(&secret, &agent).await?;
    let (user, _) = member_as(&world, MemberRole::Admin).await?;

    app.post(base(&world))
        .acting_as(&user)
        .json(form(&agent, &secret))
        .await
        .assert_status(404);

    assert!(routines().await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn an_agent_or_channel_of_another_workspace_is_refused(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let other = support::world::world().await?;
    let foreign_agent = other.agent("zed", "/r").await?;
    let agent = world.agent("nora", "/r").await?;

    app.post(base(&world))
        .acting_as(&world.owner)
        .json(form(&foreign_agent, &world.general))
        .await
        .assert_invalid_messages(&[("agent_id", "Escolha um Agent deste Workspace.")]);
    app.post(base(&world))
        .acting_as(&world.owner)
        .json(form(&agent, &other.general))
        .await
        .assert_status(404);

    assert!(routines().await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_direct_message_with_the_agent_hosts_a_routine_only_its_member_sees(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let direct = open_direct_message(&world.member, DirectTarget::Agent(agent.clone())).await?;
    let (admin, _) = member_as(&world, MemberRole::Admin).await?;

    app.post(base(&world))
        .acting_as(&world.owner)
        .json(form(&agent, &direct))
        .await
        .assert_status(302);
    let routine = routines().await?.remove(0);
    assert_eq!(routine.channel_id, direct.id);

    app.get(base(&world))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("routines", 1)
        .equals("routines.0.destination.kind", "direct");
    app.get(base(&world))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("routines", 0)
        .equals("shell.routine_count", 0);
    app.get(url(&world, &routine))
        .acting_as(&admin)
        .await
        .assert_status(404);
    for response in [
        app.put(url(&world, &routine))
            .acting_as(&admin)
            .json(form(&agent, &direct))
            .await,
        app.post(format!("{}/pause", url(&world, &routine)))
            .acting_as(&admin)
            .await,
        app.delete(url(&world, &routine)).acting_as(&admin).await,
        app.post(format!("{}/firings", url(&world, &routine)))
            .acting_as(&admin)
            .await,
    ] {
        response.assert_status(404);
    }
    assert_eq!(reload(&routine).await?.paused_at, None);

    Ok(())
}

#[laravel::test]
async fn a_direct_message_between_people_has_no_agent_to_run_the_routine(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let (_, friend) = member_as(&world, MemberRole::Member).await?;
    let direct = open_direct_message(&world.member, DirectTarget::Member(friend)).await?;

    app.post(base(&world))
        .acting_as(&world.owner)
        .json(form(&agent, &direct))
        .await
        .assert_status(403);

    assert!(routines().await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_cron_under_15_minutes_a_bad_cron_a_long_name_and_a_long_instruction_are_refused(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let post = async |change: serde_json::Value| {
        let mut body = form(&agent, &world.general);
        body.as_object_mut()
            .expect("an object")
            .extend(change.as_object().expect("an object").clone());

        app.post(base(&world)).acting_as(&world.owner).json(body).await
    };

    post(json!({ "cron": "*/5 * * * *" }))
        .await
        .assert_invalid_messages(&[("cron", TOO_FREQUENT)]);
    post(json!({ "cron": "0 9 * *" })).await.assert_invalid_messages(&[(
        "cron",
        "A agenda precisa de 5 campos de cron válidos (minuto hora dia mês dia-da-semana).",
    )]);
    post(json!({ "cron": format!("0 9 * * 1{}", ",1".repeat(50)) }))
        .await
        .assert_invalid_messages(&[("cron", "O cron vai até 100 caracteres.")]);
    post(json!({ "name": "n".repeat(81) })).await.assert_invalid(&["name"]);
    post(json!({ "name": "" })).await.assert_invalid(&["name"]);
    post(json!({ "instruction": "i".repeat(8 * 1024 + 1) }))
        .await
        .assert_invalid(&["instruction"]);
    post(json!({ "instruction": "" }))
        .await
        .assert_invalid(&["instruction"]);
    assert!(routines().await?.is_empty());

    post(json!({ "name": "n".repeat(80), "instruction": "i".repeat(8 * 1024), "cron": "*/15 * * * *" }))
        .await
        .assert_status(302);
    assert_eq!(routines().await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn the_creator_the_owner_and_an_admin_edit_a_routine_and_another_member_gets_403(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (creator, creator_member) = member_as(&world, MemberRole::Member).await?;
    let (admin, _) = member_as(&world, MemberRole::Admin).await?;
    let (other, _) = member_as(&world, MemberRole::Member).await?;
    let routine = routine_by(&world, &creator_member).await?;
    let agent = Agent::find_or_fail(routine.agent_id).await?;
    let edit = |name: &str, cron: &str| {
        let mut body = form(&agent, &world.general);
        body["name"] = json!(name);
        body["cron"] = json!(cron);
        body
    };

    app.put(url(&world, &routine))
        .acting_as(&other)
        .json(edit("Invasor", "0 9 * * *"))
        .await
        .assert_status(403);
    assert_eq!(reload(&routine).await?.name, "Resumo da manhã");

    for (user, name) in [
        (&creator, "Do criador"),
        (&admin, "Do admin"),
        (&world.owner, "Do dono"),
    ] {
        app.put(url(&world, &routine))
            .acting_as(user)
            .json(edit(name, "30 8 * * 1-5"))
            .await
            .assert_redirect_to(url(&world, &routine));
        let edited = reload(&routine).await?;
        assert_eq!((edited.name.as_str(), edited.cron.as_str()), (name, "30 8 * * 1-5"));
    }

    Ok(())
}

#[laravel::test]
async fn editing_the_cron_moves_the_next_hour_and_a_cron_under_15_minutes_changes_nothing(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let routine = routine_by(&world, &world.member).await?;
    let agent = Agent::find_or_fail(routine.agent_id).await?;
    let before = routine.next_at;

    let mut body = form(&agent, &world.general);
    body["cron"] = json!("*/10 * * * *");
    app.put(url(&world, &routine))
        .acting_as(&world.owner)
        .json(body)
        .await
        .assert_invalid_messages(&[("cron", TOO_FREQUENT)]);
    assert_eq!(reload(&routine).await?.next_at, before);
    assert_eq!(reload(&routine).await?.cron, "0 9 * * *");

    let mut body = form(&agent, &world.general);
    body["cron"] = json!("0 * * * *");
    app.put(url(&world, &routine))
        .acting_as(&world.owner)
        .json(body)
        .await
        .assert_status(302);
    let edited = reload(&routine).await?;
    let now = laravel::now().timestamp();
    assert!(edited.next_at > now && edited.next_at <= now + 1.hours());

    Ok(())
}

#[laravel::test]
async fn pause_and_resume_work_for_the_creator_and_the_owner_and_are_refused_to_another_member(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (creator, creator_member) = member_as(&world, MemberRole::Member).await?;
    let (other, _) = member_as(&world, MemberRole::Member).await?;
    let routine = routine_by(&world, &creator_member).await?;
    let pause = format!("{}/pause", url(&world, &routine));

    app.post(&pause).acting_as(&other).await.assert_status(403);
    assert_eq!(reload(&routine).await?.paused_at, None);

    app.post(&pause).acting_as(&creator).await.assert_status(302);
    let paused = reload(&routine).await?;
    assert!(paused.paused_at.is_some());
    assert!(
        paused
            .pause_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("Pausada"))
    );

    app.delete(&pause).acting_as(&other).await.assert_status(403);
    assert!(reload(&routine).await?.paused_at.is_some());

    app.delete(&pause).acting_as(&world.owner).await.assert_status(302);
    let resumed = reload(&routine).await?;
    assert_eq!((resumed.paused_at, resumed.pause_reason), (None, None));

    Ok(())
}

#[laravel::test]
async fn pausing_twice_keeps_the_first_pause_and_resuming_an_active_routine_changes_nothing(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let routine = routine_by(&world, &world.member).await?;
    let pause = format!("{}/pause", url(&world, &routine));
    let next = routine.next_at;

    app.delete(&pause).acting_as(&world.owner).await.assert_status(302);
    assert_eq!(reload(&routine).await?.next_at, next);

    app.post(&pause).acting_as(&world.owner).await.assert_status(302);
    let first = reload(&routine).await?;
    app.post(&pause).acting_as(&world.owner).await.assert_status(302);
    let second = reload(&routine).await?;
    assert_eq!(
        (first.paused_at, first.pause_reason),
        (second.paused_at, second.pause_reason)
    );

    Ok(())
}

#[laravel::test]
async fn resuming_moves_the_next_hour_to_the_future_and_the_lost_hours_never_fire(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let mut routine = routine_by(&world, &world.member).await?;
    update!(routine {
        paused_at: laravel::now().timestamp() - 5.hours(),
        pause_reason: "Pausada por Ana.",
        next_at: laravel::now().timestamp() - 4.hours(),
    })
    .await?;
    fire_due().await?;
    assert!(firings_of(&routine).await?.is_empty());

    app.delete(format!("{}/pause", url(&world, &routine)))
        .acting_as(&world.owner)
        .await
        .assert_status(302);

    let resumed = reload(&routine).await?;
    let now = laravel::now().timestamp();
    assert!(resumed.next_at > now, "the next hour is in the future");
    fire_due().await?;
    assert!(
        firings_of(&routine).await?.is_empty(),
        "no Firing for the hours lost while paused"
    );

    Ok(())
}

#[laravel::test]
async fn deleting_a_routine_is_for_the_creator_the_owner_and_the_admin_and_keeps_its_runs(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (creator, creator_member) = member_as(&world, MemberRole::Member).await?;
    let (other, _) = member_as(&world, MemberRole::Member).await?;
    let routine = routine_by(&world, &creator_member).await?;
    let manual = format!("{}/firings", url(&world, &routine));
    app.post(&manual).acting_as(&world.owner).await.assert_status(302);
    let firing = firings_of(&routine).await?.remove(0);
    let run = Run::find_or_fail(firing.run_id.expect("a Run")).await?;
    let root = Message::query()
        .filter(Message::routine_id.eq(routine.id))
        .first_or_fail()
        .await?;

    app.delete(url(&world, &routine))
        .acting_as(&other)
        .await
        .assert_status(403);
    assert_eq!(routines().await?.len(), 1);

    app.delete(url(&world, &routine))
        .acting_as(&creator)
        .await
        .assert_redirect_to(base(&world));

    assert!(routines().await?.is_empty());
    assert!(firings_of(&routine).await?.is_empty());
    let run = Run::find_or_fail(run.id).await?;
    assert_eq!(
        run.routine_id, None,
        "the tokens of the Run keep counting in the Budget"
    );
    assert_eq!(run.status, RunStatus::Stopped, "an open Run of a deleted Routine stops");
    let root = Message::find_or_fail(root.id).await?;
    assert_eq!(
        (root.routine_id, root.routine_name),
        (None, Some(routine.name.clone())),
        "the root still reads \"Routine apagada · <name>\""
    );

    Ok(())
}

#[laravel::test]
async fn run_now_creates_a_manual_firing_and_is_refused_while_another_is_open(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (other, _) = member_as(&world, MemberRole::Member).await?;
    let routine = routine_by(&world, &world.member).await?;
    let manual = format!("{}/firings", url(&world, &routine));

    app.post(&manual).acting_as(&other).await.assert_status(403);
    assert!(firings_of(&routine).await?.is_empty());

    app.post(&manual).acting_as(&world.owner).await.assert_status(302);
    let firings = firings_of(&routine).await?;
    assert_eq!(firings.len(), 1);
    assert_eq!((firings[0].manual, firings[0].outcome), (true, None));
    assert!(firings[0].run_id.is_some());
    assert_eq!(reload(&routine).await?.next_at, routine.next_at, "the schedule stays");

    app.post(&manual)
        .acting_as(&world.owner)
        .await
        .assert_invalid_messages(&[("routine", OPEN)]);
    assert_eq!(firings_of(&routine).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn run_now_on_a_paused_routine_is_refused(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let routine = routine_by(&world, &world.member).await?;
    app.post(format!("{}/pause", url(&world, &routine)))
        .acting_as(&world.owner)
        .await
        .assert_status(302);

    app.post(format!("{}/firings", url(&world, &routine)))
        .acting_as(&world.owner)
        .await
        .assert_invalid_messages(&[("routine", "Retome a Routine antes de executá-la agora.")]);

    assert!(firings_of(&routine).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn taking_the_agent_out_of_the_channel_pauses_its_routines_with_the_reason(
    _app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let routine = routine_by(&world, &world.member).await?;
    let elsewhere = world.channel().await?;
    let kept = {
        let agent = world.agent_outside("bia", "/r").await?;
        world.enroll(&world.general, &agent).await?;
        let mut kept = world.routine(&agent, "Outra.").await?;
        update!(kept {
            next_at: laravel::now().timestamp() + 1.hours()
        })
        .await?;
        kept
    };
    let agent = Agent::find_or_fail(routine.agent_id).await?;
    world.enroll(&elsewhere, &agent).await?;

    remove_agent(&elsewhere, &agent)
        .await
        .expect("an Agent that is not the Maestro leaves");
    assert_eq!(
        reload(&routine).await?.paused_at,
        None,
        "another channel does not touch it"
    );

    remove_agent(&world.general, &agent)
        .await
        .expect("an Agent that is not the Maestro leaves");

    let paused = reload(&routine).await?;
    assert!(paused.paused_at.is_some());
    assert_eq!(paused.pause_reason.as_deref(), Some("O Agent saiu do canal."));
    assert_eq!(reload(&kept).await?.paused_at, None);

    Ok(())
}

#[laravel::test]
async fn a_routine_whose_agent_left_the_channel_does_not_resume_and_never_fires(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let routine = routine_by(&world, &world.member).await?;
    let agent = Agent::find_or_fail(routine.agent_id).await?;
    remove_agent(&world.general, &agent)
        .await
        .expect("an Agent that is not the Maestro leaves");

    app.delete(format!("{}/pause", url(&world, &routine)))
        .acting_as(&world.owner)
        .await
        .assert_invalid_messages(&[("routine", "O Agent saiu do canal.")]);
    assert!(reload(&routine).await?.paused_at.is_some());

    // A Routine unpaused behind the actions' back is paused by the tick, and Run now refuses it.
    let mut active = reload(&routine).await?;
    update!(active {
        paused_at: None::<laravel::time::Timestamp>,
        next_at: laravel::now().timestamp() - 1.minutes(),
    })
    .await?;
    fire_due().await?;
    assert_eq!(
        reload(&routine).await?.pause_reason.as_deref(),
        Some("O Agent saiu do canal.")
    );
    let mut active = reload(&routine).await?;
    update!(active {
        paused_at: None::<laravel::time::Timestamp>
    })
    .await?;
    app.post(format!("{}/firings", url(&world, &routine)))
        .acting_as(&world.owner)
        .await
        .assert_invalid_messages(&[("routine", "O Agent saiu do canal.")]);
    assert!(firings_of(&routine).await?.is_empty());
    assert_eq!(Run::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn the_creator_leaving_a_private_channel_pauses_the_routine_and_leaving_a_public_one_does_not(
    _app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (_, creator) = member_as(&world, MemberRole::Member).await?;
    let agent = world.agent("nora", "/r").await?;
    let secret = private_channel(&world, &[&world.member, &creator]).await?;
    world.enroll(&secret, &agent).await?;
    let mut private = routine_by(&world, &creator).await?;
    update!(private { channel_id: secret.id }).await?;
    let public = routine_by(&world, &creator).await?;

    leave_channel(&creator, &world.general).await?;
    assert_eq!(reload(&public).await?.paused_at, None, "a public channel stays visible");
    assert_eq!(reload(&private).await?.paused_at, None);

    leave_channel(&creator, &secret).await?;
    let paused = reload(&private).await?;
    assert!(paused.paused_at.is_some());
    assert_eq!(
        paused.pause_reason.as_deref(),
        Some("O criador perdeu o acesso ao destino.")
    );
    assert_eq!(reload(&public).await?.paused_at, None);

    Ok(())
}

#[laravel::test]
async fn the_creator_leaving_the_workspace_pauses_every_routine_of_theirs(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (_, creator) = member_as(&world, MemberRole::Member).await?;
    let theirs = routine_by(&world, &creator).await?;
    let ours = routine_by(&world, &world.member).await?;

    remove_member(&world.owner, &creator)
        .await
        .expect("the member is removed");

    let paused = reload(&theirs).await?;
    assert!(paused.paused_at.is_some());
    assert_eq!(paused.pause_reason.as_deref(), Some("O criador deixou o Workspace."));
    assert_eq!(reload(&ours).await?.paused_at, None);

    Ok(())
}

#[laravel::test]
async fn deleting_the_channel_or_the_agent_deletes_the_routine(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let channel = world.channel().await?;
    world.enroll(&channel, &agent).await?;
    let mut in_channel = world.routine(&agent, "Um.").await?;
    update!(in_channel { channel_id: channel.id }).await?;
    let doomed = world.agent("bia", "/r").await?;
    let of_agent = world.routine(&doomed, "Dois.").await?;
    let kept = world.routine(&agent, "Três.").await?;

    Channel::query().filter(Channel::id.eq(channel.id)).delete().await?;
    Agent::query().filter(Agent::id.eq(doomed.id)).delete().await?;

    let left: Vec<i64> = routines().await?.into_iter().map(|routine| routine.id).collect();
    assert_eq!(left, vec![kept.id]);
    assert!(Routine::find(in_channel.id).await?.is_none() && Routine::find(of_agent.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn the_list_has_the_words_the_next_hour_the_last_status_and_who_can_edit(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (other, _) = member_as(&world, MemberRole::Member).await?;
    let (admin, _) = member_as(&world, MemberRole::Admin).await?;
    let routine = routine_by(&world, &world.member).await?;
    let mut second = routine_by(&world, &world.member).await?;
    update!(second {
        cron: "0 9 * * 1-5",
        paused_at: laravel::now().timestamp(),
        pause_reason: "O Agent saiu do canal.",
    })
    .await?;
    create!(RoutineFiring {
        routine_id: routine.id,
        scheduled_at: laravel::now().timestamp() - 1.hours(),
        outcome: FiringOutcome::Dropped,
        reason: "O Budget do Agent ou do Device está esgotado.",
    })
    .await?;

    app.get(base(&world))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .component("routines/Index")
        .equals("timezone", "America/Sao_Paulo")
        .has_count("routines", 2)
        .equals("routines.0.id", routine.id)
        .equals("routines.0.name", "Resumo da manhã")
        .equals("routines.0.agent.name", "nora")
        .equals("routines.0.destination.label", format!("#{}", world.general.name))
        .equals("routines.0.destination.kind", "channel")
        .equals("routines.0.cron", "0 9 * * *")
        .equals("routines.0.schedule", "Todo dia às 09:00")
        .equals("routines.0.paused", false)
        .equals("routines.0.last_status", "dropped")
        .equals("routines.0.can_edit", true)
        .equals("routines.1.schedule", "Dias úteis às 09:00")
        .equals("routines.1.paused", true)
        .equals("routines.1.pause_reason", "O Agent saiu do canal.")
        .equals("routines.1.next_at", json!(null))
        .equals("shell.routine_count", 1);
    app.get(base(&world))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("routines.0.can_edit", true);
    app.get(base(&world))
        .acting_as(&other)
        .await
        .assert_inertia()
        .has_count("routines", 2)
        .equals("routines.0.can_edit", false);

    Ok(())
}

#[laravel::test]
async fn the_list_offers_the_agents_and_destinations_the_viewer_may_use(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let maestro = world.maestro().await?;
    let agent = world.agent("nora", "/r").await?;
    let outside = world.agent_outside("bia", "/r").await?;
    let secret = private_channel(&world, &[&world.member]).await?;
    world.enroll(&secret, &outside).await?;
    let (other, _) = member_as(&world, MemberRole::Member).await?;

    app.get(base(&world))
        .acting_as(&other)
        .await
        .assert_inertia()
        .has_count("agents", 2)
        .equals("agents.0.name", "maestro")
        .equals("agents.1.name", "nora")
        .equals("agents.1.autonomy", "edits_allowed")
        .has_count("destinations", 1)
        .equals("destinations.0.id", world.general.id)
        .equals("destinations.0.agent_ids", json!([maestro.id, agent.id]));
    app.get(base(&world))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("destinations", 2);

    Ok(())
}

#[laravel::test]
async fn the_detail_pages_the_firings_by_50_and_says_why_run_now_is_off(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let routine = routine_by(&world, &world.member).await?;
    for minute in 0..120_i64 {
        create!(RoutineFiring {
            routine_id: routine.id,
            scheduled_at: laravel::now().timestamp() - minute.minutes() - 24.hours(),
            outcome: FiringOutcome::Skipped,
            reason: "Outra execução desta Routine ainda estava pendente ou em andamento.",
        })
        .await?;
    }

    let page = |number: u32| format!("{}?page={number}", url(&world, &routine));
    app.get(page(1))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .component("routines/Show")
        .equals("routine.instruction", "Resuma o dia anterior.")
        .equals("routine.creator.name", world.owner.name.clone())
        .equals("routine.agent.name", "nora")
        .equals("routine.target.autonomy", "edits_allowed")
        .equals("firings.current_page", 1)
        .equals("firings.per_page", 50)
        .equals("firings.total", 120)
        .equals("firings.last_page", 3)
        .has_count("firings.data", 50)
        .equals("firings.data.0.status", "skipped")
        .equals("firings.data.0.manual", false)
        .equals("firings.data.0.thread_url", json!(null))
        .equals("can_edit", true)
        .equals("can_run_now", true)
        .equals("run_now_reason", json!(null));
    app.get(page(3))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("firings.current_page", 3)
        .has_count("firings.data", 20)
        .equals("firings.next_page_url", json!(null));

    app.post(format!("{}/firings", url(&world, &routine)))
        .acting_as(&world.owner)
        .await
        .assert_status(302);
    let response = app.get(url(&world, &routine)).acting_as(&world.owner).await;
    response
        .assert_inertia()
        .equals("can_run_now", false)
        .equals("run_now_reason", OPEN)
        .equals("firings.data.0.manual", true)
        .equals("firings.data.0.status", "pending")
        .equals("firings.total", 121);
    let page = response.assert_inertia();
    let thread_url = page.prop("firings.data.0.thread_url").and_then(|url| url.as_str());
    assert!(thread_url.is_some_and(|url| url.contains("?thread=")));

    let (other, _) = member_as(&world, MemberRole::Member).await?;
    app.get(url(&world, &routine))
        .acting_as(&other)
        .await
        .assert_inertia()
        .equals("can_edit", false)
        .equals("can_run_now", false)
        .equals("run_now_reason", json!(null));

    Ok(())
}

#[laravel::test]
async fn the_detail_shows_the_budget_and_turns_run_now_off_when_it_is_spent(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let routine = routine_by(&world, &world.member).await?;
    let mut agent = Agent::find_or_fail(routine.agent_id).await?;
    update!(agent {
        budget_tokens: Some(1_000),
        budget_window: Some(BudgetWindow::Daily),
    })
    .await?;
    Run::factory()
        .for_(Run::agent, &agent)
        .state(|run, _| {
            run.status(RunStatus::Completed)
                .input_tokens(1_200)
                .triggered_at(laravel::now().minus(1.seconds()))
        })
        .create()
        .await?;

    app.get(url(&world, &routine))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("budget.used", 1_200)
        .equals("budget.limit", 1_000)
        .equals("grant_budget", json!(null))
        .equals("can_run_now", false)
        .equals(
            "run_now_reason",
            "Budget diário do Agent esgotado: os disparos são descartados até ele voltar, às 00:00.",
        );

    Ok(())
}

#[laravel::test]
async fn the_schedule_preview_gives_the_next_hours_the_words_or_the_refusal(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let preview = |cron: &str| {
        format!(
            "{}/schedule?cron={}",
            base(&world),
            cron.replace(' ', "%20").replace('*', "%2A")
        )
    };

    let ok = app.get(preview("30 9 * * 1-5")).acting_as(&world.owner).await;
    ok.assert_status(200);
    let body: serde_json::Value = ok.json();
    assert_eq!(body["schedule"], "Dias úteis às 09:30");
    assert_eq!(body["error"], json!(null));
    let hours = body["upcoming"].as_array().expect("a list");
    assert_eq!(hours.len(), 3);
    assert!(hours.iter().all(|hour| hour.is_string()));

    let quarter: serde_json::Value = app.get(preview("*/15 * * * *")).acting_as(&world.owner).await.json();
    assert_eq!(quarter["schedule"], "A cada 15 min");

    let frequent: serde_json::Value = app.get(preview("*/5 * * * *")).acting_as(&world.owner).await.json();
    assert_eq!(frequent["error"], TOO_FREQUENT);
    assert_eq!(frequent["upcoming"], json!([]));

    Ok(())
}

#[laravel::test]
async fn the_status_of_the_last_firing_follows_its_run(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let routine = routine_by(&world, &world.member).await?;
    app.post(format!("{}/firings", url(&world, &routine)))
        .acting_as(&world.owner)
        .await
        .assert_status(302);
    let firing = firings_of(&routine).await?.remove(0);
    let mut run = Run::find_or_fail(firing.run_id.expect("a Run")).await?;
    update!(run {
        status: RunStatus::Completed,
        input_tokens: 1_000,
        cache_write_tokens: 200,
        cache_read_tokens: 50_000,
        output_tokens: 300,
    })
    .await?;

    app.get(url(&world, &routine))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("firings.data.0.status", "completed")
        .equals("firings.data.0.tokens", 1_500)
        .equals("can_run_now", true);
    app.get(base(&world))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("routines.0.last_status", "completed");

    Ok(())
}
