//! The `Quadro` of a `Task` in the InteractivePlan and what a `Member` does on it. Every change holds the locks of the
//! `Task`, as its `Message`s do, and tells the `Board` after the commit.

use std::collections::HashMap;

use laravel::db;
use laravel::model::{create, update};
use serde_json::{Value, json};

use crate::actions::messages::{lock, publish_plan_message};
use crate::actions::tasks::{self, post_member_notice};
use crate::models::{
    Agent, BoardColumn, Channel, ColumnKind, DecisionNode, DecisionNodeDependency, InteractivePlan, InterviewStyle,
    Member, Message, NodeSituation, Notice, PlanState, Run, RunStatus, Task, User, WikiPage,
};

#[derive(Debug, thiserror::Error)]
pub enum PlanError {
    #[error("A Task não está no InteractivePlan.")]
    NotHere,
    #[error("O Quadro não aceita esta ação agora.")]
    WrongState,
    #[error("Este nó não aceita resposta agora: ele não está na Fronteira da entrevista.")]
    NotOnFrontier,
    #[error("A resposta não vale para este nó: escolha uma opção dele ou escreva de 1 a 8.000 caracteres.")]
    BadAnswer,
    #[error("Não há rascunho para enviar.")]
    NothingToSend,
    #[error("O Agent já tem um Run na fila ou trabalhando nesta Task. Espere o fim dele.")]
    RunOnTheWay,
    #[error("{0}")]
    Database(laravel::Error),
}

// `laravel::Error` isn't a `std::error::Error`, so thiserror's `#[from]` can't derive this.
impl From<laravel::Error> for PlanError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

/// The `Quadro` of a `Task` that enters the InteractivePlan: the first entry creates it, every entry opens it again.
pub(crate) async fn on_entry(task: &Task, style: Option<InterviewStyle>) -> laravel::Result<InteractivePlan> {
    match of_task(task.id).await? {
        Some(mut plan) => {
            let style = style.unwrap_or(plan.style);
            update!(plan {
                style: style,
                state: PlanState::Open
            })
            .await?;

            Ok(plan)
        }
        None => {
            create!(InteractivePlan {
                task_id: task.id,
                style: style.unwrap_or_default(),
            })
            .await
        }
    }
}

/// Moves the Quadros of the three old styles to `alinhar` and `desbravar`. The `Model` cannot read the old values, so
/// the SQL is direct.
pub async fn rename_old_styles() -> laravel::Result<()> {
    db::transaction(async |_| {
        db::query!("UPDATE interactive_plans SET style = 'alinhar' WHERE style IN ('grill_me', 'grill_with_docs')")
            .update()
            .await?;
        db::query!("UPDATE interactive_plans SET style = 'desbravar' WHERE style = 'wayfinder'")
            .update()
            .await?;

        Ok(())
    })
    .await
}

pub async fn rename_old_kinds() -> laravel::Result<()> {
    db::transaction(async |_| {
        db::query!("UPDATE decision_nodes SET kind = 'interview' WHERE kind = 'grilling'")
            .update()
            .await?;
        db::query!("UPDATE decision_nodes SET kind = 'task' WHERE kind = 'prototype'")
            .update()
            .await?;

        Ok(())
    })
    .await
}

pub async fn of_task(task_id: i64) -> laravel::Result<Option<InteractivePlan>> {
    InteractivePlan::query()
        .filter(InteractivePlan::task_id.eq(task_id))
        .first()
        .await
}

/// The `Quadro` of a `Task` that is in the InteractivePlan, read under the locks of the caller.
async fn here(task_id: i64) -> Result<(Task, InteractivePlan), PlanError> {
    let task = Task::find_or_fail(task_id).await?;
    let column = BoardColumn::find_or_fail(task.column_id).await?;
    if column.kind != ColumnKind::InteractivePlan {
        return Err(PlanError::NotHere);
    }
    let plan = of_task(task.id).await?.ok_or(PlanError::NotHere)?;

    Ok((task, plan))
}

/// The next `Run` reads the protocol of the new style; the nodes that exist stay.
pub async fn change_style(member: &Member, task: &Task, style: InterviewStyle) -> Result<(), PlanError> {
    let root_id = Channel::find_or_fail(task.channel_id).await?.root_id();
    db::transaction(async |tx| {
        lock(root_id).await?;
        let mut thread = lock(task.channel_id).await?;
        let (_, mut plan) = match here(task.id).await {
            Ok(found) => found,
            Err(refusal) => return Ok(Err(refusal)),
        };
        if plan.state != PlanState::Open {
            return Ok(Err(PlanError::WrongState));
        }
        update!(plan { style: style }).await?;
        post_member_notice(tx, &mut thread, member, Notice::PlanStyleChanged { style }).await?;

        Ok(Ok(()))
    })
    .await??;

    tasks::publish_thread(task.channel_id).await?;

    Ok(())
}

const ANSWER_LIMIT: usize = 8_000;

/// The node `node_id` of the `Quadro` of the `Task`; `None` when it is of another `Quadro`.
pub async fn node_of(task: &Task, node_id: i64) -> laravel::Result<Option<DecisionNode>> {
    let Some(plan) = of_task(task.id).await? else {
        return Ok(None);
    };

    Ok(DecisionNode::find(node_id)
        .await?
        .filter(|node| node.interactive_plan_id == plan.id))
}

/// A node of the Fronteira: `open`, of a kind a `Member` answers, with every dependency `settled`.
async fn on_frontier(node: &DecisionNode) -> laravel::Result<bool> {
    if node.situation != NodeSituation::Open || !node.kind.takes_answer() {
        return Ok(false);
    }
    let waiting: Vec<i64> = DecisionNodeDependency::query()
        .filter(DecisionNodeDependency::decision_node_id.eq(node.id))
        .get()
        .await?
        .into_iter()
        .map(|edge| edge.depends_on_id)
        .collect();
    if waiting.is_empty() {
        return Ok(true);
    }

    Ok(!DecisionNode::query()
        .filter(DecisionNode::id.is_in(&waiting) & DecisionNode::situation.ne(NodeSituation::Settled))
        .exists()
        .await?)
}

/// The answer as the node takes it: a key of its options, a text, or both.
fn answer(
    node: &DecisionNode,
    option: Option<&str>,
    text: Option<&str>,
) -> Result<(Option<String>, Option<String>), PlanError> {
    let text = text.map(str::trim).filter(|text| !text.is_empty());
    if text.is_some_and(|text| text.chars().count() > ANSWER_LIMIT || text.contains('\0')) {
        return Err(PlanError::BadAnswer);
    }
    if option.is_some_and(|key| !node.options.0.iter().any(|choice| choice.key == key)) {
        return Err(PlanError::BadAnswer);
    }
    if option.is_none() && text.is_none() {
        return Err(PlanError::BadAnswer);
    }

    Ok((option.map(str::to_owned), text.map(str::to_owned)))
}

/// Takes the locks of the `Task`, then runs `change` on its `Quadro` in the InteractivePlan and tells the `Board`.
async fn on_plan(
    task: &Task,
    change: impl AsyncFnOnce(InteractivePlan) -> laravel::Result<Result<(), PlanError>>,
) -> Result<(), PlanError> {
    let root_id = Channel::find_or_fail(task.channel_id).await?.root_id();
    db::transaction(async |_| {
        lock(root_id).await?;
        lock(task.channel_id).await?;
        match here(task.id).await {
            Ok((_, plan)) => change(plan).await,
            Err(refusal) => Ok(Err(refusal)),
        }
    })
    .await??;
    tasks::publish_thread(task.channel_id).await?;

    Ok(())
}

/// The draft of `member` on a node of the Fronteira. The last `Member` who writes replaces the draft before.
pub async fn save_draft(
    member: &Member,
    task: &Task,
    node_id: i64,
    option: Option<String>,
    text: Option<String>,
) -> Result<(), PlanError> {
    on_plan(task, async |plan| {
        if plan.state != PlanState::Open {
            return Ok(Err(PlanError::WrongState));
        }
        let mut node = DecisionNode::find_or_fail(node_id).await?;
        if !on_frontier(&node).await? {
            return Ok(Err(PlanError::NotOnFrontier));
        }
        let (option, text) = match answer(&node, option.as_deref(), text.as_deref()) {
            Ok(answer) => answer,
            Err(refusal) => return Ok(Err(refusal)),
        };
        update!(node {
            draft_option: option,
            draft_text: text,
            draft_member_id: Some(member.id),
        })
        .await?;

        Ok(Ok(()))
    })
    .await
}

pub async fn clear_draft(task: &Task, node_id: i64) -> Result<(), PlanError> {
    on_plan(task, async |plan| {
        if plan.state != PlanState::Open {
            return Ok(Err(PlanError::WrongState));
        }
        let mut node = DecisionNode::find_or_fail(node_id).await?;
        update!(node {
            draft_option: None,
            draft_text: None,
            draft_member_id: None,
        })
        .await?;

        Ok(Ok(()))
    })
    .await
}

/// Sends every draft as the answers of the next round: a `question` is decided, a `task` keeps the answer and
/// waits for the `Agent`. One invalid draft refuses the whole round. The `Message` starts the `Run`.
pub async fn send_round(member: &Member, task: &Task) -> Result<(), PlanError> {
    let thread = Channel::find_or_fail(task.channel_id).await?;
    publish_plan_message(member, &thread, None, async |_| {
        let mut plan = match here(task.id).await {
            Ok((_, plan)) => plan,
            Err(refusal) => return Ok(Err(refusal)),
        };
        if plan.state != PlanState::Open {
            return Ok(Err(PlanError::WrongState));
        }
        let drafts: Vec<DecisionNode> = nodes_of(plan.id)
            .await?
            .into_iter()
            .filter(|node| node.draft_option.is_some() || node.draft_text.is_some())
            .collect();
        if drafts.is_empty() {
            return Ok(Err(PlanError::NothingToSend));
        }
        let mut answers = Vec::new();
        for node in &drafts {
            if !on_frontier(node).await? {
                return Ok(Err(PlanError::NotOnFrontier));
            }
            match answer(node, node.draft_option.as_deref(), node.draft_text.as_deref()) {
                Ok(answer) => answers.push(answer),
                Err(refusal) => return Ok(Err(refusal)),
            }
        }
        let round = plan.round + 1;
        let mut body = format!("Respostas da rodada {round}:");
        for (mut node, (option, text)) in drafts.into_iter().zip(answers) {
            body.push_str(&format!("\n- {} → {}", node.title, answer_line(&node, &option, &text)));
            let situation = match node.kind {
                crate::models::NodeKind::Question => NodeSituation::Settled,
                _ => node.situation,
            };
            update!(node {
                situation: situation,
                answer_option: option,
                answer_text: text,
                answered_by_member_id: Some(member.id),
                answered_round: Some(round),
                draft_option: None,
                draft_text: None,
                draft_member_id: None,
            })
            .await?;
        }
        update!(plan { round: round }).await?;

        Ok(Ok(body))
    })
    .await??;
    tasks::publish_thread(task.channel_id).await?;

    Ok(())
}

/// "B (Link). O texto", "B (Link)" or "O texto".
fn answer_line(node: &DecisionNode, option: &Option<String>, text: &Option<String>) -> String {
    let chosen = option.as_ref().map(|key| {
        let label = node
            .options
            .0
            .iter()
            .find(|choice| &choice.key == key)
            .map(|choice| choice.label.as_str())
            .unwrap_or_default();
        format!("{key} ({label})")
    });

    match (chosen, text) {
        (Some(chosen), Some(text)) => format!("{chosen}. {text}"),
        (Some(chosen), None) => chosen,
        (None, Some(text)) => text.clone(),
        (None, None) => String::new(),
    }
}

/// A `Dúvida` of `member` on a node: it starts a `Run` at once and decides nothing.
pub async fn ask_doubt(member: &Member, task: &Task, node_id: i64, text: &str) -> Result<(), PlanError> {
    let thread = Channel::find_or_fail(task.channel_id).await?;
    let text = text.trim().to_owned();
    publish_plan_message(member, &thread, Some(node_id), async |_| {
        let plan = match here(task.id).await {
            Ok((_, plan)) => plan,
            Err(refusal) => return Ok(Err(refusal)),
        };
        if !matches!(plan.state, PlanState::Open | PlanState::Closing) {
            return Ok(Err(PlanError::WrongState));
        }
        if DecisionNode::find_or_fail(node_id).await?.situation == NodeSituation::Discarded {
            return Ok(Err(PlanError::WrongState));
        }

        Ok(Ok(text))
    })
    .await??;
    tasks::publish_thread(task.channel_id).await?;

    Ok(())
}

/// The `Quadro` leaves with the `Task` when the `Handoff` of `complete_task` takes it out of the InteractivePlan.
pub(crate) async fn close(task_id: i64) -> laravel::Result<()> {
    if let Some(mut plan) = of_task(task_id).await? {
        update!(plan {
            state: PlanState::Closed
        })
        .await?;
    }

    Ok(())
}

/// The end is confirmed and the DecisionDocument was written after the last confirmation and still exists:
/// `complete_task` may go.
pub(crate) async fn documented(task: &Task) -> laravel::Result<bool> {
    Ok(of_task(task.id).await?.is_some_and(|plan| {
        plan.state == PlanState::Confirmed
            && plan.wiki_page_id.is_some()
            && matches!((plan.document_at, plan.confirmed_at), (Some(document), Some(confirmed)) if document > confirmed)
    }))
}

/// A `Run` of the `Agent` of the `Column` that is queued or working in the thread of the `Task`.
async fn run_on_the_way(task: &Task) -> laravel::Result<bool> {
    let column = BoardColumn::find_or_fail(task.column_id).await?;
    let Some(agent_id) = column.agent_id else {
        return Ok(false);
    };

    Run::query()
        .filter(
            Run::channel_id.eq(task.channel_id)
                & Run::agent_id.eq(agent_id)
                & Run::status.is_in([RunStatus::Queued, RunStatus::Running]),
        )
        .exists()
        .await
}

/// Changes the state of the `Quadro` with a `Message` of `member` that starts the `Run` of the `Column`.
async fn with_message(
    member: &Member,
    task: &Task,
    change: impl AsyncFnOnce(InteractivePlan) -> laravel::Result<Result<String, PlanError>>,
) -> Result<(), PlanError> {
    let thread = Channel::find_or_fail(task.channel_id).await?;
    publish_plan_message(member, &thread, None, async |_| match here(task.id).await {
        Ok((_, plan)) => change(plan).await,
        Err(refusal) => Ok(Err(refusal)),
    })
    .await??;
    tasks::publish_thread(task.channel_id).await?;

    Ok(())
}

/// "Confirmar fim": the `Agent` writes the DecisionDocument in the `Run` this starts.
pub async fn confirm_close(member: &Member, task: &Task) -> Result<(), PlanError> {
    with_message(member, task, async |mut plan| {
        if plan.state != PlanState::Closing {
            return Ok(Err(PlanError::WrongState));
        }
        update!(plan {
            state: PlanState::Confirmed,
            confirmed_at: Some(laravel::now()),
        })
        .await?;

        Ok(Ok("Fim confirmado".to_owned()))
    })
    .await
}

/// "Continuar entrevista": the `Quadro` opens again. Refused while a `Run` may still write the DecisionDocument.
pub async fn continue_interview(member: &Member, task: &Task, text: Option<&str>) -> Result<(), PlanError> {
    let text = text.map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned);
    with_message(member, task, async |mut plan| {
        match plan.state {
            PlanState::Closing => {}
            PlanState::Confirmed if !run_on_the_way(task).await? => {}
            PlanState::Confirmed => return Ok(Err(PlanError::RunOnTheWay)),
            _ => return Ok(Err(PlanError::WrongState)),
        }
        update!(plan { state: PlanState::Open }).await?;

        Ok(Ok(match &text {
            Some(text) => format!("Continuar entrevista\n\n{text}"),
            None => "Continuar entrevista".to_owned(),
        }))
    })
    .await
}

/// "Pedir o documento de novo", when the `Run` after the confirmation ended without it.
pub async fn request_document(member: &Member, task: &Task) -> Result<(), PlanError> {
    with_message(member, task, async |plan| {
        if plan.state != PlanState::Confirmed {
            return Ok(Err(PlanError::WrongState));
        }
        if run_on_the_way(task).await? {
            return Ok(Err(PlanError::RunOnTheWay));
        }

        Ok(Ok("Grave o DecisionDocument".to_owned()))
    })
    .await
}

/// The `Dúvida`s of each node and their answers, in the order of the thread.
async fn doubts_of(plan_id: i64) -> laravel::Result<HashMap<i64, Vec<Value>>> {
    let ids: Vec<i64> = nodes_of(plan_id).await?.iter().map(|node| node.id).collect();
    let mut map: HashMap<i64, Vec<Value>> = HashMap::new();
    if ids.is_empty() {
        return Ok(map);
    }
    let mut names = Names::default();
    for message in Message::query()
        .filter(Message::decision_node_id.is_in(&ids))
        .order_by(Message::sequence)
        .get()
        .await?
    {
        let author = match message.agent_id {
            Some(agent_id) => format!("@{}", Agent::find_or_fail(agent_id).await?.name),
            None => names.of(message.member_id).await?["name"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
        };
        map.entry(message.decision_node_id.unwrap_or_default())
            .or_default()
            .push(json!({
                "id": message.id,
                "text": message.body,
                "author": author,
                "from_agent": message.agent_id.is_some(),
                "answered": message.doubt_answered_at.is_some(),
            }));
    }

    Ok(map)
}

/// The `Dúvida`s no `Agent` answered yet, as `plan_read` lists them.
pub(crate) async fn open_doubts(plan_id: i64) -> laravel::Result<Vec<Value>> {
    let ids: Vec<i64> = nodes_of(plan_id).await?.iter().map(|node| node.id).collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut names = Names::default();
    let mut doubts = Vec::new();
    for message in Message::query()
        .filter(
            Message::decision_node_id.is_in(&ids)
                & Message::member_id.is_not_null()
                & Message::doubt_answered_at.is_null(),
        )
        .order_by(Message::sequence)
        .get()
        .await?
    {
        doubts.push(json!({
            "id": message.id,
            "node_id": message.decision_node_id,
            "text": message.body,
            "member": names.of(message.member_id).await?,
        }));
    }

    Ok(doubts)
}

/// The `Quadro` as the interface shows it; `None` when the `Task` never entered the InteractivePlan.
pub async fn payload(task: &Task) -> laravel::Result<Option<Value>> {
    let Some(plan) = of_task(task.id).await? else {
        return Ok(None);
    };
    let column = BoardColumn::find_or_fail(task.column_id).await?;
    let here = column.kind == ColumnKind::InteractivePlan;
    let nodes = nodes_of(plan.id).await?;
    let dependencies = dependencies_of(plan.id).await?;
    let mut doubts = doubts_of(plan.id).await?;
    let mut names = Names::default();
    let mut listed = Vec::new();
    for node in &nodes {
        let draft = match node.draft_member_id {
            Some(_) if node.draft_option.is_some() || node.draft_text.is_some() => json!({
                "option": node.draft_option,
                "text": node.draft_text,
                "member": names.of(node.draft_member_id).await?,
            }),
            _ => Value::Null,
        };
        let mut value = node_json(node, &dependencies, &mut names).await?;
        value["draft"] = draft;
        value["doubts"] = json!(doubts.remove(&node.id).unwrap_or_default());
        listed.push(value);
    }
    let wiki_page = match plan.wiki_page_id {
        Some(id) => WikiPage::find(id)
            .await?
            .map(|page| json!({ "id": page.id, "title": page.title })),
        None => None,
    };

    Ok(Some(json!({
        "id": plan.id,
        "task_id": task.id,
        "style": plan.style,
        "state": plan.state,
        "round": plan.round,
        "destination": plan.destination,
        "editable": here && matches!(plan.state, PlanState::Open | PlanState::Closing),
        "here": here,
        "wiki_page": wiki_page,
        "closing_summary": plan.closing_summary,
        "nodes": listed,
    })))
}

pub(crate) async fn nodes_of(plan_id: i64) -> laravel::Result<Vec<DecisionNode>> {
    DecisionNode::query()
        .filter(DecisionNode::interactive_plan_id.eq(plan_id))
        .order_by(DecisionNode::id)
        .get()
        .await
}

/// Each node of the `Quadro` with the ids it depends on.
pub(crate) async fn dependencies_of(plan_id: i64) -> laravel::Result<HashMap<i64, Vec<i64>>> {
    let ids: Vec<i64> = nodes_of(plan_id).await?.iter().map(|node| node.id).collect();
    let mut map: HashMap<i64, Vec<i64>> = HashMap::new();
    if ids.is_empty() {
        return Ok(map);
    }
    for edge in DecisionNodeDependency::query()
        .filter(DecisionNodeDependency::decision_node_id.is_in(&ids))
        .order_by(DecisionNodeDependency::depends_on_id)
        .get()
        .await?
    {
        map.entry(edge.decision_node_id).or_default().push(edge.depends_on_id);
    }

    Ok(map)
}

/// A node without its draft, as the `Agent` reads it too.
pub(crate) async fn node_json(
    node: &DecisionNode,
    dependencies: &HashMap<i64, Vec<i64>>,
    names: &mut Names,
) -> laravel::Result<Value> {
    Ok(json!({
        "id": node.id,
        "kind": node.kind,
        "situation": node.situation,
        "parent_id": node.parent_id,
        "depends_on": dependencies.get(&node.id).cloned().unwrap_or_default(),
        "title": node.title,
        "question": node.question,
        "options": node.options.0,
        "recommended": node.recommended,
        "reason": node.reason,
        "resolution": node.resolution,
        "answer_option": node.answer_option,
        "answer_text": node.answer_text,
        "answered_by": names.of(node.answered_by_member_id).await?,
        "answered_round": node.answered_round,
    }))
}

/// The names of `Member`s, read once per payload.
#[derive(Default)]
pub(crate) struct Names(HashMap<i64, Value>);

impl Names {
    pub(crate) async fn of(&mut self, member_id: Option<i64>) -> laravel::Result<Value> {
        let Some(id) = member_id else {
            return Ok(Value::Null);
        };
        if let Some(found) = self.0.get(&id) {
            return Ok(found.clone());
        }
        let name = match Member::find(id).await? {
            Some(member) => User::find_or_fail(member.user_id).await?.name,
            None => String::new(),
        };
        let value = json!({ "id": id, "name": name });
        self.0.insert(id, value.clone());

        Ok(value)
    }
}
