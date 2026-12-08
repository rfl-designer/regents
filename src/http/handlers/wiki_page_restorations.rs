use laravel::prelude::*;

use crate::actions::wiki::{self, Writer};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::wiki_pages::{outcome, visible};
use crate::models::WikiPageRevision;

#[laravel::input]
#[validate(authenticated)]
pub struct StoreRestoration {
    #[validate(required.message("Escolha uma revisão da lista."), invalid = "Escolha uma revisão da lista.")]
    pub revision: i32,
    #[validate(required.message("Recarregue a página e grave de novo."), invalid = "Recarregue a página e grave de novo.")]
    pub base_revision: i32,
}

/// Writes an old revision again as the newest one.
pub async fn store(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<StoreRestoration>,
) -> laravel::Result<Redirect> {
    let (page, _) = visible(&current, id).await?;
    let revision = WikiPageRevision::query()
        .filter(WikiPageRevision::wiki_page_id.eq(page.id) & WikiPageRevision::revision.eq(form.revision))
        .first()
        .await?
        .or_abort(404)?;

    outcome(
        wiki::restore(&page, &revision, form.base_revision, Writer::Member(current.member.id)).await?,
        |page| format!("Revisão {} restaurada como revisão {}.", form.revision, page.revision),
    )
}
