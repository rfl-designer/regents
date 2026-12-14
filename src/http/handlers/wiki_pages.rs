use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::{Value, json};

use crate::actions::wiki::{self, Draft, Reach, WriteError, Writer};
use crate::http::current_member::CurrentMember;
use crate::http::shell::shell_props;
use crate::models::{Channel, WikiPage, WikiPageRevision};

#[laravel::query]
pub struct ScopeQuery {
    pub channel: Option<i64>,
    pub title: Option<String>,
    pub q: Option<String>,
}

#[laravel::query]
pub struct RevisionQuery {
    pub revision: Option<i32>,
    /// The `Channel` whose `Message` opened the page, for the way back to the conversation.
    pub from: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreWikiPage {
    #[validate(required.message("Dê um título à página."))]
    pub title: String,
    #[validate(required.message("Escreva o resumo em uma linha."))]
    pub summary: String,
    pub content: Option<String>,
    pub channel_id: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateWikiPage {
    #[validate(required.message("Dê um título à página."))]
    pub title: String,
    #[validate(required.message("Escreva o resumo em uma linha."))]
    pub summary: String,
    pub content: Option<String>,
    #[validate(required.message("Recarregue a página e grave de novo."), invalid = "Recarregue a página e grave de novo.")]
    pub base_revision: i32,
}

pub async fn index(current: CurrentMember, Query(query): Query<ScopeQuery>) -> laravel::Result<Page> {
    let reach = reach_of(&current).await?;
    let channel = query.channel.filter(|id| reach.holds(Some(*id)));
    let q = query.q.as_deref().map(str::trim).filter(|q| !q.is_empty());
    let results = match q {
        Some(q) => {
            let mut found = wiki::search(&reach, q, None).await?;
            if channel.is_some() {
                found.retain(|entry| entry.channel_id.is_none() || entry.channel_id == channel);
            }
            Some(found)
        }
        None => None,
    };

    Ok(inertia::render(
        "wiki/Index",
        props! {
            shell => shell_props(&current).await?,
            pages => wiki::list(&reach, channel).await?,
            scopes => scopes(&reach).await?,
            channel => channel,
            q => q.unwrap_or_default(),
            results => results,
        },
    ))
}

pub async fn create(current: CurrentMember, Query(query): Query<ScopeQuery>) -> laravel::Result<Page> {
    let reach = reach_of(&current).await?;
    let channel = query.channel.filter(|id| reach.holds(Some(*id)));
    let title = query.title.unwrap_or_default();
    let missing = !title.trim().is_empty() && wiki::find(&reach, title.trim(), None, channel).await?.is_none();

    Ok(inertia::render(
        "wiki/Edit",
        props! {
            shell => shell_props(&current).await?,
            page => Value::Null,
            scopes => scopes(&reach).await?,
            channel => channel,
            title => title,
            backlinks => 0,
            missing => missing,
        },
    ))
}

pub async fn store(current: CurrentMember, Valid(form): Valid<StoreWikiPage>) -> laravel::Result<Redirect> {
    let reach = reach_of(&current).await?;
    laravel::abort_unless(reach.holds(form.channel_id), 404)?;
    let draft = Draft {
        title: &form.title,
        summary: &form.summary,
        content: form.content.as_deref().unwrap_or_default(),
    };
    refuse_invalid(&draft)?;

    match wiki::write(
        current.workspace.id,
        form.channel_id,
        &draft,
        None,
        Writer::Member(current.member.id),
    )
    .await?
    {
        Ok(page) => {
            inertia::flash("notice", "Página criada.")?;
            Ok(redirect_to(&page))
        }
        Err(WriteError::Conflict(_) | WriteError::Taken) => Err(taken()),
        Err(WriteError::Invalid(reason)) => Err(InvalidInput::new().with("title", reason).into()),
    }
}

pub async fn show(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Query(query): Query<RevisionQuery>,
) -> laravel::Result<Page> {
    let (page, reach) = visible(&current, id).await?;
    let viewing = match query.revision.filter(|revision| *revision != page.revision) {
        Some(revision) => Some(
            WikiPageRevision::query()
                .filter(WikiPageRevision::wiki_page_id.eq(page.id) & WikiPageRevision::revision.eq(revision))
                .first()
                .await?
                .or_abort(404)?,
        ),
        None => None,
    };
    let content = viewing.as_ref().map_or(&page.content, |revision| &revision.content);
    let links = wiki::links(&reach, content, page.channel_id).await?;
    let from = match query.from.filter(|id| reach.holds(Some(*id))) {
        Some(id) => Some(Channel::find_or_fail(id).await?),
        None => None,
    };

    Ok(inertia::render(
        "wiki/Show",
        props! {
            shell => shell_props(&current).await?,
            page => payload(&page).await?,
            viewing => viewing.map(|revision| json!({
                "revision": revision.revision,
                "title": revision.title,
                "summary": revision.summary,
                "content": revision.content,
                "created_at": revision.created_at,
            })),
            links => links,
            backlinks => wiki::backlinks(&reach, &page).await?,
            revisions => wiki::revisions(&page).await?,
            from => from.map(|channel| json!({ "id": channel.id, "name": channel.name, "visibility": channel.visibility })),
            pages => wiki::list(&reach, None).await?,
            scopes => scopes(&reach).await?,
        },
    ))
}

pub async fn edit(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Page> {
    let (page, reach) = visible(&current, id).await?;

    Ok(inertia::render(
        "wiki/Edit",
        props! {
            shell => shell_props(&current).await?,
            page => payload(&page).await?,
            scopes => scopes(&reach).await?,
            channel => page.channel_id,
            title => page.title.clone(),
            backlinks => wiki::backlinks(&reach, &page).await?.len(),
            missing => false,
        },
    ))
}

pub async fn update(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<UpdateWikiPage>,
) -> laravel::Result<Redirect> {
    let (page, _) = visible(&current, id).await?;
    let draft = Draft {
        title: &form.title,
        summary: &form.summary,
        content: form.content.as_deref().unwrap_or_default(),
    };
    refuse_invalid(&draft)?;

    outcome(
        wiki::revise(page.id, &draft, form.base_revision, Writer::Member(current.member.id)).await?,
        |page| format!("Revisão {} gravada.", page.revision),
    )
}

#[laravel::input]
#[validate(authenticated)]
pub struct DestroyWikiPage {
    #[validate(required.message("Recarregue a página e apague de novo."), invalid = "Recarregue a página e apague de novo.")]
    pub base_revision: i32,
}

pub async fn destroy(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<DestroyWikiPage>,
) -> laravel::Result<Redirect> {
    let (page, _) = visible(&current, id).await?;
    if !wiki::destroy(&page, form.base_revision).await? {
        let current = WikiPage::find_or_fail(page.id).await?;
        return Err(InvalidInput::new()
            .with(
                "base_revision",
                format!(
                    "Esta página mudou: agora está na revisão {}. Nada foi apagado; leia a revisão nova antes de apagar.",
                    current.revision
                ),
            )
            .into());
    }
    inertia::flash("notice", format!("Página “{}” apagada.", page.title))?;

    Ok(Redirect::to(match page.channel_id {
        Some(channel) => format!("/workspaces/{}/wiki?channel={channel}", page.workspace_id),
        None => format!("/workspaces/{}/wiki", page.workspace_id),
    }))
}

/// A write that came back: the page with the `notice` of what was done, or the field to show the refusal on.
pub fn outcome(
    result: Result<WikiPage, WriteError>,
    notice: impl FnOnce(&WikiPage) -> String,
) -> laravel::Result<Redirect> {
    match result {
        Ok(page) => {
            inertia::flash("notice", notice(&page))?;
            Ok(redirect_to(&page))
        }
        Err(WriteError::Conflict(page)) => Err(InvalidInput::new()
            .with(
                "base_revision",
                format!(
                    "Esta página mudou enquanto você editava: agora está na revisão {}. Nada foi gravado.",
                    page.revision
                ),
            )
            .into()),
        Err(WriteError::Taken) => Err(taken()),
        Err(WriteError::Invalid(reason)) => Err(InvalidInput::new().with("title", reason).into()),
    }
}

/// The page `id` of this `Workspace`, when its scope is one the `Member` sees.
pub async fn visible(current: &CurrentMember, id: i64) -> laravel::Result<(WikiPage, Reach)> {
    let page = WikiPage::query()
        .filter(WikiPage::id.eq(id) & WikiPage::workspace_id.eq(current.workspace.id))
        .first()
        .await?
        .or_abort(404)?;
    let reach = reach_of(current).await?;
    laravel::abort_unless(reach.holds(page.channel_id), 404)?;

    Ok((page, reach))
}

pub async fn reach_of(current: &CurrentMember) -> laravel::Result<Reach> {
    Reach::of_member(current.workspace.id, current.member.id).await
}

async fn scopes(reach: &Reach) -> laravel::Result<Vec<Value>> {
    let channels = Channel::query()
        .filter(Channel::id.is_in(&reach.channel_ids))
        .order_by(Channel::name)
        .get()
        .await?;

    Ok(channels
        .iter()
        .map(|channel| json!({ "id": channel.id, "name": channel.name, "visibility": channel.visibility }))
        .collect())
}

async fn payload(page: &WikiPage) -> laravel::Result<Value> {
    let channel = match page.channel_id {
        Some(id) => Some(Channel::find_or_fail(id).await?),
        None => None,
    };

    Ok(json!({
        "id": page.id,
        "title": page.title,
        "summary": page.summary,
        "content": page.content,
        "revision": page.revision,
        "channel_id": page.channel_id,
        "channel_name": channel.as_ref().map(|channel| &channel.name),
        "channel_visibility": channel.as_ref().map(|channel| &channel.visibility),
        "updated_at": page.updated_at,
        "revised_by": wiki::current_revision(page).await?.map(|revision| json!({
            "name": revision.author,
            "by_agent": revision.by_agent,
        })),
    }))
}

fn refuse_invalid(draft: &Draft) -> laravel::Result<()> {
    match wiki::check(draft) {
        Ok(()) => Ok(()),
        Err((field, _)) => Err(InvalidInput::new()
            .with(
                field,
                match field {
                    "title" => "O título precisa de 1 a 120 caracteres, com ao menos uma letra ou um número, sem [, ] ou quebra de linha.",
                    "summary" => "O resumo precisa de 1 a 200 caracteres, numa linha só.",
                    _ => "O conteúdo tem no máximo 100.000 bytes, sem o caractere nulo.",
                },
            )
            .into()),
    }
}

fn taken() -> laravel::Error {
    InvalidInput::new()
        .with(
            "title",
            "Já existe uma página com esse título neste escopo. Busque-a na Wiki, ou escolha outro título.",
        )
        .into()
}

fn redirect_to(page: &WikiPage) -> Redirect {
    Redirect::to(format!("/workspaces/{}/wiki/{}", page.workspace_id, page.id))
}
