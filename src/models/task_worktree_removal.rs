use laravel::model::model;
use laravel::time::Timestamp;

/// A pending request that one `Device` removes the `TaskWorktrees` of a `Task`. It lives until the `Device` answers for
/// the current `generation` with nothing `busy` or unchecked.
#[model]
pub struct TaskWorktreeRemoval {
    pub id: i64,
    pub task_id: i64,
    pub device_id: i64,
    /// Grows with each trigger on the same request, so a late answer to an older request does not end the new one.
    #[default]
    pub generation: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
