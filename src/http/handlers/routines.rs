use std::collections::HashMap;

use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::actions::budgets;
use crate::actions::routines::{self, Draft, RoutineError, schedule_words};
use crate::http::current_member::CurrentMember;
use crate::http::shell::shell_props;
use crate::models::{
    Agent, AgentChannelParticipant, AutonomyLevel, BudgetUsage, Channel, ChannelVisibility, ConversationKind,
    DirectInfo, FiringStatus, Kit, Locale, Member, Routine, RoutineFiring, RoutinePolicy, Run, conversation_label,
};
use crate::support::i18n::tr;

const INSTRUCTION_LIMIT: usize = 8 * 1024;
const HISTORY_PAGE: u64 = 50;

#[laravel::input]
#[validate(authenticated)]
pub struct SaveRoutine {
    #[validate(required.message("Dê um nome à Routine."), max_length(80).message("O nome vai até 80 caracteres."))]
    pub name: String,
    #[validate(required.message("Escreva a instrução."))]
    pub instruction: String,
    #[validate(required.message("Escolha o Agent."), invalid = "Escolha o Agent.")]
    pub agent_id: i64,
    #[validate(required.message("Escolha o destino."), invalid = "Escolha o destino.")]
    pub channel_id: i64,
    #[validate(required.message("Escolha a agenda."), max_length(100).message("O cron vai até 100 caracteres."))]
    pub cron: String,
}

#[derive(Serialize)]
pub struct AgentRef {
    id: i64,
    name: String,
    kit: Kit,
}

#[derive(Clone, Serialize)]
pub struct DestinationRef {
    id: i64,
    kind: ConversationKind,
    visibility: ChannelVisibility,
    /// "#produto", or "DirectMessage com @nora".
    label: String,
}

#[derive(Serialize)]
pub struct RoutineItem {
    id: i64,
    name: String,
    cron: String,
    /// "A cada hora", "Todo dia às 09:00", "Dias úteis às 09:00", "Toda segunda às 09:00", or the cron itself.
    schedule: String,
    paused: bool,
    pause_reason: Option<String>,
    /// The next hour of the schedule; `None` while the `Routine` is paused.
    next_at: Option<Timestamp>,
    agent: AgentRef,
    destination: DestinationRef,
    last_status: Option<FiringStatus>,
    last_firing_at: Option<Timestamp>,
    can_edit: bool,
}

/// An `Agent` the viewer may pick as the target, with what the form warns about.
#[derive(Serialize)]
struct AgentOption {
    id: i64,
    name: String,
    kit: Kit,
    paused: bool,
    /// The level the `Agent` runs at: its own, capped by its `DeviceGrant`. `supervised` asks for the warning.
    autonomy: AutonomyLevel,
    budget: Option<BudgetUsage>,
}

/// A conversation the viewer sees and where at least one `Agent` takes part.
#[derive(Serialize)]
struct DestinationOption {
    #[serde(flatten)]
    destination: DestinationRef,
    agent_ids: Vec<i64>,
}

pub async fn index(current: CurrentMember) -> laravel::Result<Page> {
    let visible = visible_destinations(&current.member).await?;
    let ids: Vec<i64> = visible.iter().map(|channel| channel.id).collect();
    let routines = Routine::query()
        .filter(Routine::workspace_id.eq(current.workspace.id) & Routine::channel_id.is_in(&ids))
        .order_by(Routine::id)
        .get()
        .await?;
    let (agents, destinations) = options(&current, &visible).await?;

    Ok(inertia::render(
        "routines/Index",
        props! {
            shell => shell_props(&current).await?,
            timezone => current.workspace.timezone.clone(),
            can_change_timezone => current.member.can_change_timezone(),
            routines => items(&current, routines).await?,
            agents => agents,
            destinations => destinations,
        },
    ))
}

pub async fn store(current: CurrentMember, Valid(form): Valid<SaveRoutine>) -> laravel::Result<Redirect> {
    let (destination, agent) = target_of(&current, &form).await?;
    current
        .member
        .authorize(RoutinePolicy::create, (&destination, &agent))
        .await?;
    refuse_long_instruction(&form)?;

    let routine = refused_on_cron(routines::create_routine(&current.user, &current.member, &draft(&form)).await)?;
    inertia::flash("notice", "Routine criada.")?;

    Ok(redirect_to(&routine))
}

/// The history is paged by 50 on the `page` of the query string.
pub async fn show(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Page> {
    let routine = routine_of(&current, id).await?;
    current.member.authorize(RoutinePolicy::view, &routine).await?;
    let can_edit = routine.is_managed_by(&current.member);
    let history = RoutineFiring::query()
        .filter(RoutineFiring::routine_id.eq(routine.id))
        .order_by(RoutineFiring::scheduled_at.desc())
        .order_by(RoutineFiring::id.desc())
        .paginate(HISTORY_PAGE)
        .await?;
    let mut firings = firing_items(&current, &routine, history.items()).await?;
    let run_now_reason = match can_edit {
        true => run_now_reason(&routine, current.user.language()).await?,
        false => None,
    };
    let creator = Member::query()
        .with(Member::user)
        .filter(Member::id.eq(routine.creator_member_id))
        .first_or_fail()
        .await?;
    let agent = Agent::query()
        .with(Agent::device_grant)
        .filter(Agent::id.eq(routine.agent_id))
        .first_or_fail()
        .await?;
    let budget = budgets::of_agent(&agent, &current.workspace.timezone).await?;
    let grant_budget = match agent.device_grant.as_ref() {
        Some(grant) => budgets::of_grant(grant, &current.workspace.timezone).await?,
        None => None,
    };
    let item = items(&current, vec![routine.clone()]).await?.remove(0);
    let (agents, destinations) = options(&current, &visible_destinations(&current.member).await?).await?;

    Ok(inertia::render(
        "routines/Show",
        props! {
            shell => shell_props(&current).await?,
            timezone => current.workspace.timezone.clone(),
            routine => RoutineDetail {
                item,
                instruction: routine.instruction.clone(),
                created_at: routine.created_at,
                creator: Person { id: creator.id, name: creator.user.name.clone() },
                target: agent_option(&current, agent).await?,
            },
            firings => history.map(|firing| firings.remove(&firing.id)),
            agents => agents,
            destinations => destinations,
            can_edit => can_edit,
            budget => budget,
            grant_budget => grant_budget,
            can_run_now => can_edit && run_now_reason.is_none(),
            run_now_reason => run_now_reason,
        },
    ))
}

pub async fn update(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<SaveRoutine>,
) -> laravel::Result<Redirect> {
    let routine = routine_of(&current, id).await?;
    current.member.authorize(RoutinePolicy::update, &routine).await?;
    let (destination, agent) = target_of(&current, &form).await?;
    if (routine.channel_id, routine.agent_id) != (destination.id, agent.id) {
        current
            .member
            .authorize(RoutinePolicy::create, (&destination, &agent))
            .await?;
    }
    refuse_long_instruction(&form)?;

    let routine =
        refused_on_cron(routines::update_routine(&current.user, &current.member, &routine, &draft(&form)).await)?;
    inertia::flash("notice", "Routine salva.")?;

    Ok(redirect_to(&routine))
}

pub async fn destroy(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Redirect> {
    let routine = routine_of(&current, id).await?;
    current.member.authorize(RoutinePolicy::delete, &routine).await?;
    routines::destroy_routine(&current.user, &routine).await?;
    inertia::flash("notice", format!("Routine “{}” apagada.", routine.name))?;

    Ok(Redirect::to(format!("/workspaces/{}/routines", current.workspace.id)))
}

/// The `Routine` of this `Workspace`, or a 404.
pub async fn routine_of(current: &CurrentMember, id: i64) -> laravel::Result<Routine> {
    Routine::query()
        .filter(Routine::id.eq(id) & Routine::workspace_id.eq(current.workspace.id))
        .first()
        .await?
        .or_abort(404)
}

pub fn redirect_to(routine: &Routine) -> Redirect {
    Redirect::to(format!("/workspaces/{}/routines/{}", routine.workspace_id, routine.id))
}

/// What a `Run now` is refused for, if anything.
pub async fn run_now_reason(routine: &Routine, locale: Locale) -> laravel::Result<Option<String>> {
    if routine.is_paused() {
        return Ok(Some(tr(locale, &routines::FireError::Paused.to_string()).into_owned()));
    }

    if routines::has_open_run(routine.id).await? {
        return Ok(Some(tr(locale, &routines::FireError::Open.to_string()).into_owned()));
    }

    match budgets::exhaustion(routine.agent_id, laravel::now().timestamp()).await? {
        Some(exhaustion) => Ok(Some(budgets::firing_dropped_reason(&exhaustion, locale))),
        None => Ok(None),
    }
}

/// The destination of the form in this `Workspace` (404 otherwise) and its `Agent` (a field error otherwise).
async fn target_of(current: &CurrentMember, form: &SaveRoutine) -> laravel::Result<(Channel, Agent)> {
    let destination = Channel::query()
        .filter(Channel::id.eq(form.channel_id) & Channel::workspace_id.eq(current.workspace.id))
        .first()
        .await?
        .or_abort(404)?;
    let agent = Agent::query()
        .filter(Agent::id.eq(form.agent_id) & Agent::workspace_id.eq(current.workspace.id) & Agent::active())
        .first()
        .await?
        .ok_or_else(|| InvalidInput::new().with("agent_id", "Escolha um Agent deste Workspace."))?;

    Ok((destination, agent))
}

fn draft(form: &SaveRoutine) -> Draft<'_> {
    Draft {
        name: form.name.trim(),
        instruction: &form.instruction,
        agent_id: form.agent_id,
        channel_id: form.channel_id,
        cron: form.cron.trim(),
    }
}

fn refuse_long_instruction(form: &SaveRoutine) -> laravel::Result<()> {
    match form.instruction.len() > INSTRUCTION_LIMIT {
        true => Err(InvalidInput::new()
            .with("instruction", "A instrução vai até 8 KB.")
            .into()),
        false => Ok(()),
    }
}

fn refused_on_cron(outcome: Result<Routine, RoutineError>) -> laravel::Result<Routine> {
    match outcome {
        Ok(routine) => Ok(routine),
        Err(RoutineError::Database(error)) => Err(error),
        Err(RoutineError::Cron(error)) => Err(InvalidInput::new().with("cron", error.to_string()).into()),
        Err(RoutineError::Orphan(reason)) => Err(InvalidInput::new().with("routine", reason).into()),
    }
}

/// The `Channel`s and `DirectMessage`s the `Member` sees: the public `Channel`s, and what they participate in.
async fn visible_destinations(member: &Member) -> laravel::Result<Vec<Channel>> {
    let (workspace_id, member_id) = (member.workspace_id, member.id);
    let ids: Vec<i64> = db::query!(
        "SELECT id FROM channels
         WHERE workspace_id = {workspace_id} AND kind <> 'thread'
           AND ((kind = 'channel' AND visibility = 'public')
                OR id IN (SELECT channel_id FROM channel_participants WHERE member_id = {member_id}))"
    )
    .select_as::<(i64,)>()
    .await?
    .into_iter()
    .map(|(id,)| id)
    .collect();

    Channel::query()
        .filter(Channel::id.is_in(&ids))
        .order_by(Channel::name)
        .get()
        .await
}

async fn destination_refs(member: &Member, channels: Vec<Channel>) -> laravel::Result<HashMap<i64, DestinationRef>> {
    let mut refs = HashMap::new();
    for channel in channels {
        let direct = match channel.kind {
            ConversationKind::Direct => Some(DirectInfo::of(&channel).await?),
            ConversationKind::Channel | ConversationKind::Thread => None,
        };
        refs.insert(
            channel.id,
            DestinationRef {
                id: channel.id,
                kind: channel.kind,
                visibility: channel.visibility,
                label: conversation_label(&channel, &channel, member.id, direct.as_ref()),
            },
        );
    }

    Ok(refs)
}

async fn options(
    current: &CurrentMember,
    visible: &[Channel],
) -> laravel::Result<(Vec<AgentOption>, Vec<DestinationOption>)> {
    let ids: Vec<i64> = visible.iter().map(|channel| channel.id).collect();
    let takes_part = AgentChannelParticipant::query()
        .filter(AgentChannelParticipant::channel_id.is_in(&ids))
        .order_by(AgentChannelParticipant::agent_id)
        .get()
        .await?;
    let mut agent_ids: Vec<i64> = takes_part.iter().map(|row| row.agent_id).collect();
    agent_ids.sort_unstable();
    agent_ids.dedup();
    let agents = Agent::query()
        .with(Agent::device_grant)
        .filter(Agent::id.is_in(&agent_ids) & Agent::active())
        .order_by(Agent::name)
        .get()
        .await?;
    let mut agent_options = Vec::new();
    for agent in agents {
        agent_options.push(agent_option(current, agent).await?);
    }

    let mut refs = destination_refs(&current.member, visible.to_vec()).await?;
    let mut destinations = Vec::new();
    for channel in visible {
        let agent_ids: Vec<i64> = takes_part
            .iter()
            .filter(|row| row.channel_id == channel.id)
            .map(|row| row.agent_id)
            .collect();
        if let (false, Some(destination)) = (agent_ids.is_empty(), refs.remove(&channel.id)) {
            destinations.push(DestinationOption { destination, agent_ids });
        }
    }

    Ok((agent_options, destinations))
}

async fn agent_option(current: &CurrentMember, agent: Agent) -> laravel::Result<AgentOption> {
    Ok(AgentOption {
        id: agent.id,
        kit: agent.kit(),
        paused: agent.is_paused(),
        autonomy: agent
            .device_grant
            .as_ref()
            .map_or(agent.autonomy, |grant| agent.autonomy.effective(grant.autonomy_cap)),
        budget: budgets::of_agent(&agent, &current.workspace.timezone).await?,
        name: agent.name,
    })
}

#[derive(Serialize)]
struct Person {
    id: i64,
    name: String,
}

#[derive(Serialize)]
struct RoutineDetail {
    #[serde(flatten)]
    item: RoutineItem,
    instruction: String,
    created_at: Timestamp,
    creator: Person,
    /// The target `Agent` with its autonomy and `Budget`, for the warning and the bar of the form.
    target: AgentOption,
}

/// The rows of the list: the `Agent`, the destination and the last `Firing` of each `Routine`.
async fn items(current: &CurrentMember, routines: Vec<Routine>) -> laravel::Result<Vec<RoutineItem>> {
    let channel_ids: Vec<i64> = routines.iter().map(|routine| routine.channel_id).collect();
    let agent_ids: Vec<i64> = routines.iter().map(|routine| routine.agent_id).collect();
    let channels = Channel::query().filter(Channel::id.is_in(&channel_ids)).get().await?;
    let destinations = destination_refs(&current.member, channels).await?;
    let agents: HashMap<i64, Agent> = Agent::query()
        .filter(Agent::id.is_in(&agent_ids))
        .get()
        .await?
        .into_iter()
        .map(|agent| (agent.id, agent))
        .collect();
    let locale = current.user.language();
    let workspace_id = current.workspace.id;
    let last_ids: Vec<i64> = db::query!(
        "SELECT DISTINCT ON (routine_id) id FROM routine_firings
         WHERE routine_id IN (SELECT id FROM routines WHERE workspace_id = {workspace_id})
         ORDER BY routine_id, scheduled_at DESC, id DESC"
    )
    .select_as::<(i64,)>()
    .await?
    .into_iter()
    .map(|(id,)| id)
    .collect();
    let last = RoutineFiring::query()
        .filter(RoutineFiring::id.is_in(&last_ids))
        .get()
        .await?;
    let statuses = statuses(&last).await?;
    let last: HashMap<i64, (&RoutineFiring, FiringStatus)> = last
        .iter()
        .zip(statuses)
        .map(|(firing, status)| (firing.routine_id, (firing, status)))
        .collect();

    let mut rows = Vec::new();
    for routine in routines {
        let agent = &agents[&routine.agent_id];
        let latest = last.get(&routine.id);
        rows.push(RoutineItem {
            schedule: tr(locale, &schedule_words(&routine.cron)).into_owned(),
            paused: routine.is_paused(),
            next_at: (!routine.is_paused()).then_some(routine.next_at),
            agent: AgentRef {
                id: agent.id,
                name: agent.name.clone(),
                kit: agent.kit(),
            },
            destination: destinations.get(&routine.channel_id).cloned().or_abort(404)?,
            last_status: latest.map(|(_, status)| *status),
            last_firing_at: latest.map(|(firing, _)| firing.scheduled_at),
            can_edit: routine.is_managed_by(&current.member),
            id: routine.id,
            name: routine.name,
            cron: routine.cron,
            pause_reason: routine.pause_reason.map(|reason| tr(locale, &reason).into_owned()),
        });
    }

    Ok(rows)
}

/// The status of each `Firing`, in order: it follows its `Run`.
async fn statuses(firings: &[RoutineFiring]) -> laravel::Result<Vec<FiringStatus>> {
    let run_ids: Vec<i64> = firings.iter().filter_map(|firing| firing.run_id).collect();
    let runs: HashMap<i64, Run> = Run::query()
        .filter(Run::id.is_in(&run_ids))
        .get()
        .await?
        .into_iter()
        .map(|run| (run.id, run))
        .collect();

    Ok(firings
        .iter()
        .map(|firing| FiringStatus::of(firing, firing.run_id.and_then(|id| runs.get(&id))))
        .collect())
}

#[derive(Serialize)]
struct FiringItem {
    id: i64,
    scheduled_at: Timestamp,
    manual: bool,
    status: FiringStatus,
    /// Why a `Firing` was skipped or dropped.
    reason: Option<String>,
    /// `input + cache_write + output` of the `Run`, as the `Budget` counts them.
    tokens: Option<i64>,
    /// "Abrir Thread": the root conversation with the `Thread` open.
    thread_url: Option<String>,
}

async fn firing_items(
    current: &CurrentMember,
    routine: &Routine,
    firings: &[RoutineFiring],
) -> laravel::Result<HashMap<i64, FiringItem>> {
    let statuses = statuses(firings).await?;
    let mut items = HashMap::new();
    for (firing, status) in firings.iter().zip(statuses) {
        let run = match firing.run_id {
            Some(id) => Some(Run::find_or_fail(id).await?),
            None => None,
        };
        let thread_url = match &run {
            Some(run) => Channel::find_or_fail(run.channel_id)
                .await?
                .parent_message_id
                .map(|parent| {
                    format!(
                        "/workspaces/{}/channels/{}?thread={parent}",
                        current.workspace.id, routine.channel_id
                    )
                }),
            None => None,
        };
        items.insert(
            firing.id,
            FiringItem {
                id: firing.id,
                scheduled_at: firing.scheduled_at,
                manual: firing.manual,
                status,
                reason: match &firing.notice {
                    Some(notice) => Some(notice.reason(current.user.language())),
                    None => firing
                        .reason
                        .as_deref()
                        .map(|reason| tr(current.user.language(), reason).into_owned()),
                },
                tokens: run
                    .as_ref()
                    .map(|run| run.input_tokens + run.cache_write_tokens + run.output_tokens),
                thread_url,
            },
        );
    }

    Ok(items)
}
