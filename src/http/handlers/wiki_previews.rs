use laravel::prelude::*;
use serde_json::{Value, json};

use crate::actions::wiki;
use crate::http::current_member::CurrentMember;
use crate::http::handlers::wiki_pages::reach_of;

#[laravel::input]
#[validate(authenticated)]
pub struct StorePreview {
    pub content: Option<String>,
    pub channel_id: Option<i64>,
}

/// The pages the `[[Title]]`s of a draft open, so the editor shows the draft as the page will read before it is saved.
pub async fn store(current: CurrentMember, Valid(form): Valid<StorePreview>) -> laravel::Result<Json<Value>> {
    let reach = reach_of(&current).await?;
    let channel = form.channel_id.filter(|id| reach.holds(Some(*id)));
    let content = form.content.unwrap_or_default();
    laravel::abort_unless(content.len() <= wiki::CONTENT_LIMIT, 422)?;

    Ok(Json(json!({ "links": wiki::links(&reach, &content, channel).await? })))
}
