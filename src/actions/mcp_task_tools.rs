//! The `Task` tools of the gateway, over the `Board` of the `Channel` of the `Run`.

use laravel::db;
use laravel::model::{Relation as _, update};
use serde_json::{Value, json};

use crate::actions::boards::columns_of;
use crate::actions::mcp_gateway::Failure;
use crate::actions::messages::lock;
use crate::actions::tasks::{self, of_thread, origin};
use crate::models::{
    Agent, AgentChannelParticipant, Board, BoardColumn, Channel, ColumnKind, Member, Message, Run, RunStatus, Signal,
    Task,
};

const TEXT_LIMIT: usize = 8_000;
const THREAD_PAGE: u64 = 30;

/// The `Board` of the root of the conversation of the `Run`, when the `Agent` is in that `Channel`.
async fn board_of(run: &Run, agent: &Agent) -> laravel::Result<Option<(Channel, Board)>> {
    let root_id = Channel::find_or_fail(run.channel_id).await?.root_id();
    let inside = AgentChannelParticipant::query()
        .filter(AgentChannelParticipant::channel_id.eq(root_id) & AgentChannelParticipant::agent_id.eq(agent.id))
        .exists()
        .await?;
    if !inside {
        return Ok(None);
    }
    let Some(board) = Board::query().filter(Board::channel_id.eq(root_id)).first().await? else {
        return Ok(None);
    };

    Ok(Some((Channel::find_or_fail(root_id).await?, board)))
}

/// The `Task` this `Run` works on: the `Run` is of the `Agent` of its `Column`, and the `Task` has not moved since.
async fn own_task(run: &Run, agent: &Agent) -> laravel::Result<Option<(Task, BoardColumn)>> {
    let thread = Channel::find_or_fail(run.channel_id).await?;

    Ok(of_thread(&thread).await?.filter(|(task, column)| {
        column.kind == ColumnKind::Agent && column.agent_id == Some(agent.id) && run.task_entry == Some(task.entry)
    }))
}

pub(crate) async fn definitions(run: &Run, agent: &Agent) -> laravel::Result<Vec<Value>> {
    let Some((_, board)) = board_of(run, agent).await? else {
        return Ok(Vec::new());
    };
    let columns = columns_of(board.id).await?;
    let passive: Vec<&str> = columns
        .iter()
        .filter(|column| column.kind == ColumnKind::Passive)
        .map(|column| column.name.as_str())
        .collect();
    let mut tools = vec![
        json!({
            "name": "list_tasks",
            "description": "List the tasks of the board of this channel, column by column.",
            "inputSchema": { "type": "object", "properties": {} },
        }),
        json!({
            "name": "read_task",
            "description": "Read a task: its description, its column and the latest messages of its thread.",
            "inputSchema": { "type": "object", "required": ["task"], "properties": {
                "task": { "type": "integer" },
            } },
        }),
        json!({
            "name": "create_task",
            "description": "Create a task for later, in a column where no agent starts on its own.",
            "inputSchema": { "type": "object", "required": ["title"], "properties": {
                "title": { "type": "string" },
                "description": { "type": "string" },
                "column": { "type": "string", "description": format!("One of: {}.", passive.join(", ")) },
            } },
        }),
    ];
    if own_task(run, agent).await?.is_some() {
        tools.push(json!({
            "name": "complete_task",
            "description": "Your stage of this task is done. When your run ends, the task goes to the next column.",
            "inputSchema": { "type": "object", "properties": {
                "summary": { "type": "string", "description": "What whoever comes next needs to know." },
            } },
        }));
        tools.push(json!({
            "name": "reject_task",
            "description": "Send this task back to the column it came from. It moves when your run ends.",
            "inputSchema": { "type": "object", "required": ["reason"], "properties": {
                "reason": { "type": "string", "description": "What has to change." },
            } },
        }));
    }

    Ok(tools)
}

pub(crate) async fn run(run: &Run, agent: &Agent, name: &str, arguments: &Value) -> Result<String, Failure> {
    let refused = |message: &str| Failure::Tool(message.to_owned());
    let (root, board) = board_of(run, agent)
        .await?
        .ok_or_else(|| refused("This channel has no board."))?;
    let columns = columns_of(board.id).await?;
    let text = |key: &str| arguments[key].as_str().unwrap_or_default().trim().to_owned();

    match name {
        "list_tasks" => {
            let tasks = Task::query()
                .filter(Task::board_id.eq(board.id))
                .order_by(Task::id)
                .get()
                .await?;
            let mut lines = Vec::new();
            for column in &columns {
                lines.push(format!("## {}", column.name));
                lines.extend(
                    tasks
                        .iter()
                        .filter(|task| task.column_id == column.id)
                        .map(|task| format!("- task {}: {}", task.id, task.title)),
                );
            }

            Ok(lines.join("\n"))
        }
        "read_task" => {
            let task = Task::query()
                .filter(Task::id.eq(arguments["task"].as_i64().unwrap_or_default()) & Task::board_id.eq(board.id))
                .first()
                .await?
                .ok_or_else(|| refused("This board has no task with that number."))?;
            let column = BoardColumn::find_or_fail(task.column_id).await?;
            let mut messages = Message::query()
                .with((Message::member.with(Member::user), Message::agent))
                .filter(Message::channel_id.eq(task.channel_id))
                .order_by(Message::sequence.desc())
                .limit(THREAD_PAGE)
                .get()
                .await?;
            messages.reverse();
            let thread: Vec<String> = messages
                .iter()
                .map(|message| {
                    let author = match (message.member.as_ref(), message.agent.as_ref()) {
                        (Some(member), _) => member.user.name.clone(),
                        (None, Some(agent)) => format!("@{}", agent.name),
                        (None, None) => "?".to_owned(),
                    };
                    format!("{author}: {}", message.body)
                })
                .collect();

            Ok(format!(
                "task {}: {}\ncolumn: {}\n\n{}\n\n## Thread\n{}",
                task.id,
                task.title,
                column.name,
                task.description,
                thread.join("\n")
            ))
        }
        "create_task" => {
            let (title, description) = (text("title"), text("description"));
            if title.is_empty() || title.chars().count() > 200 || description.chars().count() > TEXT_LIMIT {
                return Err(refused("`title` needs 1 to 200 characters, `description` up to 8000."));
            }
            if title.contains('\0') || description.contains('\0') {
                return Err(refused("The text has an invalid character."));
            }
            let wanted = text("column");
            let id = db::transaction(async |tx| {
                let root = lock(root.id).await?;
                if !still_running(run.id).await? {
                    return Ok(None);
                }
                let columns = columns_of(board.id).await?;
                let Some(column) = columns
                    .iter()
                    .find(|column| column.kind == ColumnKind::Passive && (wanted.is_empty() || column.name == wanted))
                else {
                    return Ok(None);
                };

                Ok(Some(
                    tasks::create_from_agent(tx, agent, &root, column, &title, &description)
                        .await?
                        .id,
                ))
            })
            .await?
            .ok_or_else(|| refused("Agents create tasks only in a column without an agent or a review."))?;

            Ok(format!("Created task {id}."))
        }
        "complete_task" => {
            signal(run, agent, Signal::Complete, text("summary")).await?;

            Ok("Registered. The task moves when you finish this run.".to_owned())
        }
        "reject_task" => {
            let reason = text("reason");
            if reason.is_empty() {
                return Err(refused("`reason` is required: say what has to change."));
            }
            signal(run, agent, Signal::Reject, reason).await?;

            Ok("Registered. The task goes back when you finish this run.".to_owned())
        }
        _ => Err(refused("There is no tool with that name.")),
    }
}

/// Writes the signal on the `Run`. The `Task` moves only when the `Run` completes.
async fn signal(run: &Run, agent: &Agent, signal: Signal, note: String) -> Result<(), Failure> {
    if note.contains('\0') || note.chars().count() > TEXT_LIMIT {
        return Err(Failure::Tool("The text takes up to 8000 characters.".to_owned()));
    }
    let root_id = Channel::find_or_fail(run.channel_id).await?.root_id();
    let outcome = db::transaction(async |_| {
        lock(root_id).await?;
        lock(run.channel_id).await?;
        let mut run = Run::query()
            .filter(Run::id.eq(run.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        let Some((task, _)) = own_task(&run, agent).await? else {
            return Ok(Err("This run has no task of its own to move."));
        };
        if run.status != RunStatus::Running || run.stopping {
            return Ok(Err("This Run can no longer use tools."));
        }
        if signal == Signal::Reject && origin(&task).await?.is_none() {
            return Ok(Err("The task did not come from another column: say so in your answer."));
        }
        update!(run {
            signal: signal,
            signal_note: Some(note.clone()).filter(|note| !note.is_empty()),
        })
        .await?;

        Ok(Ok(()))
    })
    .await?;

    outcome.map_err(|message| Failure::Tool(message.to_owned()))
}

async fn still_running(run_id: i64) -> laravel::Result<bool> {
    let run = Run::find_or_fail(run_id).await?;

    Ok(run.status == RunStatus::Running && !run.stopping)
}
