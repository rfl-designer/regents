use laravel::prelude::*;
use url::form_urlencoded::Serializer;

use crate::actions::wiki;
use crate::http::current_member::CurrentMember;
use crate::http::handlers::wiki_pages::{ScopeQuery, reach_of};

/// Opens the page a `[[Title]]` of a `Message` names: in the `Channel` first, then in the `Workspace`, then in another
/// `Channel` the `Member` sees, or the form that creates it.
pub async fn show(current: CurrentMember, Query(query): Query<ScopeQuery>) -> laravel::Result<Redirect> {
    let reach = reach_of(&current).await?;
    let title = query.title.unwrap_or_default();
    let channel = query.channel.filter(|id| reach.holds(Some(*id)));
    let base = format!("/workspaces/{}/wiki", current.workspace.id);
    let found = wiki::links(&reach, &format!("[[{title}]]"), channel).await?.pop();

    let from = channel.map_or_else(String::new, |channel| format!("?from={channel}"));

    Ok(match found {
        Some(wiki::Link { id: Some(id), .. }) => Redirect::to(format!("{base}/{id}{from}")),
        Some(wiki::Link {
            elsewhere: Some(other), ..
        }) => Redirect::to(format!("{base}/{}{from}", other.id)),
        _ => {
            let mut form = Serializer::new(String::new());
            form.append_pair("title", title.trim());
            if let Some(channel) = channel {
                form.append_pair("channel", &channel.to_string());
            }
            Redirect::to(format!("{base}/create?{}", form.finish()))
        }
    })
}
