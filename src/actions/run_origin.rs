//! The origin `Member` of a `Run` (Spec 4.2, ADR 0016): the `Member` the `Maestro` acts and reads for.

use crate::models::{Agent, Member, Message, Routine, Run, Task};

/// The origin of a `Run` as it enters the queue, in this order: the `Member` who asked for the retry; in a chain, the
/// origin of the `Run` whose reply made the Mention, even when it has none (a chain never changes the origin); the author
/// of the trigger; the creator of the `Routine`; the last `Member` who moved the `Task`. A removed `Member` is none.
pub(crate) async fn origin_at_queue(
    trigger: &Message,
    triggered_by: Option<&Run>,
    task: Option<&Task>,
    routine: Option<&Routine>,
    retried_by: Option<&Member>,
) -> laravel::Result<Option<i64>> {
    let candidate = match (retried_by, triggered_by) {
        (Some(member), _) => Some(member.id),
        (None, Some(run)) => run.origin_member_id,
        (None, None) => trigger
            .member_id
            .or(routine.map(|routine| routine.editor_member_id.unwrap_or(routine.creator_member_id)))
            .or(task.and_then(|task| task.moved_by_member_id)),
    };

    active(candidate).await
}

/// The origin `Member` of the `Run`, when it is still in the `Workspace`.
pub async fn origin_member(run: &Run) -> laravel::Result<Option<Member>> {
    match run.origin_member_id {
        Some(id) => Ok(Member::query()
            .filter(Member::id.eq(id) & Member::removed_at.is_null())
            .first()
            .await?),
        None => Ok(None),
    }
}

/// The key of the `Session` of the `Run` in its scope: the origin `Member` for the `Maestro`, or 0 with no origin (also
/// a removed `Member`). Every other `Agent` has only the `Session` 0.
pub(crate) async fn session_key(run: &Run, agent: &Agent) -> laravel::Result<i64> {
    if !agent.is_maestro {
        return Ok(0);
    }

    Ok(origin_member(run).await?.map_or(0, |member| member.id))
}

async fn active(member_id: Option<i64>) -> laravel::Result<Option<i64>> {
    let Some(id) = member_id else {
        return Ok(None);
    };
    let found = Member::query()
        .filter(Member::id.eq(id) & Member::removed_at.is_null())
        .exists()
        .await?;

    Ok(found.then_some(id))
}
