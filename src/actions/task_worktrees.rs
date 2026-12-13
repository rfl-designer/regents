use std::collections::BTreeSet;

use laravel::db;
use regents_protocol::channel::{KeptReason, KeptWorktree, ServerMessage};

use crate::actions::{messages, tasks};
use crate::models::{BoardColumn, ColumnKind, Device, KeptItem, KeptWhy, Notice, Run, Task, TaskWorktreeRemoval};
use crate::services::device_hub::DeviceHub;

/// The `Task` entered `to`: when no `Column` of the `Board` comes after it, each `Device` that ran the `Task` is asked to
/// remove its `TaskWorktrees`.
pub(crate) async fn after_entry(task: &Task, to: &BoardColumn) -> laravel::Result<()> {
    if is_last(to).await? {
        request(task).await?;
    }

    Ok(())
}

/// A `Run` ended: the request goes again when its `Task` is in the last `Column`, because the `Run` may have kept a
/// `TaskWorktree` busy.
pub(crate) async fn after_run(run: &Run) -> laravel::Result<()> {
    if run.device_id.is_none() {
        return Ok(());
    }
    let Some(task) = tasks::of_channel(run.channel_id).await? else {
        return Ok(());
    };
    if is_last(&BoardColumn::find_or_fail(task.column_id).await?).await? {
        request(&task).await?;
    }

    Ok(())
}

/// A `Board` with one `Column` has no end of the work: every `Run` would drop the worktree and the next would start over.
/// The InteractivePlan, where the work did not start yet, does not count before it.
async fn is_last(column: &BoardColumn) -> laravel::Result<bool> {
    let after = BoardColumn::query()
        .filter(BoardColumn::board_id.eq(column.board_id) & BoardColumn::position.gt(column.position))
        .exists()
        .await?;
    let before = BoardColumn::query()
        .filter(
            BoardColumn::board_id.eq(column.board_id)
                & BoardColumn::position.lt(column.position)
                & BoardColumn::kind.ne(ColumnKind::InteractivePlan),
        )
        .exists()
        .await?;

    Ok(!after && before)
}

/// One pending request for each `Device` of the `Runs` of `task`. A request that exists gets one more generation. The
/// daemons that are online and know the protocol hear it now; the others hear it when they connect.
async fn request(task: &Task) -> laravel::Result<()> {
    let runs = Run::query()
        .filter(Run::channel_id.eq(task.channel_id) & Run::device_id.is_not_null())
        .get()
        .await?;
    let device_ids: BTreeSet<i64> = runs.iter().filter_map(|run| run.device_id).collect();
    if device_ids.is_empty() {
        return Ok(());
    }

    let hub = laravel::resolve::<DeviceHub>().await?;
    let now: laravel::time::Timestamp = laravel::now().into();
    for device_id in device_ids {
        let task_id = task.id;
        let generation = db::query!(
            "INSERT INTO task_worktree_removals (task_id, device_id, generation, created_at, updated_at)
             VALUES ({task_id}, {device_id}, 1, {now}, {now})
             ON CONFLICT (task_id, device_id)
             DO UPDATE SET generation = task_worktree_removals.generation + 1, updated_at = {now}
             RETURNING generation"
        )
        .scalar::<i32>()
        .await?;
        let Some(generation) = generation else { continue };
        if Device::find(device_id)
            .await?
            .is_some_and(|device| device.knows_task_worktrees())
        {
            hub.send(device_id, ServerMessage::WorktreeRemove { task_id, generation });
        }
    }

    Ok(())
}

/// The daemon connected: it hears every request still pending for it.
pub async fn send_pending(device_id: i64) -> laravel::Result<()> {
    if !Device::find_or_fail(device_id).await?.knows_task_worktrees() {
        return Ok(());
    }
    let hub = laravel::resolve::<DeviceHub>().await?;
    let removals = TaskWorktreeRemoval::query()
        .filter(TaskWorktreeRemoval::device_id.eq(device_id))
        .order_by(TaskWorktreeRemoval::id)
        .get()
        .await?;
    for removal in removals {
        // A `Task` that left the last `Column` since the request is active again: its worktree stays.
        let Some(task) = Task::find(removal.task_id).await? else {
            continue;
        };
        if !is_last(&BoardColumn::find_or_fail(task.column_id).await?).await? {
            continue;
        }
        hub.send(
            device_id,
            ServerMessage::WorktreeRemove {
                task_id: removal.task_id,
                generation: removal.generation,
            },
        );
    }

    Ok(())
}

/// The `Device` says what it kept. The `Thread` hears each worktree that stayed for work or for doubt; the request ends
/// only when this answer is for its current generation and nothing is busy or of a reason this server does not know. An
/// `unchecked` item is told once and ends the request: asking again would only repeat the same notice.
pub async fn answered(device: &Device, task_id: i64, generation: i32, kept: Vec<KeptWorktree>) -> laravel::Result<()> {
    db::transaction(async |_| {
        let Some(task) = Task::find(task_id).await? else {
            tracing::warn!(
                task_id,
                device_id = device.id,
                "a worktree removal for a Task that does not exist"
            );
            return Ok(());
        };
        let mut thread = messages::lock(task.channel_id).await?;
        let asked = TaskWorktreeRemoval::query()
            .filter(TaskWorktreeRemoval::task_id.eq(task_id) & TaskWorktreeRemoval::device_id.eq(device.id))
            .exists()
            .await?;
        if !asked {
            tracing::warn!(
                task_id,
                device_id = device.id,
                "a worktree removal that nobody asked for"
            );
            return Ok(());
        }

        let items: Vec<KeptItem> = kept
            .iter()
            .filter_map(|item| {
                let why = match item.reason {
                    KeptReason::Dirty => KeptWhy::Dirty,
                    KeptReason::Unpushed => KeptWhy::Unpushed,
                    KeptReason::Unchecked => KeptWhy::Unchecked,
                    KeptReason::Nested => KeptWhy::Nested,
                    KeptReason::Busy | KeptReason::Unknown => return None,
                };
                Some(KeptItem {
                    repository: item.repository.clone(),
                    why,
                })
            })
            .collect();
        if !items.is_empty() {
            let notice = Notice::TaskWorktreeKept {
                device: device.name.clone(),
                kept: items,
            };
            messages::notice(&mut thread, &notice).await?;
        }

        let unfinished = kept
            .iter()
            .any(|item| matches!(item.reason, KeptReason::Busy | KeptReason::Unknown));
        if !unfinished {
            let device_id = device.id;
            db::query!(
                "DELETE FROM task_worktree_removals
                 WHERE task_id = {task_id} AND device_id = {device_id} AND generation = {generation}"
            )
            .update()
            .await?;
        }

        Ok(())
    })
    .await
}
