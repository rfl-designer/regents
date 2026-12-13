//! The management tools of the `Maestro` (Spec 4.4): each one does what its origin `Member` could do on the screen,
//! with the action the screen uses and the `Member` in place of the one of the screen.

use laravel::model::Relation as _;
use serde_json::{Value, json};

use std::collections::{HashMap, HashSet};

use crate::actions::agents::{self, AgentError, NewAgent};
use crate::actions::audit_events::Actor;
use crate::actions::boards::{self, BoardError, ColumnInput, columns_of};
use crate::actions::channel_agents::{self, ChannelAgentError};
use crate::actions::channels::{self, ChannelError};
use crate::actions::direct_messages::{DirectTarget, open_direct_message};
use crate::actions::maestro::MAESTRO_NAME;
use crate::actions::maestro_reach::{self, MaestroReach};
use crate::actions::mcp_gateway::Failure;
use crate::actions::mentions::handle_of;
use crate::actions::routines::{self, Draft, RoutineError};
use crate::actions::run_origin;
use crate::actions::tasks::{self, TaskError};
use crate::models::{
    Agent, AgentChannelParticipant, AgentCli, AutonomyLevel, Board, Channel, ChannelParticipant, ChannelVisibility,
    ColumnKind, ConversationKind, Device, DeviceGrant, InterviewStyle, Kit, Locale, Member, Message, RoutinePolicy,
    Run, RunTrigger, Task, User, can_configure, normalize_name,
};
use crate::support::i18n::tr;

const TOOLS: [&str; 8] = [
    "create_channel",
    "invite_to_channel",
    "remove_from_channel",
    "create_board",
    "create_column",
    "move_task",
    "create_routine",
    "create_agent",
];

/// The limit of the instruction of a `Routine`, as the form has it.
const ROUTINE_INSTRUCTION_LIMIT: usize = 8 * 1024;

/// `true` for the names of the management tools: the gateway sends them here, never to the other routes.
pub(crate) fn handles(name: &str) -> bool {
    TOOLS.contains(&name)
}

/// The management tools, only for the `Maestro`.
pub(crate) fn definitions(agent: &Agent) -> Vec<Value> {
    if !agent.is_maestro {
        return Vec::new();
    }
    let channel = json!({ "type": "string", "description": "The #channel, one the person who asked is in." });

    vec![
        json!({
            "name": "create_channel",
            "description": "Create a channel for the person who asked: they create it and take part in it, and you are in it.",
            "inputSchema": { "type": "object", "required": ["name", "visibility"], "properties": {
                "name": { "type": "string", "description": "Letters, numbers and hyphens, up to 80." },
                "visibility": { "type": "string", "enum": ["public", "private"] },
            } },
        }),
        json!({
            "name": "invite_to_channel",
            "description": "Put an agent in a channel, or a member in a private channel. Members join public channels by themselves.",
            "inputSchema": { "type": "object", "required": ["channel", "who"], "properties": {
                "channel": channel,
                "who": { "type": "string", "description": "@agent, the handle of a member, or the id an ambiguous name shows." },
            } },
        }),
        json!({
            "name": "remove_from_channel",
            "description": "Take an agent out of a channel. It stops its runs there. Members leave by themselves.",
            "inputSchema": { "type": "object", "required": ["channel", "agent"], "properties": {
                "channel": channel,
                "agent": { "type": "string", "description": "@agent, or its id." },
            } },
        }),
        json!({
            "name": "create_board",
            "description": "Give a channel its board, with the columns InteractivePlan, Backlog and Done. Only an owner, an admin or the creator of the channel configures it.",
            "inputSchema": { "type": "object", "required": ["channel"], "properties": { "channel": channel } },
        }),
        json!({
            "name": "create_column",
            "description": "Add a column to the board of a channel, before its last column. An agent column starts a run of its agent for each task that enters it.",
            "inputSchema": { "type": "object", "required": ["channel", "name", "kind"], "properties": {
                "channel": channel,
                "name": { "type": "string", "description": "Up to 40 characters." },
                "kind": { "type": "string", "enum": ["passive", "agent", "review"] },
                "agent": { "type": "string", "description": "Only for agent: an @agent of the channel." },
                "instruction": { "type": "string", "description": "Only for agent: what the agent does with each task, up to 4000 characters." },
                "next": { "type": "string", "description": "Only for agent and review: the name of the column the task goes to next." },
            } },
        }),
        json!({
            "name": "move_task",
            "description": "Move a task to another column of its board, as the person who asked. A column of an agent starts its run.",
            "inputSchema": { "type": "object", "required": ["channel", "task", "column"], "properties": {
                "channel": channel,
                "task": { "type": "integer", "description": "The number list_tasks shows." },
                "column": { "type": "string", "description": "The name of the column." },
                "style": { "type": "string", "enum": ["wayfinder", "grill_me", "grill_with_docs"], "description": "Only for the InteractivePlan: the interview style, grill_with_docs by default." },
            } },
        }),
        json!({
            "name": "create_routine",
            "description": "Create a routine for the person who asked: an agent gets the instruction at each hour of the cron, in the timezone of the workspace. A routine with the same name is a second routine: check the routines first.",
            "inputSchema": { "type": "object", "required": ["name", "instruction", "agent", "destination", "cron"], "properties": {
                "name": { "type": "string", "description": "Up to 80 characters." },
                "instruction": { "type": "string", "description": "Up to 8 KB." },
                "agent": { "type": "string", "description": "@agent, in the destination." },
                "destination": { "type": "string", "description": "A #channel the person who asked sees, or dm for their direct message with the agent." },
                "cron": { "type": "string", "description": "5 fields (minute hour day month weekday), at least 15 minutes between two hours." },
            } },
        }),
        json!({
            "name": "create_agent",
            "description": "Create an agent on a device, for an owner or an admin. It is in no channel: invite it with invite_to_channel.",
            "inputSchema": { "type": "object", "required": ["name", "description", "instructions", "device", "root", "cli"], "properties": {
                "name": { "type": "string", "description": "Letters, numbers and hyphens." },
                "description": { "type": "string", "description": "What it does, up to 256 characters." },
                "instructions": { "type": "string", "description": "Who it is and how it works, up to 8 KB." },
                "device": { "type": "string", "description": "The name of the device of an active grant of the workspace, or the id an ambiguous name shows." },
                "root": { "type": "string", "description": "An absolute folder inside a folder of the grant." },
                "cli": { "type": "string", "enum": ["claude", "codex", "agy"] },
                "model": { "type": "string" },
                "autonomy": { "type": "string", "enum": ["supervised", "edits_allowed", "autonomous"] },
            } },
        }),
    ]
}

pub(crate) async fn run(run: &Run, agent: &Agent, name: &str, arguments: &Value) -> Result<Value, Failure> {
    let reach = match agent.is_maestro {
        true => maestro_reach::reach_of(run, agent).await?,
        false => None,
    };
    let Some(reach) = reach else {
        return Err(refused(format!("There is no tool named {name}.")));
    };
    let Some(origin) = run_origin::origin_member(run).await? else {
        return Err(refused("This request has no origin Member."));
    };
    let text = |key: &str| arguments[key].as_str().unwrap_or_default().trim().to_owned();

    let said = match name {
        "create_channel" => {
            let visibility = match text("visibility").as_str() {
                "public" => ChannelVisibility::Public,
                "private" => ChannelVisibility::Private,
                _ => return Err(refused("visibility is public or private.")),
            };
            match channels::create_channel(&origin, &text("name"), visibility).await {
                Ok(channel) => format!("Created #{} ({}).", channel.name, visibility_word(&channel)),
                Err(ChannelError::InvalidName) => return Err(refused("Use letters, numbers and hyphens.")),
                Err(ChannelError::NameTaken) => return Err(refused("A channel with this name already exists.")),
                Err(ChannelError::Database(error)) => return Err(error.into()),
            }
        }
        "invite_to_channel" => {
            let channel = joined_channel(&reach, &text("channel")).await?;
            let who = text("who");
            match resolve(Kind::Who, &who, &reach).await? {
                Resolved::Agent(invited) => {
                    if in_channel(&channel, &invited).await? {
                        return Ok(reply(format!("Already in #{}.", channel.name)));
                    }
                    channel_agents::add_agent(&channel, &invited)
                        .await
                        .map_err(agent_refusal)?;
                    format!("Invited @{} to #{}.", invited.name, channel.name)
                }
                Resolved::Member(member, user) => {
                    if channel.visibility == ChannelVisibility::Public {
                        return Err(refused("Members join public channels by themselves."));
                    }
                    let inside = ChannelParticipant::query()
                        .filter(
                            ChannelParticipant::channel_id.eq(channel.id) & ChannelParticipant::member_id.eq(member.id),
                        )
                        .exists()
                        .await?;
                    if inside {
                        return Ok(reply(format!("Already in #{}.", channel.name)));
                    }
                    channels::add_participant(&member, &channel).await?;
                    format!("Added {} to #{}.", user.name, channel.name)
                }
                Resolved::Channel(_) => unreachable!("who names an agent or a member"),
            }
        }
        "remove_from_channel" => {
            let channel = joined_channel(&reach, &text("channel")).await?;
            let named = text("agent");
            let removed = match resolve(Kind::Agent, &named, &reach).await {
                Ok(Resolved::Agent(removed)) => removed,
                Ok(_) => unreachable!("agent names an agent"),
                // A handle of a `Member` gets the reason, not "there is no agent".
                Err(missing) => match resolve(Kind::Member, &named, &reach).await {
                    Ok(_) => return Err(refused("A Member cannot remove another Member.")),
                    Err(_) => return Err(missing),
                },
            };
            if removed.is_maestro {
                return Err(refused("The maestro does not leave the channels."));
            }
            if !in_channel(&channel, &removed).await? {
                return Ok(reply(format!("Not in #{}.", channel.name)));
            }
            channel_agents::remove_agent(&channel, &removed)
                .await
                .map_err(agent_refusal)?;
            format!("Removed @{} from #{}.", removed.name, channel.name)
        }
        "create_board" => {
            let channel = configurable(&origin, &reach, &text("channel")).await?;
            boards::create_board(&channel).await?;
            format!("#{} has a board.", channel.name)
        }
        "create_column" => {
            let channel = configurable(&origin, &reach, &text("channel")).await?;
            let board = board_of(&channel).await?;
            let name = text("name");
            if name.is_empty() || name.contains('\0') || name.chars().count() > 40 {
                return Err(refused("name needs 1 to 40 characters."));
            }
            let instruction = arguments["instruction"]
                .as_str()
                .map(|text| text.replace('\0', ""))
                .filter(|text| !text.trim().is_empty());
            if instruction.as_ref().is_some_and(|text| text.chars().count() > 4_000) {
                return Err(refused("instruction takes up to 4000 characters."));
            }
            let kind: ColumnKind = serde_json::from_value(json!(text("kind")))
                .map_err(|_| refused("kind is passive, agent or review."))?;
            let agent_id = match text("agent").as_str() {
                "" => None,
                raw => match resolve(Kind::Agent, raw, &reach).await? {
                    Resolved::Agent(agent) => Some(agent.id),
                    _ => unreachable!("agent names an agent"),
                },
            };
            let next = text("next");
            let next_column_id = match next.as_str() {
                "" => None,
                next => Some(
                    columns_of(board.id)
                        .await?
                        .into_iter()
                        .find(|column| column.name == next)
                        .ok_or_else(|| refused("The destination must be another column of this board."))?
                        .id,
                ),
            };
            let input = ColumnInput {
                name: name.clone(),
                kind,
                agent_id,
                instruction,
                next_column_id,
                position: None,
                after_column_id: None,
            };
            boards::save_column(&channel, &board, None, input)
                .await
                .map_err(board_refusal)?;
            format!("Created the column {} in #{}.", name.trim(), channel.name)
        }
        "move_task" => {
            let channel = joined_channel(&reach, &text("channel")).await?;
            let board = board_of(&channel).await?;
            let number = arguments["task"]
                .as_i64()
                .or_else(|| text("task").trim_start_matches('#').parse().ok());
            let task = Task::query()
                .filter(Task::id.eq(number.unwrap_or_default()) & Task::board_id.eq(board.id))
                .first()
                .await?
                .ok_or_else(|| refused("This board has no task with that number."))?;
            let style: Option<InterviewStyle> = match text("style").as_str() {
                "" => None,
                raw => Some(
                    serde_json::from_value(json!(raw))
                        .map_err(|_| refused("style is one of: wayfinder, grill_me, grill_with_docs."))?,
                ),
            };
            let wanted = text("column");
            let column = columns_of(board.id)
                .await?
                .into_iter()
                .find(|column| column.name == wanted)
                .ok_or_else(|| refused(format!("There is no column named {wanted}.")))?;
            match tasks::move_task(&origin, &task, column.id, style).await {
                Ok(()) => format!("Moved task {} to {}.", task.id, column.name),
                Err(TaskError::SameColumn) => format!("Task {} is already in {}.", task.id, column.name),
                Err(error) => return Err(task_refusal(error)),
            }
        }
        "create_routine" => {
            let (name, cron) = (text("name"), text("cron"));
            let instruction = arguments["instruction"].as_str().unwrap_or_default().to_owned();
            if name.is_empty() || name.chars().count() > 80 {
                return Err(refused("name needs 1 to 80 characters."));
            }
            if instruction.trim().is_empty() || instruction.len() > ROUTINE_INSTRUCTION_LIMIT {
                return Err(refused("instruction needs 1 character to 8 KB."));
            }
            if cron.is_empty() || cron.chars().count() > 100 {
                return Err(refused("cron needs 1 to 100 characters."));
            }
            let Resolved::Agent(target) = resolve(Kind::Agent, &text("agent"), &reach).await? else {
                unreachable!("agent names an agent");
            };
            let raw = text("destination");
            let destination = match raw.as_str() {
                "dm" => open_direct_message(&origin, DirectTarget::Agent(target.clone())).await?,
                raw => match resolve(Kind::Channel, raw, &reach).await {
                    Ok(Resolved::Channel(channel)) => channel,
                    _ => return Err(refused(format!("There is no destination named {raw}."))),
                },
            };
            if !RoutinePolicy::create(&origin, &destination, &target).await?.allowed() {
                return Err(refused("This Agent is not in the chosen destination."));
            }
            let (user, via) = (User::find_or_fail(origin.user_id).await?, via(run).await?);
            let draft = Draft {
                name: &name,
                instruction: &instruction,
                agent_id: target.id,
                channel_id: destination.id,
                cron: &cron,
            };
            let place = match destination.kind {
                ConversationKind::Direct => format!("the direct message with @{}", target.name),
                _ => format!("#{}", destination.name),
            };
            match routines::create_routine(Actor::OnBehalf { user: &user, via: &via }, &origin, &draft).await {
                Ok(routine) => format!(
                    "Created the routine {} (id {}) for @{} in {place}.",
                    routine.name, routine.id, target.name
                ),
                Err(RoutineError::Database(error)) => return Err(error.into()),
                Err(refusal) => return Err(refused(tr(Locale::En, &refusal.to_string()).into_owned())),
            }
        }
        "create_agent" => {
            if !origin.can_manage_agents() {
                return Err(refused("Only an Owner or an Admin can create an Agent."));
            }
            let grant = grant_named(&text("device"), reach.workspace_id).await?;
            let cli: AgentCli =
                serde_json::from_value(json!(text("cli"))).map_err(|_| refused("cli is claude, codex or agy."))?;
            let autonomy = match text("autonomy").as_str() {
                "" => None,
                level => Some(
                    serde_json::from_value::<AutonomyLevel>(json!(level))
                        .map_err(|_| refused("autonomy is supervised, edits_allowed or autonomous."))?,
                ),
            };
            let optional = |key: &str| Some(text(key)).filter(|value| !value.is_empty());
            // The kit the screen suggests: a random seed and the kits the `Workspace` uses, without the `Maestro`'s.
            let used: HashSet<Kit> = Agent::query()
                .filter(Agent::workspace_id.eq(reach.workspace_id) & Agent::is_maestro.eq(false))
                .get()
                .await?
                .iter()
                .map(Agent::kit)
                .collect();
            let input = NewAgent {
                name: text("name"),
                description: optional("description"),
                instructions: optional("instructions"),
                device_grant_id: grant.id,
                root: text("root"),
                cli,
                model: optional("model"),
                kit: Kit::seeded(&laravel::str::random(16), &used),
                invite_default: false,
                autonomy,
            };
            let (user, via) = (User::find_or_fail(origin.user_id).await?, via(run).await?);
            match agents::create_agent(Actor::OnBehalf { user: &user, via: &via }, &origin, input).await {
                Ok(agent) => format!(
                    "Created @{}. It is in no channel: invite it with invite_to_channel.",
                    agent.name
                ),
                Err(AgentError::Database(error)) => return Err(error.into()),
                Err(refusal) => return Err(refused(tr(Locale::En, &refusal.to_string()).into_owned())),
            }
        }
        _ => return Err(refused(format!("There is no tool named {name}."))),
    };

    Ok(reply(said))
}

fn reply(text: String) -> Value {
    json!({ "content": [{ "type": "text", "text": text }] })
}

fn refused(text: impl Into<String>) -> Failure {
    Failure::Tool(text.into())
}

fn visibility_word(channel: &Channel) -> &'static str {
    match channel.visibility {
        ChannelVisibility::Public => "public",
        ChannelVisibility::Private => "private",
    }
}

fn agent_refusal(error: ChannelAgentError) -> Failure {
    match error {
        ChannelAgentError::Archived => refused("This Agent is archived."),
        ChannelAgentError::Paused => refused("This Agent is paused."),
        ChannelAgentError::Maestro => refused("The maestro does not leave the channels."),
        ChannelAgentError::Database(error) => error.into(),
    }
}

/// The `Agent`s the change comes through: the `Maestro`, and the `Agent` that wrote the `Message` that started this
/// `Run`, in a chain.
async fn via(run: &Run) -> laravel::Result<Vec<String>> {
    let mut via = vec![MAESTRO_NAME.to_owned()];
    // The first trigger: a `Run` that took more `Mention`s still started with it.
    let trigger = RunTrigger::query()
        .filter(RunTrigger::run_id.eq(run.id))
        .order_by(RunTrigger::id)
        .first()
        .await?;
    let author = match trigger {
        Some(trigger) => Message::find(trigger.message_id)
            .await?
            .and_then(|message| message.agent_id),
        None => None,
    };
    if let Some(agent_id) = author {
        via.push(Agent::find_or_fail(agent_id).await?.name);
    }

    Ok(via)
}

/// The active `DeviceGrant` of the `Workspace` whose `Device` has the name, or the id an ambiguous name shows.
async fn grant_named(raw: &str, workspace_id: i64) -> Result<DeviceGrant, Failure> {
    let id = raw.parse::<i64>().ok();
    let mut found: Vec<DeviceGrant> = DeviceGrant::query()
        .with(DeviceGrant::device.with(Device::user))
        .filter(DeviceGrant::workspace_id.eq(workspace_id) & DeviceGrant::revoked_at.is_null())
        .order_by(DeviceGrant::id)
        .get()
        .await?
        .into_iter()
        .filter(|grant| grant.device.name == raw || Some(grant.id) == id)
        .collect();
    match found.len() {
        0 => Err(refused(format!("There is no device named {raw}."))),
        1 => Ok(found.remove(0)),
        _ => {
            let list: Vec<String> = found
                .iter()
                .map(|grant| format!("{} ({}, id {})", grant.device.name, grant.device.user.email, grant.id))
                .collect();
            Err(refused(format!(
                "Ambiguous name {raw}: {}. Use the id.",
                list.join(", ")
            )))
        }
    }
}

fn board_refusal(error: BoardError) -> Failure {
    match error {
        BoardError::NameTaken => refused("A column with this name already exists."),
        BoardError::AgentOutside => refused("Pick an Agent invited to this channel."),
        BoardError::BadDestination => refused("The destination must be another column of this board."),
        BoardError::TooManyColumns => refused("A board has at most 20 columns."),
        BoardError::HasTasks => refused("Move the tasks of this column before you remove it."),
        BoardError::LastColumn => refused("A board needs at least one column."),
        BoardError::LineTaken => refused("The ready-made line is for a board without these columns."),
        BoardError::FixedColumn => {
            refused("The InteractivePlan is fixed: it stays first, with this name and this kind.")
        }
        BoardError::Database(error) => error.into(),
    }
}

fn task_refusal(error: TaskError) -> Failure {
    match error {
        TaskError::SameColumn => refused("The task is already in this column."),
        TaskError::NotInReview => refused("The task is not in a review column."),
        TaskError::NoDestination => refused("Set the destination of this column to approve."),
        TaskError::NotOnThePath => refused("Pick a column the task already passed through."),
        TaskError::NoInstruction => refused("Write the instruction for whoever gets the task."),
        TaskError::Database(error) => error.into(),
    }
}

/// The `Channel` the call names, when the origin `Member` takes part in it and configures its `Board`.
async fn configurable(origin: &Member, reach: &MaestroReach, raw: &str) -> Result<Channel, Failure> {
    let channel = joined_channel(reach, raw).await?;
    if !can_configure(origin, &channel) {
        return Err(refused(
            "Only an Owner, an Admin or the channel creator can configure its board.",
        ));
    }

    Ok(channel)
}

async fn board_of(channel: &Channel) -> Result<Board, Failure> {
    Board::query()
        .filter(Board::channel_id.eq(channel.id))
        .first()
        .await?
        .ok_or_else(|| refused(format!("#{} has no board.", channel.name)))
}

async fn in_channel(channel: &Channel, agent: &Agent) -> laravel::Result<bool> {
    AgentChannelParticipant::query()
        .filter(AgentChannelParticipant::channel_id.eq(channel.id) & AgentChannelParticipant::agent_id.eq(agent.id))
        .exists()
        .await
}

/// The `Channel` the call names, when the origin `Member` takes part in it.
async fn joined_channel(reach: &MaestroReach, raw: &str) -> Result<Channel, Failure> {
    let Resolved::Channel(channel) = resolve(Kind::Channel, raw, reach).await? else {
        unreachable!("channel names a channel");
    };
    if !reach.participate.contains(&channel.id) {
        return Err(refused("You are not in that conversation."));
    }

    Ok(channel)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// `#name`, or the name, of a `Channel` the origin `Member` sees.
    Channel,
    /// `@name` of an `Agent` of the `Workspace` that is not archived.
    Agent,
    /// The handle of an active `Member`.
    Member,
    /// An `Agent` with `@`, else a `Member`.
    Who,
}

enum Resolved {
    Channel(Channel),
    Agent(Agent),
    Member(Member, User),
}

/// The record `raw` names in the reach. Each kind takes the id too, the one an ambiguous name shows. A name that does
/// not exist, or that the origin `Member` does not see, gives the same error.
async fn resolve(kind: Kind, raw: &str, reach: &MaestroReach) -> Result<Resolved, Failure> {
    let id = raw.trim_start_matches(['#', '@']).parse::<i64>().ok();
    // A CLI writes the handle of a `Member` with `@` too: an `@name` that is no `Agent` is looked up as a `Member`.
    if matches!(kind, Kind::Who) && raw.starts_with('@') {
        let agent = Box::pin(resolve(Kind::Agent, raw, reach)).await;
        if agent.is_ok() {
            return agent;
        }
        return match Box::pin(resolve(Kind::Member, raw, reach)).await {
            Err(Failure::Tool(text)) if text.starts_with("There is no member named") => agent,
            member => member,
        };
    }
    let kind = match kind {
        Kind::Who => Kind::Member,
        kind => kind,
    };
    let word = match kind {
        Kind::Channel => "channel",
        Kind::Agent => "agent",
        _ => "member",
    };
    let missing = || refused(format!("There is no {word} named {raw}."));
    if raw.is_empty() {
        return Err(missing());
    }

    match kind {
        Kind::Channel => {
            let name = normalize_name(raw.trim_start_matches('#'));
            let found = Channel::query()
                .filter(Channel::id.is_in(&reach.read) & Channel::kind.eq(ConversationKind::Channel))
                .get()
                .await?
                .into_iter()
                .find(|channel| channel.name == name || Some(channel.id) == id);

            found.map(Resolved::Channel).ok_or_else(missing)
        }
        Kind::Agent => {
            let name = raw.trim_start_matches('@').to_lowercase();
            let found = Agent::query()
                .filter(Agent::workspace_id.eq(reach.workspace_id) & Agent::archived_at.is_null())
                .get()
                .await?
                .into_iter()
                .find(|agent| agent.name.to_lowercase() == name || Some(agent.id) == id);

            found.map(Resolved::Agent).ok_or_else(missing)
        }
        _ => {
            let handle = raw.trim_start_matches('@').to_lowercase();
            let members = Member::query()
                .filter(Member::workspace_id.eq(reach.workspace_id) & Member::removed_at.is_null())
                .order_by(Member::id)
                .get()
                .await?;
            let user_ids: Vec<i64> = members.iter().map(|member| member.user_id).collect();
            let users: HashMap<i64, User> = User::query()
                .filter(User::id.is_in(&user_ids))
                .get()
                .await?
                .into_iter()
                .map(|user| (user.id, user))
                .collect();
            let mut found = Vec::new();
            for member in members {
                let Some(user) = users.get(&member.user_id) else {
                    continue;
                };
                if Some(member.id) == id || handle_of(&user.name, &user.email, member.id) == handle {
                    found.push((member, user.clone()));
                }
            }
            match found.len() {
                0 => Err(missing()),
                1 => {
                    let (member, user) = found.remove(0);
                    Ok(Resolved::Member(member, user))
                }
                _ => {
                    let list: Vec<String> = found
                        .iter()
                        .map(|(member, user)| format!("{} ({}, id {})", user.name, user.email, member.id))
                        .collect();
                    Err(refused(format!(
                        "Ambiguous name {raw}: {}. Use the id.",
                        list.join(", ")
                    )))
                }
            }
        }
    }
}
