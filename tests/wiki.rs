mod support;

use app::actions::wiki::{self, Draft, Reach, WriteError, Writer};
use app::models::{WikiPage, WikiPageRevision};
use laravel::testing::prelude::*;
use support::world::world;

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
