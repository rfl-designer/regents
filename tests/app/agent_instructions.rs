use crate::support;

use app::actions::agent_instructions::INSTRUCTIONS_LIMIT;
use app::models::{Agent, AgentSession, AuditEvent, AuditSubject, Locale, Run, User};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::world::{World, world};

fn agent_url(world: &World, agent: &Agent) -> String {
    format!("/workspaces/{}/agents/{}", world.workspace.id, agent.id)
}

async fn save(
    app: &Application,
    world: &World,
    user: &User,
    agent: &Agent,
    content: &str,
    base_revision: i32,
) -> TestResponse {
    app.put(format!("{}/instructions", agent_url(world, agent)))
        .acting_as(user)
        .from(&agent_url(world, agent))
        .json(json!({ "content": content, "base_revision": base_revision }))
        .await
}

async fn stored(agent: &Agent) -> laravel::Result<(Option<String>, i32)> {
    let agent = Agent::find_or_fail(agent.id).await?;

    Ok((agent.instructions, agent.instructions_revision))
}

/// The `before` and `after` of each `AuditEvent` of the `Agent`, the oldest first.
async fn audited(agent: &Agent) -> laravel::Result<Vec<(Value, Value)>> {
    Ok(AuditEvent::query()
        .filter(AuditEvent::subject_type.eq(AuditSubject::Agent) & AuditEvent::subject_id.eq(agent.id))
        .order_by(AuditEvent::id)
        .get()
        .await?
        .into_iter()
        .map(|event| {
            let json = |side: Option<laravel::db::Json<Value>>| side.map_or(Value::Null, |side| side.0);
            (json(event.before), json(event.after))
        })
        .collect())
}

fn change(before: Option<&str>, after: Option<&str>) -> (Value, Value) {
    (json!({ "instructions": before }), json!({ "instructions": after }))
}

#[laravel::test]
async fn a_write_on_the_current_revision_adds_one_and_records_both_texts(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;

    save(
        &app,
        &world,
        &world.owner,
        &agent,
        "  Revise os PRs.\n\nSeja breve.\0\n",
        0,
    )
    .await
    .assert_redirect_to(agent_url(&world, &agent));
    save(&app, &world, &world.owner, &agent, "Revise só os testes.", 1)
        .await
        .assert_redirect_to(agent_url(&world, &agent));

    assert_eq!(stored(&agent).await?, (Some("Revise só os testes.".to_owned()), 2));
    assert_eq!(
        audited(&agent).await?,
        [
            change(None, Some("Revise os PRs.\n\nSeja breve.")),
            change(Some("Revise os PRs.\n\nSeja breve."), Some("Revise só os testes.")),
        ]
    );

    Ok(())
}

#[laravel::test]
async fn the_same_text_twice_writes_once_with_any_base(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;

    for base_revision in [0, 0, 7] {
        save(&app, &world, &world.owner, &agent, "Revise os PRs.", base_revision)
            .await
            .assert_redirect_to(agent_url(&world, &agent));
    }

    assert_eq!(stored(&agent).await?, (Some("Revise os PRs.".to_owned()), 1));
    assert_eq!(audited(&agent).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn a_different_text_on_an_old_revision_is_refused_and_changes_nothing(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    save(&app, &world, &world.owner, &agent, "A primeira.", 0)
        .await
        .assert_redirect();

    save(&app, &world, &world.owner, &agent, "A segunda.", 0)
        .await
        .assert_invalid_messages(&[(
            "base_revision",
            "As instruções mudaram enquanto você editava: agora estão na revisão 1. Nada foi gravado.",
        )]);

    assert_eq!(stored(&agent).await?, (Some("A primeira.".to_owned()), 1));
    assert_eq!(audited(&agent).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn the_limit_counts_bytes_after_the_edges_are_cut(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let whole = "é".repeat(INSTRUCTIONS_LIMIT / 2);
    assert_eq!(whole.len(), 8192);

    save(&app, &world, &world.owner, &agent, &format!("{whole}a"), 0)
        .await
        .assert_invalid_messages(&[(
            "content",
            "As instruções têm 8193 bytes e o limite é 8192. Nada foi gravado.",
        )]);
    assert_eq!(stored(&agent).await?, (None, 0));
    assert!(audited(&agent).await?.is_empty());

    save(&app, &world, &world.owner, &agent, &format!(" \n{whole}\n "), 0)
        .await
        .assert_redirect_to(agent_url(&world, &agent));
    assert_eq!(stored(&agent).await?, (Some(whole), 1));

    Ok(())
}

#[laravel::test]
async fn an_empty_or_absent_text_removes_the_instructions_as_one_more_revision(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;

    save(&app, &world, &world.owner, &agent, "Revise os PRs.", 0)
        .await
        .assert_redirect();
    save(&app, &world, &world.owner, &agent, " \n ", 1)
        .await
        .assert_redirect();
    assert_eq!(stored(&agent).await?, (None, 2));

    save(&app, &world, &world.owner, &agent, "Revise os PRs.", 2)
        .await
        .assert_redirect();
    app.put(format!("{}/instructions", agent_url(&world, &agent)))
        .acting_as(&world.owner)
        .json(json!({ "base_revision": 3 }))
        .await
        .assert_redirect();
    assert_eq!(stored(&agent).await?, (None, 4));

    let events = audited(&agent).await?;
    assert_eq!(events.len(), 4);
    assert_eq!(events[1], change(Some("Revise os PRs."), None));

    Ok(())
}

#[laravel::test]
async fn a_plain_member_reads_the_instructions_and_gets_403_on_a_write(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let (plain, _) = world.other_members().await?;

    app.get(agent_url(&world, &agent))
        .acting_as(&plain)
        .await
        .assert_inertia()
        .equals("instructions", json!({ "content": "", "revision": 0, "limit": 8192 }));
    save(&app, &world, &world.owner, &agent, "Revise os PRs.", 0)
        .await
        .assert_redirect();
    save(&app, &world, &plain, &agent, "Outra.", 1).await.assert_forbidden();

    app.get(agent_url(&world, &agent))
        .acting_as(&plain)
        .await
        .assert_inertia()
        .equals(
            "instructions",
            json!({ "content": "Revise os PRs.", "revision": 1, "limit": 8192 }),
        );
    assert_eq!(stored(&agent).await?, (Some("Revise os PRs.".to_owned()), 1));

    Ok(())
}

#[laravel::test]
async fn the_agent_of_another_workspace_is_404(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let other = self::world().await?;
    let foreign = other.agent("alheio", "/r").await?;

    save(&app, &world, &world.owner, &foreign, "Outra.", 0)
        .await
        .assert_not_found();

    assert_eq!(stored(&foreign).await?, (None, 0));

    Ok(())
}

#[laravel::test]
async fn a_write_touches_no_session_and_starts_no_run(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut session = create!(AgentSession {
        agent_id: agent.id,
        channel_id: world.general.id,
        native_session_id: "sessao-1",
    })
    .await?;
    update!(session { memory_revision: 3 }).await?;
    let id = session.id;
    let before = AgentSession::find_or_fail(id).await?;

    save(&app, &world, &world.owner, &agent, "Revise os PRs.", 0)
        .await
        .assert_redirect();

    let after = AgentSession::find_or_fail(id).await?;
    let kept = |session: AgentSession| {
        (
            session.native_session_id,
            session.version,
            session.reseed,
            session.resume_lost,
            session.memory_revision,
            session.updated_at,
        )
    };
    assert_eq!(kept(after), kept(before));
    assert_eq!(AgentSession::query().count().await?, 1);
    assert_eq!(Run::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn the_notice_and_the_refusals_read_in_english(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut owner = world.owner.clone();
    update!(owner { locale: Locale::En }).await?;

    let saved = save(&app, &world, &owner, &agent, "Review the PRs.", 0).await;
    app.get(agent_url(&world, &agent))
        .acting_as(&owner)
        .with_cookies_from(&saved)
        .await
        .assert_inertia()
        .flash("notice", "Instructions saved at revision 1.");

    for (content, base_revision, field, message) in [
        (
            "a".repeat(8193),
            1,
            "content",
            "The instructions have 8193 bytes and the limit is 8192. Nothing was saved.",
        ),
        (
            "Other.".to_owned(),
            0,
            "base_revision",
            "The instructions changed while you were editing: they are now at revision 1. Nothing was saved.",
        ),
    ] {
        let refused = save(&app, &world, &owner, &agent, &content, base_revision).await;

        refused.assert_status(422);
        assert_eq!(refused.json()["errors"][field][0], message);
    }

    Ok(())
}

async fn restore_default(app: &Application, world: &World, user: &User, agent: &Agent, base: i32) -> TestResponse {
    app.post(format!("{}/instructions/default", agent_url(world, agent)))
        .acting_as(user)
        .from(&agent_url(world, agent))
        .json(json!({ "base_revision": base }))
        .await
}

/// Scenario 27: "Voltar ao padrão" writes the default text as a new revision, with its `AuditEvent`.
#[laravel::test]
async fn restoring_the_default_of_the_maestro_writes_a_new_revision(app: Application) -> laravel::Result<()> {
    use app::actions::maestro::DEFAULT_INSTRUCTIONS;

    let world = world().await?;
    let maestro = world.maestro().await?;
    assert_eq!(stored(&maestro).await?, (Some(DEFAULT_INSTRUCTIONS.to_owned()), 1));
    save(&app, &world, &world.owner, &maestro, "Responda só em francês.", 1)
        .await
        .assert_redirect();

    restore_default(&app, &world, &world.owner, &maestro, 1)
        .await
        .assert_invalid_messages(&[(
            "base_revision",
            "As instruções mudaram enquanto você editava: agora estão na revisão 2. Nada foi gravado.",
        )]);
    assert_eq!(stored(&maestro).await?.1, 2, "a stale base changes nothing");

    restore_default(&app, &world, &world.owner, &maestro, 2)
        .await
        .assert_redirect_to(agent_url(&world, &maestro));
    assert_eq!(stored(&maestro).await?, (Some(DEFAULT_INSTRUCTIONS.to_owned()), 3));
    assert_eq!(
        audited(&maestro).await?.last().cloned(),
        Some(change(Some("Responda só em francês."), Some(DEFAULT_INSTRUCTIONS)))
    );

    Ok(())
}

#[laravel::test]
async fn only_an_owner_or_admin_restores_and_only_the_maestro_has_a_default(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let maestro = world.maestro().await?;
    let agent = world.agent("revisor", "/r").await?;
    let (plain, _) = world.other_members().await?;

    restore_default(&app, &world, &plain, &maestro, 1)
        .await
        .assert_forbidden();
    restore_default(&app, &world, &world.owner, &agent, 0)
        .await
        .assert_not_found();
    assert_eq!(stored(&maestro).await?.1, 1);
    assert_eq!(stored(&agent).await?, (None, 0));

    Ok(())
}
