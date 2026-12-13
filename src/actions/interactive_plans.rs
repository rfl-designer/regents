//! The `Quadro` of a `Task` in the InteractivePlan and what a `Member` does on it. Every change holds the locks of the
//! `Task`, as its `Message`s do, and tells the `Board` after the commit.

use std::collections::HashMap;

use laravel::db;
use laravel::model::{create, update};
use serde_json::{Value, json};

use crate::actions::messages::lock;
use crate::actions::tasks::{self, post_member_notice};
use crate::models::{
    BoardColumn, Channel, ColumnKind, DecisionNode, DecisionNodeDependency, InteractivePlan, InterviewStyle, Member,
    Notice, PlanState, Task, User, WikiPage,
};

#[derive(Debug, thiserror::Error)]
pub enum PlanError {
    #[error("A Task não está no InteractivePlan.")]
    NotHere,
    #[error("O Quadro não aceita esta ação agora.")]
    WrongState,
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

/// The `Quadro` as the interface shows it; `None` when the `Task` never entered the InteractivePlan.
pub async fn payload(task: &Task) -> laravel::Result<Option<Value>> {
    let Some(plan) = of_task(task.id).await? else {
        return Ok(None);
    };
    let column = BoardColumn::find_or_fail(task.column_id).await?;
    let here = column.kind == ColumnKind::InteractivePlan;
    let nodes = nodes_of(plan.id).await?;
    let dependencies = dependencies_of(plan.id).await?;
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
