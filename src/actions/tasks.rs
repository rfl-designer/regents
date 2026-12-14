//! A `Task` and what moves it. Every change holds the lock of the `Channel` of the `Board` and of the `Thread` of the
//! `Task`, in this order, which is the order every `Message` takes.

use laravel::db::{self, AnyTransaction, Json};
use laravel::model::{create, update};
use serde::Serialize;

use crate::actions::approvals::pending_count;
use crate::actions::boards::columns_of;
use crate::actions::interactive_plans;
use crate::actions::mentions;
use crate::actions::message_pushes::schedule_pushes;
use crate::actions::messages::{lock, recipient_user_ids};
use crate::actions::runs::{dispatch, enqueue, stop_for_task, stop_in_daemons};
use crate::actions::task_worktrees;
use crate::events::{BoardUpdated, MessageCreated};
use crate::models::{
    Agent, AgentChannelParticipant, Author, Board, BoardColumn, Channel, ChannelVisibility, ColumnKind,
    ConversationKind, ConversationRef, Device, DeviceGrant, DeviceState, Facts, Held, InterviewStyle, Locale, Member,
    Message, MessagePayload, Notice, Run, RunCause, RunStatus, Signal, Task, TaskMove, User, can_configure, handoff,
};

#[derive(Debug, thiserror::Error)]
pub enum TaskError {
    #[error("A Task já está nesta coluna.")]
    SameColumn,
    #[error("A Task não está numa coluna de revisão.")]
    NotInReview,
    #[error("Configure o destino desta coluna para aprovar.")]
    NoDestination,
    #[error("Escolha uma coluna pela qual a Task já passou.")]
    NotOnThePath,
    #[error("Escreva a instrução para quem vai receber a Task.")]
    NoInstruction,
    #[error("{0}")]
    Database(laravel::Error),
}

// `laravel::Error` isn't a `std::error::Error`, so thiserror's `#[from]` can't derive this.
impl From<laravel::Error> for TaskError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

pub enum Review {
    Approve,
    Reject { column_id: i64, instruction: String },
}

/// Who writes in the `Thread` of a `Task`.
enum Writer<'a> {
    Member(&'a Member),
    Agent(&'a Agent),
}

/// A new `Task` with its `Thread`. In the `Column` of an `Agent`, its `Run` starts at once. `style` names the
/// `InterviewStyle` of the `Quadro` in the InteractivePlan; elsewhere it is ignored.
pub async fn create_task(
    member: &Member,
    channel: &Channel,
    column: &BoardColumn,
    title: &str,
    description: &str,
    style: Option<InterviewStyle>,
) -> laravel::Result<Task> {
    let (task, device) = db::transaction(async |tx| {
        let root = lock(channel.id).await?;
        let column = BoardColumn::find_or_fail(column.id).await?;
        let (mut task, mut thread) = open(&root, &column, title, description).await?;
        update!(task {
            moved_by_member_id: Some(member.id)
        })
        .await?;
        if column.kind == ColumnKind::InteractivePlan {
            interactive_plans::on_entry(&task, style).await?;
        }
        let (body, notice) = creation_text(&column, description);
        let trigger = post(tx, &mut thread, Writer::Member(member), &body, notice).await?;
        let device = start(tx, &task, &column, &mut thread, &trigger).await?;
        publish(&root).await?;

        Ok((task, device))
    })
    .await?;
    run_on(device).await;

    Ok(task)
}

/// The `create_task` of an `Agent`: only in a passive `Column`, so it starts no `Run`. The caller holds the lock of `root`.
/// `moved_by` is the origin `Member` of a `Run` of the `Maestro`, who asked for the `Task`; `None` for other `Agent`s.
pub(crate) async fn create_from_agent(
    tx: &mut AnyTransaction<'_>,
    agent: &Agent,
    root: &Channel,
    column: &BoardColumn,
    title: &str,
    description: &str,
    moved_by: Option<i64>,
) -> laravel::Result<Task> {
    let (mut task, mut thread) = open(root, column, title, description).await?;
    if moved_by.is_some() {
        update!(task {
            moved_by_member_id: moved_by
        })
        .await?;
    }
    let (body, notice) = creation_text(column, description);
    post(tx, &mut thread, Writer::Agent(agent), &body, notice).await?;
    publish(root).await?;

    Ok(task)
}

/// The first `Message` of a `Task`: its description, or, with none, Regents saying that it was created.
fn creation_text(column: &BoardColumn, description: &str) -> (String, Option<Notice>) {
    match description.trim() {
        "" => {
            let notice = Notice::TaskCreated {
                to: column.name.clone(),
            };
            (notice.text(Locale::PtBr), Some(notice))
        }
        text => (text.to_owned(), None),
    }
}

async fn open(
    root: &Channel,
    column: &BoardColumn,
    title: &str,
    description: &str,
) -> laravel::Result<(Task, Channel)> {
    let thread = create!(Channel {
        workspace_id: root.workspace_id,
        name: format!("task:{}", laravel::str::uuid()),
        visibility: ChannelVisibility::Private,
        kind: ConversationKind::Thread,
        root_channel_id: root.id,
    })
    .await?;
    let task = create!(Task {
        board_id: column.board_id,
        column_id: column.id,
        channel_id: thread.id,
        title: title.trim(),
        description: description.trim(),
    })
    .await?;

    Ok((task, thread))
}

/// A person moves the `Task`. `style` names the `InterviewStyle` of the `Quadro` when `column_id` is the InteractivePlan.
pub async fn move_task(
    member: &Member,
    task: &Task,
    column_id: i64,
    style: Option<InterviewStyle>,
) -> Result<(), TaskError> {
    act(task, async |tx, root, thread, task| {
        if task.column_id == column_id {
            return Ok(Err(TaskError::SameColumn));
        }
        let to = column_of(task.board_id, column_id).await?;
        let notice = Notice::TaskMoved { to: to.name.clone() };

        Ok(Ok(leave_to(tx, member, root, thread, task, &to, notice, style).await?))
    })
    .await
}

/// A person decides a `Task` in a review `Column`.
pub async fn review_task(member: &Member, task: &Task, review: Review) -> Result<(), TaskError> {
    act(task, async |tx, root, thread, task| {
        let column = BoardColumn::find_or_fail(task.column_id).await?;
        if column.kind != ColumnKind::Review {
            return Ok(Err(TaskError::NotInReview));
        }
        let (to, notice) = match &review {
            Review::Approve => {
                let Some(next) = column.next_column_id else {
                    return Ok(Err(TaskError::NoDestination));
                };
                let to = column_of(task.board_id, next).await?;
                let notice = Notice::TaskApproved { to: to.name.clone() };
                (to, notice)
            }
            Review::Reject { column_id, instruction } => {
                if instruction.trim().is_empty() {
                    return Ok(Err(TaskError::NoInstruction));
                }
                if !path(task).await?.contains(column_id) {
                    return Ok(Err(TaskError::NotOnThePath));
                }
                let to = column_of(task.board_id, *column_id).await?;
                let notice = Notice::TaskReturned {
                    to: to.name.clone(),
                    instruction: instruction.trim().to_owned(),
                };
                (to, notice)
            }
        };

        Ok(Ok(leave_to(tx, member, root, thread, task, &to, notice, None).await?))
    })
    .await
}

/// Cancels the `Run` of the `Task` and blocks its triggers until someone resumes it.
pub async fn pause_task(member: &Member, task: &Task) -> Result<(), TaskError> {
    act(task, async |tx, _, thread, task| {
        if task.paused_at.is_none() {
            update!(task {
                paused_at: laravel::now(),
                handoffs: 0
            })
            .await?;
            let stopped = stop_for_task(thread.id, RunCause::TaskPaused).await?;
            stop_in_daemons(tx, &stopped).await?;
            post_notice(tx, thread, Writer::Member(member), Notice::TaskPaused).await?;
        }

        Ok(Ok(None))
    })
    .await
}

/// Takes the pause off and asks the `Agent` of the `Column` again, unless one of its `Run`s is already on the way.
pub async fn resume_task(member: &Member, task: &Task) -> Result<(), TaskError> {
    act(task, async |tx, _, thread, task| {
        let was_paused = task.paused_at.is_some();
        update!(task {
            paused_at: None::<laravel::time::Timestamp>,
            handoffs: 0
        })
        .await?;
        let column = BoardColumn::find_or_fail(task.column_id).await?;
        let on_the_way = Run::query()
            .filter(Run::channel_id.eq(thread.id) & Run::status.is_in([RunStatus::Queued, RunStatus::Running]))
            .exists()
            .await?;
        if on_the_way || (!was_paused && !column.kind.runs_agent()) {
            return Ok(Ok(None));
        }
        let notice = match was_paused {
            true => Notice::TaskResumed,
            false => Notice::TaskMoreRound,
        };
        let trigger = post_notice(tx, thread, Writer::Member(member), notice).await?;

        Ok(Ok(start(tx, task, &column, thread, &trigger).await?))
    })
    .await
}

/// Runs `change` with the locks of the `Task`, then tells the `Board` and starts what it queued.
async fn act(
    task: &Task,
    change: impl AsyncFnOnce(
        &mut AnyTransaction<'_>,
        &Channel,
        &mut Channel,
        &mut Task,
    ) -> laravel::Result<Result<Option<i64>, TaskError>>,
) -> Result<(), TaskError> {
    let root_id = Channel::find_or_fail(task.channel_id).await?.root_id();
    let device = db::transaction(async |tx| {
        let root = lock(root_id).await?;
        let mut thread = lock(task.channel_id).await?;
        let mut task = Task::find_or_fail(task.id).await?;
        let outcome = change(tx, &root, &mut thread, &mut task).await?;
        if outcome.is_ok() {
            publish(&root).await?;
        }

        Ok(outcome)
    })
    .await??;
    run_on(device).await;

    Ok(())
}

async fn run_on(device: Option<i64>) {
    // The change is committed: a `Device` that can't be dispatched now starts its `Run` on the next dispatch.
    if let Some(device_id) = device
        && let Err(error) = dispatch(device_id).await
    {
        tracing::error!(%error, device_id, "couldn't dispatch the Runs of the Device");
    }
}

#[allow(clippy::too_many_arguments)]
async fn leave_to(
    tx: &mut AnyTransaction<'_>,
    member: &Member,
    root: &Channel,
    thread: &mut Channel,
    task: &mut Task,
    to: &BoardColumn,
    notice: Notice,
    style: Option<InterviewStyle>,
) -> laravel::Result<Option<i64>> {
    update!(task {
        handoffs: 0,
        moved_by_member_id: Some(member.id)
    })
    .await?;
    let trigger = post_notice(tx, thread, Writer::Member(member), notice).await?;
    tracing::debug!(
        task_id = task.id,
        channel_id = root.id,
        to = to.id,
        "a person moved the Task"
    );

    enter(tx, task, to, thread, &trigger, style).await
}

/// Puts the `Task` in `to`: the `Run`s of the entry it leaves stop, and the `Column` asks for what it asks. Every entry
/// in the InteractivePlan opens its `Quadro`, with `style` when one is given.
async fn enter(
    tx: &mut AnyTransaction<'_>,
    task: &mut Task,
    to: &BoardColumn,
    thread: &mut Channel,
    trigger: &Message,
    style: Option<InterviewStyle>,
) -> laravel::Result<Option<i64>> {
    let from = task.column_id;
    let stopped = stop_for_task(thread.id, RunCause::TaskMoved).await?;
    stop_in_daemons(tx, &stopped).await?;
    update!(task {
        column_id: to.id,
        entry: task.entry + 1
    })
    .await?;
    create!(TaskMove {
        task_id: task.id,
        from_column_id: from,
        to_column_id: to.id,
    })
    .await?;
    task_worktrees::after_entry(task, to).await?;
    if to.kind == ColumnKind::InteractivePlan {
        interactive_plans::on_entry(task, style).await?;
    }

    start(tx, task, to, thread, trigger).await
}

/// Queues the `Run` that the `Column` of the `Task` asks for, when it has an `Agent` that is in the `Channel`.
async fn start(
    tx: &mut AnyTransaction<'_>,
    task: &Task,
    column: &BoardColumn,
    thread: &mut Channel,
    trigger: &Message,
) -> laravel::Result<Option<i64>> {
    if !column.kind.runs_agent() || task.paused_at.is_some() {
        return Ok(None);
    }
    let Some(agent) = invited(thread.root_id(), column.agent_id).await? else {
        return Ok(None);
    };

    enqueue(tx, trigger, &agent, thread, None).await
}

async fn invited(root_id: i64, agent_id: Option<i64>) -> laravel::Result<Option<Agent>> {
    let Some(agent_id) = agent_id else { return Ok(None) };
    let inside = AgentChannelParticipant::query()
        .filter(AgentChannelParticipant::channel_id.eq(root_id) & AgentChannelParticipant::agent_id.eq(agent_id))
        .exists()
        .await?;

    Ok(match inside {
        true => Some(Agent::find_or_fail(agent_id).await?),
        false => None,
    })
}

/// Applies the `Handoff` that a completed `Run` asks for. The caller holds the locks of `lock_chain`. Returns the `Device`
/// to dispatch after the commit.
pub(crate) async fn finish(
    tx: &mut AnyTransaction<'_>,
    run: &Run,
    thread: &mut Channel,
) -> laravel::Result<Option<i64>> {
    let Some((mut task, column)) = of_thread(thread).await? else {
        return Ok(None);
    };
    let board = Board::find_or_fail(task.board_id).await?;
    let waiting_run = Run::query()
        .filter(Run::channel_id.eq(thread.id) & Run::agent_id.eq(run.agent_id) & Run::status.eq(RunStatus::Queued))
        .exists()
        .await?;
    let decided = handoff(Facts {
        signal: run.signal,
        run_agent_id: run.agent_id,
        column_agent_id: column.agent_id,
        run_entry: run.task_entry,
        task_entry: task.entry,
        paused: task.paused_at.is_some(),
        waiting_run,
        handoffs: task.handoffs,
        limit: board.handoff_limit,
        next: column.next_column_id,
        origin: origin(&task).await?,
    });
    let destination = match decided {
        Ok(destination) => destination,
        Err(held) => {
            if held != Held::Stale {
                publish(&Channel::find_or_fail(thread.root_id()).await?).await?;
            }

            return Ok(None);
        }
    };

    let to = column_of(task.board_id, destination).await?;
    if column.kind == ColumnKind::InteractivePlan && run.signal == Some(Signal::Complete) {
        // The DecisionDocument can go after `complete_task`: without it the Task stays in the Column.
        if !interactive_plans::documented(&task).await? {
            publish(&Channel::find_or_fail(thread.root_id()).await?).await?;
            return Ok(None);
        }
        interactive_plans::close(task.id).await?;
    }
    let agent = Agent::find_or_fail(run.agent_id).await?;
    let note = run.signal_note.as_deref().unwrap_or_default().trim().to_owned();
    let notice = match run.signal {
        Some(Signal::Reject) => Notice::TaskStepReturned {
            to: to.name.clone(),
            note,
        },
        _ => Notice::TaskStepDone {
            to: to.name.clone(),
            note,
        },
    };
    update!(task {
        handoffs: task.handoffs + 1
    })
    .await?;
    let trigger = post_notice(tx, thread, Writer::Agent(&agent), notice).await?;
    let device = enter(tx, &mut task, &to, thread, &trigger, None).await?;
    publish(&Channel::find_or_fail(thread.root_id()).await?).await?;

    Ok(device)
}

/// A text that Regents writes for `member` in the `Thread` of a `Task`. Starts no `Run`. The caller holds the lock of
/// the `Thread`.
pub(crate) async fn post_member_notice(
    tx: &mut AnyTransaction<'_>,
    thread: &mut Channel,
    member: &Member,
    notice: Notice,
) -> laravel::Result<Message> {
    post_notice(tx, thread, Writer::Member(member), notice).await
}

/// [`post`] for a text that Regents writes: the `Message` keeps its kind and values.
async fn post_notice(
    tx: &mut AnyTransaction<'_>,
    thread: &mut Channel,
    writer: Writer<'_>,
    notice: Notice,
) -> laravel::Result<Message> {
    let body = notice.text(Locale::PtBr);

    post(tx, thread, writer, &body, Some(notice)).await
}

/// Appends a `Message` to the `Thread` of a `Task`. The caller holds the lock of the `Thread`.
async fn post(
    tx: &mut AnyTransaction<'_>,
    thread: &mut Channel,
    writer: Writer<'_>,
    body: &str,
    notice: Option<Notice>,
) -> laravel::Result<Message> {
    let notice = notice.map(Json);
    let sequence = thread.last_sequence + 1;
    update!(thread {
        last_sequence: sequence
    })
    .await?;
    let (message, author) = match writer {
        Writer::Member(member) => {
            let message = create!(Message {
                channel_id: thread.id,
                member_id: member.id,
                sequence,
                body,
                notice: notice,
                client_id: laravel::str::uuid(),
            })
            .await?;
            mentions::record(message.id, body).await?;
            let name = User::find_or_fail(member.user_id).await?.name;

            (message, Author::member(member, &name))
        }
        Writer::Agent(agent) => {
            let message = create!(Message {
                channel_id: thread.id,
                agent_id: agent.id,
                sequence,
                body,
                notice: notice,
            })
            .await?;
            mentions::record(message.id, body).await?;

            (message, Author::agent(agent))
        }
    };
    schedule_pushes(&message).await?;
    let approvals = message.agent_id.map(|_| Vec::new());
    let created = MessageCreated {
        workspace_id: thread.workspace_id,
        payload: MessagePayload::new(&message, author, None, approvals, 0, ConversationRef::of(thread).await?),
        recipient_user_ids: recipient_user_ids(thread.id).await?,
    };
    tx.after_commit(|| async move { created.dispatch().await }).await?;

    Ok(message)
}

pub(crate) async fn of_channel(channel_id: i64) -> laravel::Result<Option<Task>> {
    Task::query().filter(Task::channel_id.eq(channel_id)).first().await
}

/// The `Task` of the `Thread` and its `Column`; `None` for any other conversation.
pub(crate) async fn of_thread(conversation: &Channel) -> laravel::Result<Option<(Task, BoardColumn)>> {
    if !conversation.is_task_thread() {
        return Ok(None);
    }
    let Some(task) = of_channel(conversation.id).await? else {
        return Ok(None);
    };
    let column = BoardColumn::find_or_fail(task.column_id).await?;

    Ok(Some((task, column)))
}

/// The `Agent` that a `Message` without a mention reaches in the `Thread` of a `Task`.
pub(crate) async fn column_agent(root: &Channel, conversation: &Channel) -> laravel::Result<Option<Agent>> {
    match of_thread(conversation).await? {
        Some((_, column)) if column.kind.runs_agent() => invited(root.id, column.agent_id).await,
        _ => Ok(None),
    }
}

/// The `Agent`s of every `Column` of the `Board` of this `Task`, to lock them before a `Handoff`.
pub(crate) async fn column_agent_ids(conversation: &Channel) -> laravel::Result<Vec<i64>> {
    let Some((task, _)) = of_thread(conversation).await? else {
        return Ok(Vec::new());
    };

    Ok(columns_of(task.board_id)
        .await?
        .into_iter()
        .filter_map(|column| column.agent_id)
        .collect())
}

/// A person spoke in the `Thread`: the `Handoff` count of the `Task` starts again.
pub(crate) async fn acted(conversation: &Channel) -> laravel::Result<()> {
    let Some((mut task, _)) = of_thread(conversation).await? else {
        return Ok(());
    };
    update!(task { handoffs: 0 }).await?;

    publish_thread(conversation.id).await
}

/// The `Column` the `Task` most recently came from.
pub(crate) async fn origin(task: &Task) -> laravel::Result<Option<i64>> {
    Ok(TaskMove::query()
        .filter(TaskMove::task_id.eq(task.id))
        .order_by(TaskMove::id.desc())
        .first()
        .await?
        .and_then(|moved| moved.from_column_id))
}

/// The `Column`s the `Task` has been in, without the current one, the latest origin first.
pub async fn path(task: &Task) -> laravel::Result<Vec<i64>> {
    let moves = TaskMove::query()
        .filter(TaskMove::task_id.eq(task.id))
        .order_by(TaskMove::id.desc())
        .get()
        .await?;
    let mut seen = Vec::new();
    for column_id in moves
        .iter()
        .flat_map(|moved| [moved.from_column_id, moved.to_column_id])
        .flatten()
    {
        if column_id != task.column_id && !seen.contains(&column_id) {
            seen.push(column_id);
        }
    }
    // The latest origin leads, whatever the order of the pairs.
    if let Some(origin) = moves.first().and_then(|moved| moved.from_column_id)
        && let Some(index) = seen.iter().position(|id| *id == origin)
    {
        seen[..=index].rotate_right(1);
    }

    Ok(seen)
}

async fn column_of(board_id: i64, column_id: i64) -> laravel::Result<BoardColumn> {
    BoardColumn::query()
        .filter(BoardColumn::id.eq(column_id) & BoardColumn::board_id.eq(board_id))
        .first_or_fail()
        .await
}

/// Tells who reads the `Channel` that its `Board` changed. Inside a transaction, the event waits for the commit.
pub(crate) async fn publish(channel: &Channel) -> laravel::Result<()> {
    BoardUpdated {
        workspace_id: channel.workspace_id,
        channel_id: channel.id,
        recipient_user_ids: recipient_user_ids(channel.id).await?,
    }
    .dispatch()
    .await
}

pub(crate) async fn publish_thread(thread_id: i64) -> laravel::Result<()> {
    publish(&Channel::find_or_fail(Channel::find_or_fail(thread_id).await?.root_id()).await?).await
}

/// What a `Task` is doing, for its card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    /// In a passive `Column`.
    Idle,
    Paused,
    Review,
    Queued,
    /// Queued, and its `Agent` is paused, without a `DeviceGrant` or on an offline `Device`.
    Blocked,
    Running,
    Approval,
    NoSignal,
    NoDestination,
    Limit,
    /// The `Agent` signalled when the `Task` could not move, and now it could: a `Handoff` is not applied twice.
    Held,
    Failed,
    Stopped,
    /// An `Agent` sent it back to a `Column` of a person, or a passive one: it must not look approved or finished.
    Rejected,
    /// The `Column` has no `Agent` in the `Channel`, or nobody asked it yet.
    NotStarted,
}

impl TaskState {
    /// A person has to act for the `Task` to move again.
    pub fn waits_for_a_person(self) -> bool {
        !matches!(
            self,
            Self::Idle | Self::Queued | Self::Blocked | Self::Running | Self::Approval | Self::Paused
        )
    }
}

/// Derived from the `Column` and from the latest `Run` of its `Agent` in this entry: nothing of it is stored.
pub async fn state_of(task: &Task, column: &BoardColumn, limit: i32) -> laravel::Result<TaskState> {
    if task.paused_at.is_some() {
        return Ok(TaskState::Paused);
    }
    match column.kind {
        // Wherever no `Run` starts, a rejection would otherwise look like any other arrival.
        ColumnKind::Passive | ColumnKind::Review if rejected_into(task).await? => return Ok(TaskState::Rejected),
        ColumnKind::Passive => return Ok(TaskState::Idle),
        ColumnKind::Review => return Ok(TaskState::Review),
        ColumnKind::Agent | ColumnKind::InteractivePlan => {}
    }
    let Some(agent_id) = column.agent_id else {
        return Ok(TaskState::NotStarted);
    };
    let Some(run) = Run::query()
        .filter(Run::channel_id.eq(task.channel_id) & Run::agent_id.eq(agent_id) & Run::task_entry.eq(task.entry))
        .order_by(Run::id.desc())
        .first()
        .await?
    else {
        return Ok(TaskState::NotStarted);
    };

    Ok(match run.status {
        RunStatus::Queued => match unavailable(agent_id).await? {
            true => TaskState::Blocked,
            false => TaskState::Queued,
        },
        RunStatus::Running if pending_count(run.id).await? > 0 => TaskState::Approval,
        RunStatus::Running => TaskState::Running,
        RunStatus::Failed | RunStatus::Interrupted => TaskState::Failed,
        RunStatus::Stopped => TaskState::Stopped,
        RunStatus::Completed => match run.signal {
            None => TaskState::NoSignal,
            Some(Signal::Complete) if column.next_column_id.is_none() => TaskState::NoDestination,
            Some(Signal::Reject) if origin(task).await?.is_none() => TaskState::NoDestination,
            Some(_) if task.handoffs >= limit => TaskState::Limit,
            Some(_) => TaskState::Held,
        },
    })
}

/// A `Handoff` of `reject_task` brought the `Task` here, and no person acted since: that would zero `handoffs`.
async fn rejected_into(task: &Task) -> laravel::Result<bool> {
    if task.handoffs == 0 {
        return Ok(false);
    }

    Run::query()
        .filter(
            Run::channel_id.eq(task.channel_id)
                & Run::task_entry.eq(task.entry - 1)
                & Run::signal.eq(Signal::Reject)
                & Run::status.eq(RunStatus::Completed),
        )
        .exists()
        .await
}

async fn unavailable(agent_id: i64) -> laravel::Result<bool> {
    let agent = Agent::find_or_fail(agent_id).await?;
    let Some(grant_id) = agent.device_grant_id else {
        return Ok(true);
    };
    let grant = DeviceGrant::find_or_fail(grant_id).await?;
    let device = Device::find_or_fail(grant.device_id).await?;

    Ok(agent.is_paused() || grant.revoked_at.is_some() || device.state != DeviceState::Online)
}

/// The `Board` as the page of its `Channel` shows it.
#[derive(Serialize)]
pub struct BoardPayload {
    pub id: i64,
    pub channel_id: i64,
    pub handoff_limit: i32,
    pub can_configure: bool,
    pub columns: Vec<ColumnPayload>,
    pub tasks: Vec<TaskPayload>,
}

#[derive(Serialize)]
pub struct ColumnPayload {
    pub id: i64,
    pub name: String,
    pub kind: ColumnKind,
    pub agent_id: Option<i64>,
    pub instruction: Option<String>,
    pub next_column_id: Option<i64>,
}

#[derive(Serialize)]
pub struct TaskPayload {
    pub id: i64,
    pub column_id: i64,
    pub title: String,
    pub description: String,
    pub state: TaskState,
    pub paused: bool,
    pub handoffs: i32,
    pub thread_id: i64,
    /// Where a reviewer may send it back, the latest origin first.
    pub path: Vec<i64>,
}

impl BoardPayload {
    // shortcut: a few queries for each `Task`; join them when a `Board` holds hundreds of `Task`s.
    pub async fn of(channel: &Channel, viewer: &Member) -> laravel::Result<Option<Self>> {
        let Some(board) = Board::query().filter(Board::channel_id.eq(channel.id)).first().await? else {
            return Ok(None);
        };
        let columns = columns_of(board.id).await?;
        let mut tasks = Vec::new();
        for task in Task::query()
            .filter(Task::board_id.eq(board.id))
            .order_by(Task::updated_at.desc())
            .order_by(Task::id.desc())
            .get()
            .await?
        {
            let Some(column) = columns.iter().find(|column| column.id == task.column_id) else {
                continue;
            };
            tasks.push(TaskPayload {
                state: state_of(&task, column, board.handoff_limit).await?,
                path: path(&task).await?,
                thread_id: task.channel_id,
                id: task.id,
                column_id: task.column_id,
                paused: task.paused_at.is_some(),
                handoffs: task.handoffs,
                title: task.title,
                description: task.description,
            });
        }

        Ok(Some(Self {
            id: board.id,
            channel_id: channel.id,
            handoff_limit: board.handoff_limit,
            can_configure: can_configure(viewer, channel),
            columns: columns
                .into_iter()
                .map(|column| ColumnPayload {
                    id: column.id,
                    name: column.name,
                    kind: column.kind,
                    agent_id: column.agent_id,
                    instruction: column.instruction,
                    next_column_id: column.next_column_id,
                })
                .collect(),
            tasks,
        }))
    }
}

/// A `Task` that waits for a person, for "Atenção imediata". Derived from the state, as ADR 0013 asks.
#[derive(Serialize)]
pub struct WaitingTask {
    pub id: i64,
    pub channel_id: i64,
    pub channel_name: String,
    pub column: String,
    pub title: String,
    pub state: TaskState,
}

pub async fn waiting_in(channels: &[Channel]) -> laravel::Result<Vec<WaitingTask>> {
    let ids: Vec<i64> = channels.iter().map(|channel| channel.id).collect();
    let boards = Board::query().filter(Board::channel_id.is_in(&ids)).get().await?;
    let mut waiting = Vec::new();
    for board in boards {
        let Some(channel) = channels.iter().find(|channel| channel.id == board.channel_id) else {
            continue;
        };
        let columns = columns_of(board.id).await?;
        // A passive `Column` leaves a `Task` waiting only after a rejection, which leaves `handoffs` above zero.
        let active: Vec<i64> = columns
            .iter()
            .filter(|column| column.kind != ColumnKind::Passive)
            .map(|column| column.id)
            .collect();
        for task in Task::query()
            .filter(
                (Task::column_id.is_in(&active) | (Task::board_id.eq(board.id) & Task::handoffs.gt(0)))
                    & Task::paused_at.is_null(),
            )
            .order_by(Task::updated_at)
            .get()
            .await?
        {
            let Some(column) = columns.iter().find(|column| column.id == task.column_id) else {
                continue;
            };
            let state = state_of(&task, column, board.handoff_limit).await?;
            if state.waits_for_a_person() {
                waiting.push(WaitingTask {
                    id: task.id,
                    channel_id: channel.id,
                    channel_name: channel.name.clone(),
                    column: column.name.clone(),
                    title: task.title,
                    state,
                });
            }
        }
    }

    Ok(waiting)
}
