use std::collections::HashMap;

use laravel::model::Relation as _;
use regents_protocol::channel::AttachmentRef;

use crate::actions::channel_agents::{colleague_lines, colleagues};
use crate::actions::routines;
use crate::actions::runs::joined_text;
use crate::actions::wiki::{self, Reach};
use crate::actions::{
    agent_instructions, agent_memory, boards, interactive_plans, interview_protocols, maestro_reach, tasks,
};
use crate::models::{
    Agent, AgentSession, Attachment, Channel, ColumnKind, ConversationKind, DirectInfo, Member, Message, Routine, Run,
    RunCause, RunStatus, RunTrigger,
};

const DELTA_LIMIT: u64 = 50;
/// The most files one `Run` takes in its input: the trigger first, then the thread parent, then the newest of the delta.
const ATTACHMENT_LIMIT: usize = 20;
const WIKI: &str = "## Wiki\n\nThe pages of the wiki of this workspace you can reach, the most recent first. When a \
question may be answered there, find the page with `wiki_search` and read it with `wiki_read` (MCP server \
`regents`) before you answer, and cite it as [[Title]].";
const COLLEAGUES: &str = "## Other agents here\n\nThe other agents of this channel and what each one does. An @name \
in what you post asks that agent to work. For the current list, call the tool list_agents of the MCP server regents.";
const TRANSCRIPT: &str = "## Earlier conversation (your previous session was lost; this is its history)";

/// What `run.start` carries about the input of a `Run`.
pub struct RunInput {
    pub text: String,
    /// The highest `sequence` the text includes.
    pub sequence: i64,
    /// The memory revision the native session holds after this input.
    pub memory_revision: i32,
    /// The instructions revision the native session holds after this input; 0 when it holds none.
    pub instructions_revision: i32,
    pub attachments: Vec<AttachmentRef>,
}

/// The text that `run.start` carries and the highest `sequence` it includes. It holds the `Message`s of the conversation
/// after `session.last_sequence`, then the `Message`s that trigger the `Agent` (all of them, in a `DirectMessage` or a
/// `Thread`). The first `Run` of an `Agent` in a `Thread` starts with the `Message` that the `Thread` replies to. A
/// `Session` marked to reseed gets the last `Message`s of the conversation from every author, in place of the delta.
/// A new native session also gets its colleagues in the `Channel`, the index of the `Wiki` and the whole `AgentMemory`;
/// a resumed one gets the memory only when its revision moved. The `AgentInstructions`, as they are now, come right after who the `Agent` is. The
/// `Attachment`s of those `Message`s go in the list that the daemon downloads. A retry opens with why the last attempt
/// ended.
pub async fn build(run: &Run, session: &AgentSession) -> laravel::Result<RunInput> {
    let channel = Channel::find_or_fail(run.channel_id).await?;
    let framing = retry_framing(run, session).await?;
    let trigger_ids: Vec<i64> = RunTrigger::query()
        .filter(RunTrigger::run_id.eq(run.id))
        .get()
        .await?
        .into_iter()
        .map(|trigger| trigger.message_id)
        .collect();
    let triggers = Message::query()
        .with((
            Message::member.with(Member::user),
            Message::agent,
            Message::run,
            Message::routine.with(Routine::creator.with(Member::user)),
        ))
        .filter(Message::id.is_in(&trigger_ids) & Message::deleted_at.is_null())
        .order_by(Message::sequence)
        .get()
        .await?;

    let unread = if session.reseed {
        Message::query().filter(
            Message::channel_id.eq(run.channel_id)
                & Message::deleted_at.is_null()
                & Message::id.is_not_in(&trigger_ids)
                & Message::id.ne(run.message_id),
        )
    } else {
        Message::query().filter(
            Message::channel_id.eq(run.channel_id)
                & Message::deleted_at.is_null()
                & Message::sequence.gt(session.last_sequence)
                & Message::id.is_not_in(&trigger_ids)
                & (Message::agent_id.is_null() | Message::agent_id.ne(run.agent_id)),
        )
    };
    // The `Maestro` reads for its origin `Member`: one who left the conversation of the `Run` gets only the triggers.
    let blind = match maestro_reach::reach_of(run, &Agent::find_or_fail(run.agent_id).await?).await? {
        Some(reach) => !reach.reads(run.channel_id).await?,
        None => false,
    };
    let unread = match blind {
        true => unread.filter(Message::id.eq(0)),
        false => unread,
    };
    let total = unread.clone().count().await?;
    let mut delta = unread
        .with((
            Message::member.with(Member::user),
            Message::agent,
            Message::run,
            Message::routine.with(Routine::creator.with(Member::user)),
        ))
        .order_by(Message::sequence.desc())
        .limit(DELTA_LIMIT)
        .get()
        .await?;
    delta.reverse();

    let root = match channel.root_channel_id {
        Some(root_id) => Channel::find_or_fail(root_id).await?,
        None => channel.clone(),
    };
    let direct_member = match root.kind {
        ConversationKind::Direct => Some(
            DirectInfo::of(&root)
                .await?
                .members
                .into_iter()
                .next()
                .map_or_else(String::new, |member| member.name),
        ),
        ConversationKind::Channel | ConversationKind::Thread => None,
    };
    let agent = &run.agent_name;
    let task = tasks::of_thread(&channel).await?;
    let routine = match run.routine_id {
        Some(_) => routines::run_header(run, &root, direct_member.as_deref()).await?,
        None => None,
    };
    // Who the `Agent` is, then what it was asked to do: the instructions go between the two.
    let (identity, assignment, earlier, triggers_title) = match (channel.kind, &direct_member) {
        (ConversationKind::Thread, _) if routine.is_some() => {
            let (identity, assignment) = routine.clone().unwrap_or_default();
            (identity, assignment, "## Earlier messages".to_owned(), "## Instruction")
        }
        (ConversationKind::Thread, _) if task.is_some() => {
            let (task, column) = task.as_ref().expect("checked by the guard");
            let identity = format!(
                "You are @{agent}, working on task {id} of the board of #{name}.\n\
                 Your final text is posted in the thread of the task as your reply.\n\n",
                name = root.name,
                id = task.id,
            );
            let mut assignment = format!(
                "## Task {id}: {title}\n\n{description}\n\n",
                id = task.id,
                title = task.title,
                description = task.description,
            );
            if column.kind.runs_agent() && column.agent_id == Some(run.agent_id) {
                if column.kind == ColumnKind::InteractivePlan {
                    let style = interactive_plans::of_task(task.id)
                        .await?
                        .map(|plan| plan.style)
                        .unwrap_or_default();
                    let columns: Vec<String> = boards::columns_of(task.board_id)
                        .await?
                        .into_iter()
                        .filter(|other| other.kind != ColumnKind::InteractivePlan)
                        .map(|other| other.name)
                        .collect();
                    assignment.push_str(&format!(
                        "## Interview protocol: {}\n\n{}\n\n",
                        style.key(),
                        interview_protocols::of(style, &columns)
                    ));
                }
                assignment.push_str(&format!(
                    "## Your stage: {}\n\n{}\n\n\
                     When your stage is done, call the tool `complete_task` of the MCP server `regents` before you \
                     finish. If the work has to go back, call `reject_task` with the reason. If you need a person, \
                     call neither and say what you need.\n\n",
                    column.name,
                    column.instruction.as_deref().unwrap_or("Do what the task asks."),
                ));
            }
            (
                identity,
                assignment,
                "## Earlier in this task".to_owned(),
                "## New in this task",
            )
        }
        (ConversationKind::Thread, member) => {
            let place = match member {
                Some(member) => format!("the direct conversation with {member}"),
                None => format!("#{}", root.name),
            };
            let header = format!(
                "You are @{agent} in a thread of {place}.\n\
                 Answer the new messages. Your final text is posted in the thread as your reply.\n\n",
            );
            (
                header,
                String::new(),
                "## Earlier messages".to_owned(),
                "## New messages",
            )
        }
        (_, Some(member)) => {
            let header = format!(
                "You are @{agent} in a Regents direct conversation with {member}. Every message there is for you.\n\
                 Your final text is posted there as your reply.\n\n",
            );
            (
                header,
                String::new(),
                "## Earlier messages".to_owned(),
                "## New messages",
            )
        }
        (_, None) => {
            let header = format!(
                "You are @{agent} in the Regents channel #{name}. Members and other agents talk there.\n\
                 Answer the messages that mention you. Your final text is posted in the channel as your reply.\n\n",
                name = channel.name,
            );
            (
                header,
                String::new(),
                format!("## Earlier messages in #{}", channel.name),
                "## Messages that mention you",
            )
        }
    };
    let mut text = framing.map_or_else(String::new, |framing| format!("{framing}\n\n"));
    text.push_str(&identity);
    let earlier = if session.reseed { TRANSCRIPT.to_owned() } else { earlier };
    let fresh = session.reseed || session.native_session_id.is_none();
    // A resume the CLI turned into a new session never got this context.
    let introduced = fresh || session.resume_lost;
    // Read now, not when the `Run` was queued.
    let instructed = Agent::find_or_fail(run.agent_id).await?;
    let instructions_revision = match instructed.instructions {
        Some(_) => instructed.instructions_revision,
        None => 0,
    };
    let received = if fresh { 0 } else { session.instructions_revision };
    text.push_str(&agent_instructions::input_section(&instructed, introduced, received));
    text.push_str(&assignment);
    if introduced {
        let others = colleagues(&root, run.agent_id).await?;
        if !others.is_empty() {
            text.push_str(&format!("{COLLEAGUES}\n\n{}\n\n", colleague_lines(&others)));
        }
        let reach = match maestro_reach::reach_of(run, &instructed).await? {
            Some(maestro) => maestro.wiki_reach().await?,
            None => Reach::of_agent(channel.workspace_id, run.agent_id).await?,
        };
        let index = wiki::index(&reach, Some(root.id)).await?;
        if !index.is_empty() {
            let lines: Vec<String> = index.iter().map(wiki::Entry::line).collect();
            text.push_str(&format!("{WIKI}\n\n{}\n\n", lines.join("\n")));
        }
    }
    let memory = agent_memory::of(run.agent_id).await?;
    let memory_revision = memory.as_ref().map_or(0, |memory| memory.revision);
    if let Some(memory) = memory.filter(|memory| introduced || Some(memory.revision) != session.memory_revision) {
        let title = if introduced {
            "Your memory"
        } else {
            "Your memory changed"
        };
        text.push_str(&format!(
            "## {title} (revision {})\n\n\
             The one document you keep across all your conversations. Change it with `memory_write`.\n\n{}\n\n",
            memory.revision, memory.content
        ));
    }
    let parent = match channel
        .parent_message_id
        .filter(|_| routine.is_none() && (session.reseed || session.last_sequence == 0))
    {
        Some(parent_id) => {
            Message::query()
                .with((
                    Message::member.with(Member::user),
                    Message::agent,
                    Message::run,
                    Message::routine.with(Routine::creator.with(Member::user)),
                ))
                .filter(Message::id.eq(parent_id) & Message::deleted_at.is_null())
                .first()
                .await?
        }
        None => None,
    };
    let (attached, attachments) = attached(triggers.iter().chain(parent.iter()).chain(delta.iter().rev())).await?;
    if let Some(parent) = &parent {
        text.push_str(&format!(
            "## The message this thread replies to\n\n{}\n\n",
            entry(parent, &attached)
        ));
    }
    if !delta.is_empty() {
        text.push_str(&format!("{earlier}\n"));
        if total > DELTA_LIMIT {
            text.push_str(&format!("({} older messages were omitted.)\n", total - DELTA_LIMIT));
        }
        let entries: Vec<String> = delta.iter().map(|message| entry(message, &attached)).collect();
        text.push_str(&format!("\n{}\n\n", entries.join("\n\n")));
    }
    let sections: Vec<String> = triggers.iter().map(|message| entry(message, &attached)).collect();
    text.push_str(&format!("{triggers_title}\n\n{}", sections.join("\n\n")));

    // A retry can have an old trigger and no delta: what the `Session` already read stays read.
    let sequence = triggers
        .iter()
        .chain(&delta)
        .map(|message| message.sequence)
        .fold(session.last_sequence, i64::max);

    Ok(RunInput {
        text,
        sequence,
        memory_revision,
        instructions_revision,
        attachments,
    })
}

/// The `Attachment`s of `messages`, the first `ATTACHMENT_LIMIT` in this order, by `Message`, and the same as references.
async fn attached<'a>(
    messages: impl Iterator<Item = &'a Message>,
) -> laravel::Result<(HashMap<i64, Vec<Attachment>>, Vec<AttachmentRef>)> {
    let messages: Vec<&Message> = messages.collect();
    let ids: Vec<i64> = messages.iter().map(|message| message.id).collect();
    let mut stored: HashMap<i64, Vec<Attachment>> = HashMap::new();
    for attachment in Attachment::query()
        .filter(Attachment::message_id.is_in(&ids))
        .order_by(Attachment::id)
        .get()
        .await?
    {
        if let Some(message_id) = attachment.message_id {
            stored.entry(message_id).or_default().push(attachment);
        }
    }
    let mut kept: HashMap<i64, Vec<Attachment>> = HashMap::new();
    let mut refs = Vec::new();
    for message in messages {
        for attachment in stored.remove(&message.id).unwrap_or_default() {
            if refs.len() == ATTACHMENT_LIMIT {
                break;
            }
            refs.push(AttachmentRef {
                id: attachment.id,
                name: attachment.name.clone(),
                size: attachment.size,
                content_type: attachment.content_type.clone(),
            });
            kept.entry(message.id).or_default().push(attachment);
        }
    }

    Ok((kept, refs))
}

/// A `Message` with its author. An `Agent` author shows the text of its projection, and a mark while its `Run` is active.
fn entry(message: &Message, attached: &HashMap<i64, Vec<Attachment>>) -> String {
    let (name, kind) = match (
        message.member.as_ref(),
        message.agent.as_ref(),
        message.routine.as_ref(),
    ) {
        (Some(member), _, _) => (member.user.name.as_str(), "member"),
        (None, Some(agent), _) => (agent.name.as_str(), "agent"),
        (None, None, Some(routine)) => (routine.name.as_str(), "routine"),
        (None, None, None) => ("Regents", "system"),
    };
    let run = message.run.as_ref();
    let mark = if run.is_some_and(|run| !run.status.is_terminal()) {
        " [em execução]"
    } else {
        ""
    };
    let body = match run {
        Some(run) => joined_text(&run.parts.0),
        None => message.body.clone(),
    };
    let header = format!("### {name}{mark} ({kind}) at {}", message.created_at);
    let files: Vec<String> = attached
        .get(&message.id)
        .into_iter()
        .flatten()
        .map(|file| format!("{} ({}, {} bytes)", file.name, file.content_type, file.size))
        .collect();

    [
        Some(header),
        Some(body).filter(|body| !body.is_empty()),
        (!files.is_empty()).then(|| format!("Attachments: {}", files.join(", "))),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("\n")
}

/// The opening of a `Run` that retries one which began in this `Session`: why the last attempt ended. The trigger still
/// follows it, because the native session may hold newer requests after that one, or may never have received it.
async fn retry_framing(run: &Run, session: &AgentSession) -> laravel::Result<Option<String>> {
    let Some(previous_id) = run.retry_of_id else {
        return Ok(None);
    };
    let previous = Run::find_or_fail(previous_id).await?;
    let began_here = previous.started_at.is_some()
        && previous.session_version == Some(session.version)
        && session.native_session_id.is_some()
        && !session.reseed;

    Ok(began_here.then(|| framing(&previous)))
}

fn framing(previous: &Run) -> String {
    let status = match previous.status {
        RunStatus::Interrupted => "Interrupted",
        RunStatus::Stopped => "Stopped",
        _ => "Failed",
    };
    let reason = match (&previous.error, previous.cause) {
        (Some(error), _) => error.clone(),
        (None, Some(cause)) => cause_words(cause).to_owned(),
        (None, None) => "no reason was recorded".to_owned(),
    };

    format!(
        "Your previous run ended {status} ({reason}). Try again: answer the \
         request below, even if this session already shows it."
    )
}

fn cause_words(cause: RunCause) -> &'static str {
    match cause {
        RunCause::Member => "a person stopped it",
        RunCause::DeviceAway => "the Device went away",
        RunCause::ProcessLost => "the CLI process was lost",
        RunCause::TaskMoved => "the Task moved",
        RunCause::ColumnChanged => "the Task changed column",
        RunCause::TaskPaused => "the Task was paused",
        RunCause::Budget => "the Budget ran out",
    }
}
