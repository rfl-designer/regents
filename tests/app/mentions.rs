use crate::support;

use app::actions::mentions::{handle_of, mentioned_names};
use app::actions::runs::enqueue;
use app::events::MessageCreated;
use app::models::{Agent, Channel, Message, Run, RunStatus, RunTrigger};
use laravel::db;
use laravel::event;
use laravel::model::update;
use laravel::testing::prelude::*;
use support::world::{runs_of, world};

fn names(body: &str) -> Vec<String> {
    mentioned_names(body)
}

#[test]
fn a_mention_is_the_lowercase_name_after_the_at_sign() {
    assert_eq!(names("@revisor olha isto"), ["revisor"]);
    assert_eq!(names("@Revisor"), ["revisor"]);
    assert_eq!(names("oi, @revisor."), ["revisor"]);
    assert_eq!(names("(@revisor)"), ["revisor"]);
    assert_eq!(names("@code-reviewer2 ok"), ["code-reviewer2"]);
}

#[test]
fn the_handle_of_a_member_is_the_name_in_ascii_lowercase_with_hyphens() {
    assert_eq!(handle_of("Ana Demo", "ana@x.test", 1), "ana-demo");
    assert_eq!(handle_of("João Silva", "js@x.test", 1), "joao-silva");
    assert_eq!(handle_of("  D'Ávila  -  Souza Jr. ", "d@x.test", 1), "d-avila-souza-jr");
    assert_eq!(names("oi @joao-silva, vem"), [handle_of("João Silva", "js@x.test", 1)]);
}

#[test]
fn a_name_without_latin_letters_falls_back_to_the_email_and_then_to_the_member() {
    assert_eq!(handle_of("李雷", "Li.Lei+work@x.test", 4), "li-lei-work");
    assert_eq!(handle_of("Мария", "maria@x.test", 4), "maria");
    assert_eq!(handle_of("中文", "中文@x.test", 4), "member-4");
    assert_eq!(handle_of("", "", 9), "member-9");
}

#[test]
fn hyphens_at_the_end_are_not_part_of_the_name() {
    assert_eq!(names("@revisor- urgente"), ["revisor"]);
    assert_eq!(names("@revisor--"), ["revisor"]);
    assert!(names("@- nada").is_empty());
}

#[test]
fn an_at_sign_after_a_letter_digit_or_hyphen_is_not_a_mention() {
    assert!(names("email@revisor").is_empty());
    assert!(names("a1@revisor").is_empty());
    assert!(names("x-@revisor").is_empty());
    assert!(names("é@revisor").is_empty());
}

#[test]
fn mentions_come_in_the_order_of_the_first_one_without_repeats() {
    assert_eq!(names("@b @a @B @c @a"), ["b", "a", "c"]);
}

#[test]
fn inline_code_does_not_mention() {
    assert!(names("`@revisor`").is_empty());
    assert!(names("veja `foo @revisor bar` ok").is_empty());
    assert_eq!(names("`x` @revisor `y`"), ["revisor"]);
    assert_eq!(names("um ` solto @revisor"), ["revisor"]);
}

#[test]
fn fenced_blocks_do_not_mention() {
    assert!(names("```\n@revisor\n```").is_empty());
    assert!(names("~~~rust\n@revisor\n~~~").is_empty());
    assert_eq!(names("```\n@a\n```\n@b"), ["b"]);
    assert_eq!(names("antes @a\n```\n@b\n```\ndepois @c"), ["a", "c"]);
    assert!(names("```\n@a\nsem fechar").is_empty());
}

#[test]
fn a_fence_marker_not_at_the_start_of_the_line_is_plain_text() {
    assert_eq!(names("texto ``` @a"), ["a"]);
    assert_eq!(names("  ```\n@a"), ["a"]);
}

#[test]
fn a_tilde_fence_is_not_closed_by_backticks() {
    assert!(names("~~~\n@a\n```\n@b\n~~~").is_empty());
}

#[laravel::test]
async fn a_mention_queues_a_run_and_the_agent_message(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let events = event::fake();

    world
        .say(&app, &world.general, "@revisor revise isto")
        .await
        .assert_status(201);

    let runs = runs_of(&agent).await?;
    assert_eq!(runs.len(), 1);
    let run = &runs[0];
    assert_eq!(run.status, RunStatus::Queued);
    assert_eq!(run.channel_id, world.general.id);
    assert_eq!(
        (run.agent_name.as_str(), run.device_name.as_str()),
        ("revisor", "mac-da-ana")
    );
    let reply = Message::find_or_fail(run.message_id).await?;
    assert_eq!(
        (reply.agent_id, reply.member_id, reply.sequence, reply.body.as_str()),
        (Some(agent.id), None, 2, "")
    );
    let trigger = Message::query()
        .filter(Message::channel_id.eq(world.general.id) & Message::sequence.eq(1))
        .first_or_fail()
        .await?;
    assert_eq!(run.triggered_at, trigger.created_at);
    let triggers = RunTrigger::query().filter(RunTrigger::run_id.eq(run.id)).get().await?;
    assert_eq!(triggers.iter().map(|t| t.message_id).collect::<Vec<_>>(), [trigger.id]);
    assert_eq!(Channel::find_or_fail(world.general.id).await?.last_sequence, 2);
    events.assert_dispatched_times::<MessageCreated>(2);
    events.assert_dispatched_where::<MessageCreated>(|event| event.payload.id == reply.id);

    Ok(())
}

#[laravel::test]
async fn two_agents_in_one_message_get_a_run_each_in_the_order_of_the_mentions(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let revisor = world.agent("revisor", "/r/a").await?;
    let implementador = world.agent("implementador", "/r/b").await?;

    world
        .say(&app, &world.general, "@implementador e @revisor")
        .await
        .assert_status(201);

    let (first, second) = (
        runs_of(&implementador).await?.remove(0),
        runs_of(&revisor).await?.remove(0),
    );
    assert!(first.message_id < second.message_id);

    Ok(())
}

#[laravel::test]
async fn the_same_agent_twice_in_one_message_gets_one_run(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;

    world
        .say(&app, &world.general, "@revisor oi @revisor de novo")
        .await
        .assert_status(201);

    assert_eq!(runs_of(&agent).await?.len(), 1);
    assert_eq!(Run::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn text_that_is_not_a_mention_starts_nothing(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;

    for body in [
        "@revisores",
        "email@revisor",
        "`@revisor`",
        "```\n@revisor\n```",
        "~~~\n@revisor\n~~~",
    ] {
        world.say(&app, &world.general, body).await.assert_status(201);
    }

    assert_eq!(Run::query().count().await?, 0);
    assert_eq!(Message::query().count().await?, 5);

    Ok(())
}

#[laravel::test]
async fn a_name_in_capitals_and_a_name_with_trailing_hyphen_mention(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;

    world.say(&app, &world.general, "@Revisor").await.assert_status(201);
    world
        .say(&app, &world.general, "@revisor- urgente")
        .await
        .assert_status(201);

    let runs = runs_of(&agent).await?;
    assert_eq!(runs.len(), 1);
    assert_eq!(
        RunTrigger::query()
            .filter(RunTrigger::run_id.eq(runs[0].id))
            .count()
            .await?,
        2
    );

    Ok(())
}

#[laravel::test]
async fn a_paused_agent_an_agent_outside_the_channel_and_an_unknown_name_start_nothing(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let mut paused = world.agent("pausado", "/r/a").await?;
    update!(paused {
        paused_at: laravel::now()
    })
    .await?;
    world.agent_outside("de-fora", "/r/b").await?;

    world
        .say(&app, &world.general, "@pausado @de-fora @desconhecido")
        .await
        .assert_status(201);

    assert_eq!(Run::query().count().await?, 0);
    assert_eq!(Message::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn the_same_client_id_does_not_queue_another_run(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let client_id = laravel::str::uuid();

    for expected in [201, 200] {
        world
            .say_as(&app, &world.owner, &world.general, "@revisor oi", client_id)
            .await
            .assert_status(expected);
    }

    assert_eq!(runs_of(&agent).await?.len(), 1);
    assert_eq!(Message::query().count().await?, 2);

    Ok(())
}

#[laravel::test]
async fn a_second_mention_while_the_run_is_queued_joins_the_same_run(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let events = event::fake();

    world.say(&app, &world.general, "@revisor um").await.assert_status(201);
    world
        .say(&app, &world.general, "@revisor dois")
        .await
        .assert_status(201);

    let runs = runs_of(&agent).await?;
    assert_eq!(runs.len(), 1);
    assert_eq!(
        RunTrigger::query()
            .filter(RunTrigger::run_id.eq(runs[0].id))
            .count()
            .await?,
        2
    );
    assert_eq!(
        Message::query().filter(Message::agent_id.eq(agent.id)).count().await?,
        1
    );
    events.assert_dispatched_times::<MessageCreated>(3);

    Ok(())
}

#[laravel::test]
async fn enqueue_does_nothing_for_an_agent_paused_after_it_was_loaded(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let loaded = world.agent("revisor", "/r/a").await?;
    let active = world.agent("ativo", "/r/b").await?;
    let mut stored = loaded.clone();
    update!(stored {
        paused_at: laravel::now()
    })
    .await?;
    world.say(&app, &world.general, "sem menção").await.assert_status(201);
    let trigger = Message::query().first_or_fail().await?;
    let enqueue_for = async |agent: &Agent| {
        db::transaction(async |tx| {
            let mut channel = Channel::query()
                .filter(Channel::id.eq(world.general.id))
                .lock_for_update()
                .first_or_fail()
                .await?;
            enqueue(tx, &trigger, agent, &mut channel, None).await
        })
        .await
    };

    assert_eq!(enqueue_for(&loaded).await?, None);
    assert_eq!(Run::query().count().await?, 0);

    assert_eq!(enqueue_for(&active).await?, Some(world.device.id));
    assert_eq!(Run::query().filter(Run::agent_id.eq(active.id)).count().await?, 1);

    Ok(())
}
