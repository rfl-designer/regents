use crate::support;

use app::actions::agent_memory;
use app::actions::wiki::{self, Draft, Reach, WriteError, Writer};
use app::events::WikiUpdated;
use app::models::{AgentMemory, Channel, Member, MemberRole, User, WikiPage, WikiPageRevision};
use laravel::db;
use laravel::event;
use laravel::testing::prelude::*;
use serde_json::json;
use support::world::{World, world};

fn draft<'a>(title: &'a str, summary: &'a str, content: &'a str) -> Draft<'a> {
    Draft {
        title,
        summary,
        content,
    }
}

fn titles(entries: &[wiki::Entry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.title.as_str()).collect()
}

#[laravel::test]
async fn search_ignores_accents_and_case_in_title_summary_and_content(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let writer = Writer::Member(world.member.id);
    let id = world.workspace.id;
    wiki::write(
        id,
        None,
        &draft("Plano de Ação", "Próximos passos", "Revisar o contrato."),
        None,
        writer,
    )
    .await?
    .unwrap();
    wiki::write(
        id,
        None,
        &draft("Deploy", "How we ship", "Run the release pipeline every Friday."),
        None,
        writer,
    )
    .await?
    .unwrap();
    let reach = Reach {
        workspace_id: id,
        channel_ids: vec![],
    };

    assert_eq!(titles(&wiki::search(&reach, "acao", None).await?), ["Plano de Ação"]);
    assert_eq!(
        titles(&wiki::search(&reach, "PROXIMOS", None).await?),
        ["Plano de Ação"]
    );
    assert_eq!(
        titles(&wiki::search(&reach, "contrato", None).await?),
        ["Plano de Ação"]
    );
    assert_eq!(
        titles(&wiki::search(&reach, "release pipeline", None).await?),
        ["Deploy"]
    );
    assert!(wiki::search(&reach, "reembolso", None).await?.is_empty());
    assert_eq!(
        titles(&wiki::search(&reach, "contratos", None).await?),
        ["Plano de Ação"],
        "a plural finds the singular"
    );
    assert_eq!(
        titles(&wiki::search(&reach, "revis", None).await?),
        ["Plano de Ação"],
        "the start of a word finds the word"
    );

    Ok(())
}

#[laravel::test]
async fn a_title_is_unique_in_its_scope_whatever_the_case(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let writer = Writer::Member(world.member.id);
    let (id, channel) = (world.workspace.id, Some(world.general.id));
    wiki::write(id, None, &draft("Glossário", "Termos", "a"), None, writer)
        .await?
        .unwrap();

    let again = wiki::write(id, None, &draft("GLOSSÁRIO", "Termos", "b"), None, writer).await?;
    assert!(matches!(again, Err(WriteError::Conflict(page)) if page.content == "a"));
    assert!(
        wiki::write(id, channel, &draft("glossário", "Termos do canal", "c"), None, writer)
            .await?
            .is_ok()
    );
    assert_eq!(WikiPage::query().count().await?, 2);
    let invisible = wiki::write(id, None, &draft("\u{200B}", "Termos", "d"), None, writer).await?;
    assert!(
        matches!(invisible, Err(WriteError::Invalid(_))),
        "a title with no letter or digit"
    );

    Ok(())
}

#[laravel::test]
async fn a_stale_base_revision_writes_nothing_and_each_write_is_one_revision(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let writer = Writer::Member(world.member.id);
    let id = world.workspace.id;
    wiki::write(id, None, &draft("Reembolso", "Prazo", "7 dias"), None, writer)
        .await?
        .unwrap();
    let page = wiki::write(id, None, &draft("Reembolso", "Prazo", "14 dias"), Some(1), writer)
        .await?
        .unwrap();
    assert_eq!(page.revision, 2);

    let stale = wiki::write(id, None, &draft("Reembolso", "Prazo", "30 dias"), Some(1), writer).await?;
    assert!(
        matches!(stale, Err(WriteError::Conflict(current)) if current.content == "14 dias" && current.revision == 2)
    );
    let revisions: Vec<i32> = WikiPageRevision::query()
        .order_by(WikiPageRevision::revision)
        .get()
        .await?
        .iter()
        .map(|revision| revision.revision)
        .collect();
    assert_eq!(revisions, [1, 2]);

    Ok(())
}

#[laravel::test]
async fn two_writes_on_the_same_base_revision_never_both_win(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (id, writer) = (world.workspace.id, Writer::Member(world.member.id));
    let page = wiki::write(id, None, &draft("Reembolso", "Prazo", "7 dias"), None, writer)
        .await?
        .unwrap();
    let (a, b) = (
        draft("Reembolso", "Prazo", "14 dias"),
        draft("Reembolso", "Prazo", "30 dias"),
    );

    let (first, second) = tokio::join!(
        wiki::revise(page.id, &a, 1, writer),
        wiki::revise(page.id, &b, 1, writer)
    );
    let (first, second) = (first?, second?);
    assert_eq!(first.is_ok() as u8 + second.is_ok() as u8, 1);
    let agent = world.agent("revisor", "/r").await?;
    let (memory_a, memory_b) = tokio::join!(
        agent_memory::write(agent.id, "x", 0, writer),
        agent_memory::write(agent.id, "y", 0, Writer::Agent(agent.id))
    );
    assert_eq!(memory_a?.is_ok() as u8 + memory_b?.is_ok() as u8, 1);
    let (memory_a, memory_b) = tokio::join!(
        agent_memory::write(agent.id, "x2", 1, writer),
        agent_memory::write(agent.id, "y2", 1, Writer::Agent(agent.id))
    );
    assert_eq!(memory_a?.is_ok() as u8 + memory_b?.is_ok() as u8, 1);
    assert!(matches!(
        agent_memory::write(agent.id, "velha", 1, writer).await?,
        Err(agent_memory::MemoryError::Conflict(Some(current))) if current.revision == 2
    ));
    assert_eq!(agent_memory::revision(agent.id).await?, 2);

    let page = WikiPage::find_or_fail(page.id).await?;
    let last = WikiPageRevision::query()
        .filter(WikiPageRevision::wiki_page_id.eq(page.id))
        .order_by(WikiPageRevision::revision)
        .get()
        .await?;
    assert_eq!(page.revision, 2);
    assert_eq!(
        last.iter().map(|revision| revision.revision).collect::<Vec<_>>(),
        [1, 2]
    );
    assert_eq!(last[1].content, page.content);

    Ok(())
}

#[laravel::test]
async fn two_renames_to_one_title_at_once_leave_one_and_refuse_the_other(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (id, writer) = (world.workspace.id, Writer::Member(world.member.id));
    let one = wiki::write(id, None, &draft("Um", "x", ""), None, writer)
        .await?
        .unwrap();
    let two = wiki::write(id, None, &draft("Dois", "x", ""), None, writer)
        .await?
        .unwrap();
    let wanted = draft("Corrida", "x", "");

    let (first, second) = tokio::join!(
        wiki::revise(one.id, &wanted, 1, writer),
        wiki::revise(two.id, &wanted, 1, writer)
    );
    let (first, second) = (first?, second?);
    assert_eq!(first.is_ok() as u8 + second.is_ok() as u8, 1);
    assert!(matches!(first.err().or(second.err()), Some(WriteError::Taken)));

    Ok(())
}

fn wiki_url(world: &World) -> String {
    format!("/workspaces/{}/wiki", world.workspace.id)
}

async fn page_in(world: &World, channel: Option<&Channel>, title: &str, content: &str) -> laravel::Result<WikiPage> {
    let draft = draft(title, "Resumo", content);
    Ok(wiki::write(
        world.workspace.id,
        channel.map(|channel| channel.id),
        &draft,
        None,
        Writer::Member(world.member.id),
    )
    .await?
    .unwrap())
}

/// A private `Channel` with only the owner in it.
async fn private_channel(world: &World) -> laravel::Result<Channel> {
    let channel = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .private()
        .create()
        .await?;
    db::transaction(async |tx| app::actions::channels::join_channel(tx, &world.member, &channel).await).await?;

    Ok(channel)
}

#[laravel::test]
async fn a_member_sees_the_pages_of_the_workspace_and_of_the_channels_it_sees(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (_, outside) = world.other_members().await?;
    let secret = private_channel(&world).await?;
    let open = page_in(&world, None, "Aberta", "de todos").await?;
    page_in(&world, Some(&world.general), "Do geral", "canal público").await?;
    let hidden = page_in(&world, Some(&secret), "Cofre", "senha 4242").await?;

    app.get(wiki_url(&world))
        .acting_as(&outside)
        .await
        .assert_inertia()
        .component("wiki/Index")
        .has_count("pages", 2)
        .equals("pages.0.title", "Aberta")
        .equals("pages.0.author", "Ana")
        .equals("pages.0.by_agent", false)
        .equals("pages.1.title", "Do geral");
    // The tree beside a page lists the same pages as the index.
    app.get(format!("{}/{}", wiki_url(&world), open.id))
        .acting_as(&outside)
        .await
        .assert_inertia()
        .component("wiki/Show")
        .has_count("pages", 2)
        .equals("pages.1.title", "Do geral");
    // A search reads every scope the `Member` sees, and none other.
    app.get(format!("{}?q=senha", wiki_url(&world)))
        .acting_as(&outside)
        .await
        .assert_inertia()
        .has_count("results", 0);
    app.get(format!("{}?q=senha", wiki_url(&world)))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("results", 1)
        .equals("results.0.title", "Cofre");
    // With a channel chosen, a search keeps to that channel and the workspace.
    app.get(format!("{}?q=senha&channel={}", wiki_url(&world), world.general.id))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("results", 0);
    app.get(wiki_url(&world))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("results", serde_json::Value::Null);
    // The preview of a draft resolves its links inside the reach of the `Member`.
    app.post(format!("{}/previews", wiki_url(&world)))
        .acting_as(&outside)
        .json(json!({ "content": "[[Aberta]] e [[Cofre]]", "channel_id": null }))
        .await
        .assert_ok()
        .assert_json_path("links.0.title", "Aberta")
        .assert_json_path("links.1.id", serde_json::Value::Null);
    app.get(wiki_url(&world))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("pages", 3);
    let url = format!("{}/{}", wiki_url(&world), hidden.id);
    app.get(&url).acting_as(&outside).await.assert_not_found();
    app.put(&url)
        .acting_as(&outside)
        .json(json!({ "title": "Cofre", "summary": "x", "content": "invadido", "base_revision": 1 }))
        .await
        .assert_not_found();
    app.delete(&url)
        .acting_as(&outside)
        .json(json!({ "base_revision": 1 }))
        .await
        .assert_not_found();
    app.post(wiki_url(&world))
        .acting_as(&outside)
        .json(json!({ "title": "Intrusa", "summary": "x", "content": "", "channel_id": secret.id }))
        .await
        .assert_not_found();
    assert_eq!(WikiPage::find_or_fail(hidden.id).await?.content, "senha 4242");
    assert_eq!(WikiPage::query().count().await?, 3);

    Ok(())
}

#[laravel::test]
async fn an_edit_on_a_stale_revision_writes_nothing_and_a_rename_keeps_the_title_unique(
    app: Application,
) -> laravel::Result<()> {
    let events = event::fake();
    let world = world().await?;
    let page = page_in(&world, None, "Reembolso", "7 dias").await?;
    page_in(&world, None, "Glossário", "termos").await?;
    let url = format!("{}/{}", wiki_url(&world), page.id);
    let edit = |title: &str, content: &str, base: i32| json!({ "title": title, "summary": "Prazo", "content": content, "base_revision": base });

    app.put(&url)
        .acting_as(&world.owner)
        .json(edit("Política de reembolso", "14 dias", 1))
        .await
        .assert_redirect_to(&url);
    app.put(&url)
        .acting_as(&world.owner)
        .json(edit("Reembolso", "30 dias", 1))
        .await
        .assert_invalid_messages(&[(
            "base_revision",
            "Esta página mudou enquanto você editava: agora está na revisão 2. Nada foi gravado.",
        )]);
    app.put(&url)
        .acting_as(&world.owner)
        .json(edit("GLOSSÁRIO", "x", 2))
        .await
        .assert_invalid_messages(&[("title", "Já existe uma página com esse título neste escopo.")]);
    app.put(&url)
        .acting_as(&world.owner)
        .json(edit("Com [colchete]", "x", 2))
        .await
        .assert_invalid(&["title"]);

    let page = WikiPage::find_or_fail(page.id).await?;
    assert_eq!(
        (page.title.as_str(), page.content.as_str(), page.revision),
        ("Política de reembolso", "14 dias", 2)
    );
    assert_eq!(
        WikiPageRevision::query()
            .filter(WikiPageRevision::wiki_page_id.eq(page.id))
            .count()
            .await?,
        2
    );
    events.assert_dispatched_where::<WikiUpdated>(|event| {
        event.page_id == page.id && event.revision == 2 && !event.deleted && event.title == "Política de reembolso"
    });

    Ok(())
}

#[laravel::test]
async fn a_link_opens_the_page_of_its_scope_then_of_the_workspace_and_a_missing_one_says_so(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let other = world.channel().await?;
    let near = page_in(&world, Some(&world.general), "Prazo", "do canal").await?;
    let shadowed = page_in(&world, None, "Prazo", "do workspace").await?;
    let wide = page_in(&world, None, "Glossário", "termos").await?;
    let far = page_in(&world, Some(&other), "Só do outro", "longe").await?;
    let page = page_in(
        &world,
        Some(&world.general),
        "Índice",
        "Veja [[prazo]], [[Glossário]], [[ GLOSSÁRIO ]], [[Só do outro]] e [[Nada]].",
    )
    .await?;

    app.get(format!("{}/{}", wiki_url(&world), page.id))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .component("wiki/Show")
        .equals(
            "links",
            json!([
                { "title": "prazo", "id": near.id, "elsewhere": null },
                { "title": "Glossário", "id": wide.id, "elsewhere": null },
                { "title": "Só do outro", "id": null, "elsewhere": { "id": far.id, "channel_name": other.name } },
                { "title": "Nada", "id": null, "elsewhere": null },
            ]),
        );
    app.get(format!("{}/{}", wiki_url(&world), wide.id))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("backlinks", 1)
        .equals("backlinks.0.title", "Índice");
    // `[[prazo]]` in #general opens the page of #general, so it is not a backlink of the one of the workspace.
    app.get(format!("{}/{}", wiki_url(&world), near.id))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("backlinks", 1);
    app.get(format!("{}/{}", wiki_url(&world), shadowed.id))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("backlinks", 0);

    Ok(())
}

#[laravel::test]
async fn a_link_in_a_message_opens_the_page_of_the_channel_then_of_the_workspace_or_the_form_to_create_it(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (_, outside) = world.other_members().await?;
    let secret = private_channel(&world).await?;
    let near = page_in(&world, Some(&world.general), "Prazo", "do canal").await?;
    let wide = page_in(&world, None, "Prazo", "do workspace").await?;
    let vault = page_in(&world, Some(&secret), "Cofre", "senha 4242").await?;
    let link = |title: &str, channel: i64| {
        format!(
            "{}/links?title={}&channel={channel}",
            wiki_url(&world),
            title.replace(' ', "%20")
        )
    };
    let create = |title: &str, channel: i64| format!("{}/create?title={title}&channel={channel}", wiki_url(&world));

    let general = world.general.id;
    app.get(link("prazo", general))
        .acting_as(&world.owner)
        .await
        .assert_redirect_to(format!("{}/{}?from={general}", wiki_url(&world), near.id));
    app.get(link("Prazo", secret.id))
        .acting_as(&world.owner)
        .await
        .assert_redirect_to(format!("{}/{}?from={}", wiki_url(&world), wide.id, secret.id));
    app.get(link("Cofre", general))
        .acting_as(&world.owner)
        .await
        .assert_redirect_to(format!("{}/{}?from={general}", wiki_url(&world), vault.id));
    // The way back goes to the conversation the link came from, and only to one the `Member` sees.
    app.get(format!("{}/{}?from={general}", wiki_url(&world), near.id))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("from.name", world.general.name.as_str());
    app.get(format!("{}/{}?from={}", wiki_url(&world), wide.id, secret.id))
        .acting_as(&outside)
        .await
        .assert_inertia()
        .equals("from", serde_json::Value::Null);
    app.get(link("Cofre", world.general.id))
        .acting_as(&outside)
        .await
        .assert_redirect_to(create("Cofre", world.general.id));
    app.get(link("Cofre", secret.id))
        .acting_as(&outside)
        .await
        .assert_redirect_to(format!("{}/create?title=Cofre", wiki_url(&world)));

    Ok(())
}

#[laravel::test]
async fn restoring_writes_an_old_revision_again_and_deleting_removes_the_page(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let world = world().await?;
    let page = page_in(&world, None, "Reembolso", "7 dias").await?;
    let url = format!("{}/{}", wiki_url(&world), page.id);
    let saved = app
        .put(&url)
        .acting_as(&world.owner)
        .json(json!({ "title": "Reembolso", "summary": "Prazo", "content": "14 dias", "base_revision": 1 }))
        .await;
    saved.assert_redirect_to(&url);
    app.get(&url)
        .acting_as(&world.owner)
        .with_cookies_from(&saved)
        .await
        .assert_inertia()
        .flash("notice", "Revisão 2 gravada.")
        .equals("page.revised_by.name", "Ana");

    app.post(format!("{url}/restorations"))
        .acting_as(&world.owner)
        .json(json!({ "revision": 1, "base_revision": 1 }))
        .await
        .assert_invalid(&["base_revision"]);
    let restored = app
        .post(format!("{url}/restorations"))
        .acting_as(&world.owner)
        .json(json!({ "revision": 1, "base_revision": 2 }))
        .await;
    restored.assert_redirect_to(&url);
    app.get(&url)
        .acting_as(&world.owner)
        .with_cookies_from(&restored)
        .await
        .assert_inertia()
        .flash("notice", "Revisão 1 restaurada como revisão 3.");
    let restored = WikiPage::find_or_fail(page.id).await?;
    assert_eq!((restored.content.as_str(), restored.revision), ("7 dias", 3));
    app.get(format!("{url}?revision=2"))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("viewing.content", "14 dias")
        .has_count("revisions", 3);

    app.delete(&url)
        .acting_as(&world.owner)
        .json(json!({ "base_revision": 2 }))
        .await
        .assert_invalid(&["base_revision"]);
    assert_eq!(WikiPage::query().count().await?, 1);
    let deleted = app
        .delete(&url)
        .acting_as(&world.owner)
        .json(json!({ "base_revision": 3 }))
        .await;
    deleted.assert_redirect_to(wiki_url(&world));
    app.get(wiki_url(&world))
        .acting_as(&world.owner)
        .with_cookies_from(&deleted)
        .await
        .assert_inertia()
        .flash("notice", "Página “Reembolso” apagada.");
    assert_eq!(WikiPage::query().count().await?, 0);
    assert_eq!(WikiPageRevision::query().count().await?, 0);
    events.assert_dispatched_where::<WikiUpdated>(|event| event.page_id == page.id && event.deleted);

    Ok(())
}

#[laravel::test]
async fn deleting_a_channel_deletes_its_pages(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let channel = world.channel().await?;
    page_in(&world, Some(&channel), "Do canal", "x").await?;
    page_in(&world, None, "Do workspace", "y").await?;

    Channel::query().filter(Channel::id.eq(channel.id)).delete().await?;

    let left: Vec<String> = WikiPage::query()
        .get()
        .await?
        .into_iter()
        .map(|page| page.title)
        .collect();
    assert_eq!(left, ["Do workspace"]);

    Ok(())
}

async fn admin(world: &World, role: MemberRole) -> laravel::Result<User> {
    let user = User::factory().create().await?;
    Member::factory()
        .for_(Member::workspace, &world.workspace)
        .for_(Member::user, &user)
        .state(move |member, _| member.role(role))
        .create()
        .await?;

    Ok(user)
}

#[laravel::test]
async fn an_admin_edits_and_restores_the_memory_and_a_plain_member_neither_reads_nor_edits_it(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let admin = admin(&world, MemberRole::Admin).await?;
    let (plain, _) = world.other_members().await?;
    let url = format!("/workspaces/{}/agents/{}", world.workspace.id, agent.id);
    let write = |content: String, base: i32| json!({ "content": content, "base_revision": base });

    app.get(&url)
        .acting_as(&plain)
        .await
        .assert_inertia()
        .equals("memory", json!(null));
    app.put(format!("{url}/memory"))
        .acting_as(&plain)
        .json(write("intruso".to_owned(), 0))
        .await
        .assert_forbidden();

    let saved = app
        .put(format!("{url}/memory"))
        .acting_as(&admin)
        .json(write("a".repeat(16_384), 0))
        .await;
    saved.assert_redirect_to(&url);
    app.get(&url)
        .acting_as(&admin)
        .with_cookies_from(&saved)
        .await
        .assert_inertia()
        .flash("notice", "Memória gravada na revisão 1.");
    app.put(format!("{url}/memory"))
        .acting_as(&admin)
        .json(write("a".repeat(16_385), 1))
        .await
        .assert_invalid_messages(&[(
            "content",
            "A memória tem 16385 bytes e o teto é 16384. Condense o texto: nada foi gravado.",
        )]);
    app.put(format!("{url}/memory"))
        .acting_as(&world.owner)
        .json(write("curta".to_owned(), 0))
        .await
        .assert_invalid_messages(&[(
            "base_revision",
            "A memória mudou enquanto você editava: agora está na revisão 1. Nada foi gravado.",
        )]);
    app.put(format!("{url}/memory"))
        .acting_as(&world.owner)
        .json(write("curta".to_owned(), 1))
        .await
        .assert_redirect_to(&url);
    app.post(format!("{url}/memory/restorations"))
        .acting_as(&world.owner)
        .json(json!({ "revision": 1, "base_revision": 2 }))
        .await
        .assert_redirect_to(&url);

    let memory = AgentMemory::query().first_or_fail().await?;
    assert_eq!((memory.content.len(), memory.revision), (16_384, 3));
    app.get(&url)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("memory.revision", 3)
        .has_count("memory.revisions", 3)
        .equals("memory.revisions.1.content", "curta");
    assert_eq!(agent_memory::revision(agent.id).await?, 3);
    app.get(format!("{url}/memory/revisions/1"))
        .acting_as(&plain)
        .await
        .assert_forbidden();
    app.get(format!("{url}/memory/revisions/1"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json_path("content", "a".repeat(16_384));

    Ok(())
}

#[laravel::test]
async fn a_title_inside_code_is_no_link_and_no_backlink(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let target = page_in(&world, None, "Alvo", "o alvo").await?;
    page_in(&world, None, "Código", "```\n[[Alvo]]\n```\nE `[[Alvo]]` no meio.").await?;
    page_in(&world, None, "Citação", "Veja [[Alvo]].").await?;
    let reach = Reach {
        workspace_id: world.workspace.id,
        channel_ids: vec![],
    };

    let backlinks = wiki::backlinks(&reach, &target).await?;
    assert_eq!(titles(&backlinks), ["Citação"]);

    Ok(())
}

#[laravel::test]
async fn a_question_finds_its_page_first_among_ordinary_pages_and_plurals_find_the_singular(
    _app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let reach = Reach {
        workspace_id: world.workspace.id,
        channel_ids: vec![],
    };
    for title in [
        "Depósito de Osasco",
        "Operação de estoque",
        "Guia de estilo de código",
        "Devoluções de produtos",
        "Despesas de viagem",
        "Política de férias",
        "Rotina de deploy",
        "Onboarding de pessoas",
        "Orçamento do ano",
        "Organização do time",
        "Definição de pronto",
        "Desenho da arquitetura",
        "Quadro de metas",
        "Escala de plantão",
        "Contratos de fornecedores",
        "Ordem de compra",
        "Documentação da API",
        "Decisões de produto",
        "Equipe de dados",
        "Ouvidoria",
    ] {
        page_in(&world, None, title, "de o e qual de o de o de o de").await?;
    }
    page_in(
        &world,
        None,
        "Política de reembolso",
        "O prazo de reembolso é de 14 dias.",
    )
    .await?;
    page_in(&world, None, "Alçadas de aprovação", "Quem aprova o quê.").await?;
    page_in(&world, None, "Canal de vendas", "Onde vender.").await?;
    page_in(
        &world,
        None,
        "Prazos de entrega",
        "Sudeste: prazo de 3 dias úteis. Sul: prazo de 5 dias. Prazo do Norte: 9 dias.",
    )
    .await?;
    page_in(&world, None, "Glossário do Regents", "Run: uma execução de um Agent.").await?;

    let found = wiki::search(&reach, "qual é o prazo de reembolso?", None).await?;
    assert_eq!(
        titles(&found).first(),
        Some(&"Política de reembolso"),
        "{:?}",
        titles(&found)
    );
    let found = wiki::search(&reach, "o que é um Run?", None).await?;
    assert_eq!(titles(&found), ["Glossário do Regents"]);
    assert_eq!(
        titles(&wiki::search(&reach, "aprovações", None).await?),
        ["Alçadas de aprovação"]
    );
    assert_eq!(
        titles(&wiki::search(&reach, "canais", None).await?),
        ["Canal de vendas"]
    );
    assert!(wiki::search(&reach, "o", None).await?.len() <= wiki::SEARCH_LIMIT as usize);
    assert_eq!(
        titles(&wiki::search(&reach, "reembolso\0", None).await?),
        ["Política de reembolso"]
    );

    Ok(())
}
