//! The tools of the `Quadro` for the `Agent` of the InteractivePlan, only in the `Run` of the `Task` of its `Column`.
//! A call of `plan_write_nodes` is checked whole in memory before the first write: one refusal saves nothing.

use std::collections::{HashMap, HashSet};

use laravel::db::{self, Json};
use laravel::model::{create, update};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

use crate::actions::interactive_plans::{Names, dependencies_of, node_json, nodes_of, of_task, open_doubts};
use crate::actions::mcp_gateway::Failure;
use crate::actions::messages::{AgentPostRefused, PublishTarget, lock, publish_from_agent};
use crate::actions::tasks::{self, of_thread};
use crate::actions::wiki::{self, WriteError, Writer};
use crate::models::{
    Agent, Channel, ColumnKind, DecisionNode, DecisionNodeDependency, InteractivePlan, InterviewStyle, Message,
    NodeKind, NodeOption, NodeSituation, PlanState, Run, RunStatus, Task, WikiPage,
};

const TEXT_LIMIT: usize = 8_000;
const TITLE_LIMIT: usize = 120;
const DESTINATION_LIMIT: usize = 2_000;
const NODES_PER_CALL: usize = 30;
const SUMMARY_LIMIT: usize = 2_000;
const WIKI_TITLE_LIMIT: usize = 120;
const OPTION_KEYS: [&str; 5] = ["A", "B", "C", "D", "E"];

/// The `Quadro` this `Run` works on: the `Run` is of the `Agent` of the InteractivePlan, and the `Task` has not left.
async fn own_plan(run: &Run, agent: &Agent) -> laravel::Result<Option<(Task, InteractivePlan)>> {
    let thread = Channel::find_or_fail(run.channel_id).await?;
    let Some((task, _)) = of_thread(&thread).await?.filter(|(task, column)| {
        column.kind == ColumnKind::InteractivePlan
            && column.agent_id == Some(agent.id)
            && run.task_entry == Some(task.entry)
    }) else {
        return Ok(None);
    };

    Ok(of_task(task.id).await?.map(|plan| (task, plan)))
}

pub(crate) async fn definitions(run: &Run, agent: &Agent) -> laravel::Result<Vec<Value>> {
    let Some((_, plan)) = own_plan(run, agent).await? else {
        return Ok(Vec::new());
    };
    let pointer = json!({ "oneOf": [{ "type": "integer" }, { "type": "string" }] });
    let mut write = json!({ "type": "object", "required": ["nodes"], "properties": {
        "nodes": { "type": "array", "maxItems": NODES_PER_CALL, "items": { "type": "object", "properties": {
            "id": { "type": "integer", "description": "The node to change. Only the keys you send change." },
            "ref": { "type": "string", "description": "A name for a new node, to cite it in this same call." },
            "kind": { "type": "string", "enum": ["question", "research", "prototype", "grilling", "task"] },
            "title": { "type": "string", "maxLength": TITLE_LIMIT },
            "question": { "type": "string" },
            "options": { "type": "array", "maxItems": 5, "items": { "type": "object", "required": ["key", "label", "consequence"], "properties": {
                "key": { "type": "string", "enum": OPTION_KEYS },
                "label": { "type": "string" },
                "consequence": { "type": "string" },
            } } },
            "recommended": { "type": ["string", "null"], "description": "The key of one of the options." },
            "depends_on": { "type": "array", "items": pointer },
            "parent": { "description": "The grilling ticket this question belongs to: an id or a ref.", "oneOf": [{ "type": "integer" }, { "type": "string" }, { "type": "null" }] },
            "situation": { "type": "string", "enum": ["open", "fog", "out_of_scope", "discarded"] },
            "reason": { "type": "string", "description": "Why the node is discarded." },
            "resolution": { "type": "string", "description": "Resolves a ticket: it becomes settled." },
        } } },
    } });
    if plan.style == InterviewStyle::Desbravar {
        write["properties"]["destination"] = json!({
            "type": "string",
            "maxLength": DESTINATION_LIMIT,
            "description": "What reaching the end of the map looks like.",
        });
    }

    Ok(vec![
        json!({
            "name": "plan_read",
            "description": "Read the Quadro of this task: its style, state, round and every node with its answer. `document` is the title of the DecisionDocument when this Quadro already has one.",
            "inputSchema": { "type": "object", "properties": {} },
        }),
        json!({
            "name": "plan_propose_close",
            "description": "Propose the end of the interview, when no node is open or in fog. A person confirms it.",
            "inputSchema": { "type": "object", "required": ["summary"], "properties": {
                "summary": { "type": "string", "maxLength": SUMMARY_LIMIT, "description": "What was decided, in short." },
            } },
        }),
        json!({
            "name": "plan_write_document",
            "description": "After a person confirms the end, write the DecisionDocument: a wiki page of this channel, in Markdown. A new call writes a new revision of the same page.",
            "inputSchema": { "type": "object", "required": ["content"], "properties": {
                "content": { "type": "string", "description": "Markdown, up to 100 KB." },
            } },
        }),
        json!({
            "name": "plan_reply",
            "description": "Answer a doubt of a person on a node. The answer goes to the thread, under the node.",
            "inputSchema": { "type": "object", "required": ["doubt", "text"], "properties": {
                "doubt": { "type": "integer", "description": "The id of the doubt, as plan_read lists it." },
                "text": { "type": "string" },
            } },
        }),
        json!({
            "name": "plan_write_nodes",
            "description": "Create or change nodes of the Quadro of this task in one call. A refusal saves nothing.",
            "inputSchema": write,
        }),
    ])
}

pub(crate) async fn run(run: &Run, agent: &Agent, name: &str, arguments: &Value) -> Result<String, Failure> {
    let (task, plan) = own_plan(run, agent)
        .await?
        .ok_or_else(|| Failure::Tool("This run has no Quadro of its own.".to_owned()))?;

    match name {
        "plan_read" => read(&plan).await,
        "plan_write_nodes" => write_nodes(run, agent, &task, arguments).await,
        "plan_reply" => reply(run, &task, &plan, arguments).await,
        "plan_propose_close" => propose_close(run, agent, &task, arguments).await,
        "plan_write_document" => write_document(agent, &task, &plan, arguments).await,
        _ => Err(Failure::Tool("There is no tool with that name.".to_owned())),
    }
}

fn unavailable(plan: &InteractivePlan, tool: &str) -> Failure {
    Failure::Tool(format!("The plan is {}: {tool} is not available.", plan.state.key()))
}

async fn read(plan: &InteractivePlan) -> Result<String, Failure> {
    let dependencies = dependencies_of(plan.id).await?;
    let mut names = Names::default();
    let mut nodes = Vec::new();
    for node in nodes_of(plan.id).await? {
        nodes.push(node_json(&node, &dependencies, &mut names).await?);
    }
    let document = match plan.wiki_page_id {
        Some(id) => WikiPage::find(id).await?.map(|page| page.title),
        None => None,
    };
    let quadro = json!({
        "style": plan.style.key(),
        "state": plan.state.key(),
        "round": plan.round,
        "destination": plan.destination,
        "document": document,
        "nodes": nodes,
        "doubts": open_doubts(plan.id).await?,
    });

    Ok(serde_json::to_string_pretty(&quadro).unwrap_or_default())
}

/// Posts the answer as the `Agent`, then ties it to the node and marks the `Dúvida` as answered.
async fn reply(run: &Run, task: &Task, plan: &InteractivePlan, arguments: &Value) -> Result<String, Failure> {
    let refused = |message: &str| Failure::Tool(message.to_owned());
    if !matches!(plan.state, PlanState::Open | PlanState::Closing) {
        return Err(unavailable(plan, "plan_reply"));
    }
    let text = arguments["text"].as_str().unwrap_or_default().trim().to_owned();
    if text.is_empty() || text.chars().count() > TEXT_LIMIT || text.contains('\0') {
        return Err(refused("`text` needs 1 to 8000 characters."));
    }
    let nodes: Vec<i64> = nodes_of(plan.id).await?.iter().map(|node| node.id).collect();
    let doubt = Message::find(arguments["doubt"].as_i64().unwrap_or_default())
        .await?
        .filter(|message| message.member_id.is_some())
        .filter(|message| message.decision_node_id.is_some_and(|id| nodes.contains(&id)))
        .ok_or_else(|| refused("This Quadro has no doubt with that id."))?;
    let thread = Channel::find_or_fail(task.channel_id).await?;
    // The check, the answer and the mark commit together: a failed call leaves no answer and no repeated one.
    db::transaction(async |_| {
        lock(thread.root_id()).await?;
        lock(thread.id).await?;
        let mut doubt = Message::query()
            .filter(Message::id.eq(doubt.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        if doubt.doubt_answered_at.is_some() {
            return Ok(Err(refused("This doubt already has an answer.")));
        }
        let answer_id = match publish_from_agent(run.id, PublishTarget::Conversation(&thread), &text, &[]).await? {
            Ok(id) => id,
            Err(AgentPostRefused::Gone | AgentPostRefused::InvalidAttachments) => {
                return Ok(Err(refused("This Run can no longer use tools.")));
            }
        };
        let mut answer = Message::find_or_fail(answer_id).await?;
        update!(answer {
            decision_node_id: doubt.decision_node_id
        })
        .await?;
        update!(doubt {
            doubt_answered_at: Some(laravel::now())
        })
        .await?;

        Ok(Ok(()))
    })
    .await??;
    tasks::publish_thread(task.channel_id).await?;

    Ok("Answered. The answer is in the thread, under the node.".to_owned())
}

/// `closing` with a short summary, when no node is `open` or `fog` anywhere on the `Quadro`.
async fn propose_close(run: &Run, agent: &Agent, task: &Task, arguments: &Value) -> Result<String, Failure> {
    let summary = arguments["summary"].as_str().unwrap_or_default().trim().to_owned();
    if summary.is_empty() || summary.chars().count() > SUMMARY_LIMIT || summary.contains('\0') {
        return Err(Failure::Tool("`summary` needs 1 to 2000 characters.".to_owned()));
    }
    let root_id = Channel::find_or_fail(task.channel_id).await?.root_id();
    let outcome = db::transaction(async |_| {
        lock(root_id).await?;
        lock(task.channel_id).await?;
        let Some((_, mut plan)) = own_plan(run, agent).await? else {
            return Ok(Err(Failure::Tool("This run has no Quadro of its own.".to_owned())));
        };
        if plan.state != PlanState::Open {
            return Ok(Err(unavailable(&plan, "plan_propose_close")));
        }
        let waiting: Vec<String> = nodes_of(plan.id)
            .await?
            .into_iter()
            .filter(|node| matches!(node.situation, NodeSituation::Open | NodeSituation::Fog))
            .map(|node| {
                format!(
                    "\"{}\" (node {}, {})",
                    node.title,
                    node.id,
                    situation_key(node.situation)
                )
            })
            .collect();
        if !waiting.is_empty() {
            return Ok(Err(Failure::Tool(format!(
                "These nodes are still open or in fog: {}. Settle, discard or put them out of scope first.",
                waiting.join(", ")
            ))));
        }
        update!(plan {
            state: PlanState::Closing,
            closing_summary: Some(summary.clone()),
        })
        .await?;

        Ok(Ok(()))
    })
    .await?;
    outcome?;
    tasks::publish_thread(task.channel_id).await?;

    Ok("Proposed. A person confirms the end; then write the DecisionDocument.".to_owned())
}

/// The title of a new DecisionDocument: no `[` or `]`, at most 120 characters with the suffix of the `attempt`.
fn changed_meanwhile() -> Failure {
    Failure::Tool("The Quadro changed while the page was written: read it again.".to_owned())
}

fn document_title(task: &Task, attempt: u32) -> String {
    let base = format!("Task {} · Decisões: {}", task.id, task.title.replace(['[', ']'], ""));
    let base = base.split_whitespace().collect::<Vec<_>>().join(" ");
    let suffix = match attempt {
        1 => String::new(),
        n => format!(" ({n})"),
    };
    let room = WIKI_TITLE_LIMIT - suffix.chars().count();
    if base.chars().count() <= room {
        return format!("{base}{suffix}");
    }
    let cut: String = base.chars().take(room - 1).collect();

    format!("{}…{suffix}", cut.trim_end())
}

/// Creates the DecisionDocument in the `Channel` of the `Task`, or writes a new revision of the page it already has.
async fn write_document(
    agent: &Agent,
    task: &Task,
    plan: &InteractivePlan,
    arguments: &Value,
) -> Result<String, Failure> {
    if plan.state != PlanState::Confirmed {
        return Err(unavailable(plan, "plan_write_document"));
    }
    let content = arguments["content"].as_str().unwrap_or_default();
    let refused = |error: WriteError| {
        Failure::Tool(match error {
            WriteError::Invalid(reason) => reason.to_owned(),
            WriteError::Conflict(_) | WriteError::Taken => "The page changed meanwhile: call again.".to_owned(),
        })
    };
    let summary = format!(
        "Decisões do InteractivePlan da Task {} ({})",
        task.id,
        plan.style.label()
    );
    let root_id = Channel::find_or_fail(task.channel_id).await?.root_id();
    // The checks, the page and its link commit together: a refused call writes no page.
    let page = db::transaction(async |_| {
        lock(root_id).await?;
        lock(task.channel_id).await?;
        let Some(mut now) = of_task(task.id).await? else {
            return Ok(Err(changed_meanwhile()));
        };
        let entry = Task::find_or_fail(task.id).await?.entry;
        if now.state != PlanState::Confirmed || now.confirmed_at != plan.confirmed_at || entry != task.entry {
            return Ok(Err(changed_meanwhile()));
        }
        let current = match now.wiki_page_id {
            Some(id) => WikiPage::find(id).await?,
            None => None,
        };
        let page = match current {
            Some(page) => {
                let draft = wiki::Draft {
                    title: &page.title,
                    summary: &page.summary,
                    content,
                };
                match wiki::revise(page.id, &draft, page.revision, Writer::Agent(agent.id)).await? {
                    Ok(page) => page,
                    Err(error) => return Ok(Err(refused(error))),
                }
            }
            None => {
                let mut attempt = 1;
                loop {
                    let title = document_title(task, attempt);
                    let draft = wiki::Draft {
                        title: &title,
                        summary: &summary,
                        content,
                    };
                    match wiki::write(agent.workspace_id, Some(root_id), &draft, None, Writer::Agent(agent.id)).await? {
                        Ok(page) => break page,
                        Err(WriteError::Conflict(_)) if attempt < 100 => attempt += 1,
                        Err(error) => return Ok(Err(refused(error))),
                    }
                }
            }
        };
        update!(now {
            wiki_page_id: Some(page.id),
            document_at: Some(laravel::now()),
        })
        .await?;

        Ok(Ok(page))
    })
    .await??;
    tasks::publish_thread(task.channel_id).await?;

    Ok(format!(
        "Saved the DecisionDocument: [[{}]]. Now call complete_task.",
        page.title
    ))
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Hash)]
#[serde(untagged)]
enum Pointer {
    Id(i64),
    Ref(String),
}

/// One item of `nodes`. `Some(None)` is a key sent as `null`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    id: Option<i64>,
    #[serde(rename = "ref")]
    reference: Option<String>,
    kind: Option<NodeKind>,
    title: Option<String>,
    question: Option<String>,
    options: Option<Vec<NodeOption>>,
    #[serde(default, deserialize_with = "sent")]
    recommended: Option<Option<String>>,
    depends_on: Option<Vec<Pointer>>,
    #[serde(default, deserialize_with = "sent")]
    parent: Option<Option<Pointer>>,
    situation: Option<NodeSituation>,
    reason: Option<String>,
    resolution: Option<String>,
}

fn sent<'de, D: Deserializer<'de>, T: Deserialize<'de>>(deserializer: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(deserializer).map(Some)
}

/// A node as the call leaves it. A new node has a negative id until it is saved.
#[derive(Clone, Debug)]
struct Draft {
    id: i64,
    kind: NodeKind,
    situation: NodeSituation,
    title: String,
    question: String,
    options: Vec<NodeOption>,
    recommended: Option<String>,
    reason: Option<String>,
    resolution: Option<String>,
    parent: Option<i64>,
    depends_on: Vec<i64>,
    answered: bool,
    resolved_run_id: Option<i64>,
    clear_draft: bool,
    touched: bool,
}

impl Draft {
    fn of(node: &DecisionNode, depends_on: Vec<i64>) -> Self {
        Self {
            id: node.id,
            kind: node.kind,
            situation: node.situation,
            title: node.title.clone(),
            question: node.question.clone(),
            options: node.options.0.clone(),
            recommended: node.recommended.clone(),
            reason: node.reason.clone(),
            resolution: node.resolution.clone(),
            parent: node.parent_id,
            depends_on,
            answered: node.answered_by_member_id.is_some(),
            resolved_run_id: node.resolved_run_id,
            clear_draft: false,
            touched: false,
        }
    }
}

/// What a valid call changes.
struct Changes {
    nodes: Vec<Draft>,
    /// The nodes whose dependencies the call sent.
    rewired: HashSet<i64>,
    refs: Vec<(String, i64)>,
    reopen: bool,
}

async fn write_nodes(run: &Run, agent: &Agent, task: &Task, arguments: &Value) -> Result<String, Failure> {
    let items = parse(arguments)?;
    let destination = match &arguments["destination"] {
        Value::Null => None,
        Value::String(text) => Some(text.trim().to_owned()),
        _ => return Err(Failure::Tool("`destination` is a text.".to_owned())),
    };
    let root_id = Channel::find_or_fail(task.channel_id).await?.root_id();
    let outcome = db::transaction(async |_| {
        lock(root_id).await?;
        lock(task.channel_id).await?;
        let run = Run::find_or_fail(run.id).await?;
        if run.status != RunStatus::Running || run.stopping {
            return Ok(Err(Failure::Tool("This Run can no longer use tools.".to_owned())));
        }
        let Some((_, mut plan)) = own_plan(&run, agent).await? else {
            return Ok(Err(Failure::Tool("This run has no Quadro of its own.".to_owned())));
        };
        if !matches!(plan.state, PlanState::Open | PlanState::Closing) {
            return Ok(Err(unavailable(&plan, "plan_write_nodes")));
        }
        if let Some(text) = &destination {
            if plan.style != InterviewStyle::Desbravar {
                return Ok(Err(Failure::Tool(
                    "Only a map of the style desbravar has a `destination`.".to_owned(),
                )));
            }
            if text.chars().count() > DESTINATION_LIMIT || text.contains('\0') {
                return Ok(Err(Failure::Tool(
                    "`destination` takes up to 2000 characters.".to_owned(),
                )));
            }
        }
        let saved = nodes_of(plan.id).await?;
        let mut dependencies = dependencies_of(plan.id).await?;
        let current: Vec<Draft> = saved
            .iter()
            .map(|node| Draft::of(node, dependencies.remove(&node.id).unwrap_or_default()))
            .collect();
        let changes = match plan_changes(&plan, current, items, run.id) {
            Ok(changes) => changes,
            Err(refusal) => return Ok(Err(Failure::Tool(refusal))),
        };
        let refs = save(&plan, &saved, &changes).await?;
        if changes.reopen || destination.is_some() {
            let state = match changes.reopen {
                true => PlanState::Open,
                false => plan.state,
            };
            let destination = destination.clone().or(plan.destination.clone());
            update!(plan {
                state: state,
                destination: destination
            })
            .await?;
        }

        Ok(Ok(refs))
    })
    .await?;
    let refs = outcome?;
    tasks::publish_thread(task.channel_id).await?;

    let mut answer = format!("Saved {} node(s).", items_count(arguments));
    for (reference, id) in refs {
        answer.push_str(&format!("\nref {reference} is node {id}."));
    }

    Ok(answer)
}

fn items_count(arguments: &Value) -> usize {
    arguments["nodes"].as_array().map(Vec::len).unwrap_or_default()
}

fn parse(arguments: &Value) -> Result<Vec<Item>, Failure> {
    let refused = |message: String| Failure::Tool(message);
    let list = arguments["nodes"]
        .as_array()
        .ok_or_else(|| refused("`nodes` is a list of nodes.".to_owned()))?;
    if list.is_empty() || list.len() > NODES_PER_CALL {
        return Err(refused(format!(
            "`nodes` takes 1 to {NODES_PER_CALL} nodes in one call."
        )));
    }
    list.iter()
        .enumerate()
        .map(|(index, value)| {
            serde_json::from_value(value.clone()).map_err(|error| refused(format!("Node {}: {error}.", index + 1)))
        })
        .collect()
}

/// The `Quadro` after the call, or the refusal that names the item.
fn plan_changes(plan: &InteractivePlan, current: Vec<Draft>, items: Vec<Item>, run_id: i64) -> Result<Changes, String> {
    let mut nodes: Vec<Draft> = current;
    let mut refs: HashMap<String, i64> = HashMap::new();
    let mut order: Vec<(String, i64)> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if let (None, Some(reference)) = (item.id, &item.reference) {
            let temporary = -(index as i64) - 1;
            if reference.trim().is_empty() || refs.insert(reference.clone(), temporary).is_some() {
                return Err(format!(
                    "Node {}: each `ref` is a different, non-empty name.",
                    index + 1
                ));
            }
            order.push((reference.clone(), temporary));
        }
    }
    let point = |pointer: &Pointer, nodes: &[Draft]| -> Result<i64, String> {
        match pointer {
            Pointer::Id(id) if nodes.iter().any(|node| node.id == *id && *id > 0) => Ok(*id),
            Pointer::Id(id) => Err(format!("node {id} is not on this Quadro")),
            Pointer::Ref(name) => refs
                .get(name)
                .copied()
                .ok_or_else(|| format!("no node of this call has the ref {name}")),
        }
    };
    let mut seen = HashSet::new();
    let mut rewired = HashSet::new();
    let mut resolved = Vec::new();
    let mut reopen = false;
    // The new nodes go in first: an item may cite a `ref` that a later item creates.
    for (index, item) in items.iter().enumerate() {
        if item.id.is_none() {
            let draft = created(plan, item, run_id).map_err(|refusal| format!("Node {}: {refusal}.", index + 1))?;
            reopen |= draft.situation == NodeSituation::Open && plan.state == PlanState::Closing;
            nodes.push(Draft {
                id: -(index as i64) - 1,
                ..draft
            });
        }
    }
    for (index, item) in items.iter().enumerate() {
        let number = index + 1;
        let fail = |refusal: String| format!("Node {number}: {refusal}.");
        let id = match item.id {
            Some(id) => {
                if item.reference.is_some() {
                    return Err(fail(
                        "send `id` to change a node or `ref` to create one, not both".to_owned(),
                    ));
                }
                if !seen.insert(id) {
                    return Err(fail(format!("node {id} is twice in this call")));
                }
                let position = nodes
                    .iter()
                    .position(|node| node.id == id && id > 0)
                    .ok_or_else(|| fail(format!("node {id} is not on this Quadro")))?;
                let before = nodes[position].clone();
                let after = changed(&before, item, run_id).map_err(&fail)?;
                if after.resolution != before.resolution {
                    resolved.push((number, after.clone()));
                }
                nodes[position] = after;
                id
            }
            None => -(index as i64) - 1,
        };
        let position = nodes
            .iter()
            .position(|node| node.id == id)
            .expect("the node of the item");
        if let Some(parent) = &item.parent {
            let parent = match parent {
                Some(pointer) => Some(point(pointer, &nodes).map_err(&fail)?),
                None => None,
            };
            nodes[position].parent = parent;
        }
        if let Some(depends_on) = &item.depends_on {
            let mut wired = Vec::new();
            for pointer in depends_on {
                let target = point(pointer, &nodes).map_err(&fail)?;
                if !wired.contains(&target) {
                    wired.push(target);
                }
            }
            let mut before = nodes[position].depends_on.clone();
            before.sort_unstable();
            let mut after = wired.clone();
            after.sort_unstable();
            if id > 0 && before != after {
                nodes[position].clear_draft = true;
            }
            nodes[position].depends_on = wired;
            nodes[position].touched = true;
            rewired.insert(id);
        }
        if id < 0 && item.resolution.is_some() {
            resolved.push((number, nodes[position].clone()));
        }
    }
    check_shape(&nodes, &rewired)?;
    check_resolutions(plan, &nodes, &resolved, run_id)?;
    let refs = order;

    Ok(Changes {
        nodes,
        rewired,
        refs,
        reopen,
    })
}

/// A new node from its item. The parent and the dependencies come later, when every `ref` has its node.
fn created(plan: &InteractivePlan, item: &Item, run_id: i64) -> Result<Draft, String> {
    if item.reference.is_none() {
        return Err("send `id` to change a node or `ref` to create one".to_owned());
    }
    let kind = item.kind.ok_or("a new node needs `kind`")?;
    if !plan.style.has_kind(kind) {
        return Err(format!(
            "the style {} has no node of kind {}",
            plan.style.key(),
            kind_key(kind)
        ));
    }
    let title = item.title.as_deref().map(str::trim).unwrap_or_default().to_owned();
    if title.is_empty() {
        return Err("a new node needs `title`".to_owned());
    }
    let situation = item.situation.unwrap_or(NodeSituation::Open);
    if !matches!(
        situation,
        NodeSituation::Open | NodeSituation::Fog | NodeSituation::OutOfScope
    ) {
        return Err("a new node is open, fog or out_of_scope".to_owned());
    }
    let question = item.question.as_deref().map(str::trim).unwrap_or_default().to_owned();
    if question.is_empty() && situation == NodeSituation::Open {
        return Err("an open node needs `question`".to_owned());
    }
    let mut draft = Draft {
        id: 0,
        kind,
        situation,
        title,
        question,
        options: Vec::new(),
        recommended: None,
        reason: None,
        resolution: None,
        parent: None,
        depends_on: Vec::new(),
        answered: false,
        resolved_run_id: None,
        clear_draft: false,
        touched: true,
    };
    apply_texts(&mut draft, item)?;
    if let Some(resolution) = &item.resolution {
        draft.resolution = Some(resolution.trim().to_owned());
        draft.situation = NodeSituation::Settled;
        draft.resolved_run_id = Some(run_id);
    }

    Ok(draft)
}

/// An existing node with the keys of its item. Only an `open` or `fog` node changes.
fn changed(before: &Draft, item: &Item, run_id: i64) -> Result<Draft, String> {
    let id = before.id;
    if !matches!(before.situation, NodeSituation::Open | NodeSituation::Fog) {
        return Err(format!(
            "node {id} is {} and does not change",
            situation_key(before.situation)
        ));
    }
    if item.kind.is_some_and(|kind| kind != before.kind) {
        return Err(format!("the kind of node {id} does not change"));
    }
    let mut after = before.clone();
    after.touched = true;
    if let Some(title) = &item.title {
        after.title = title.trim().to_owned();
        if after.title.is_empty() {
            return Err("`title` needs 1 to 120 characters".to_owned());
        }
    }
    if let Some(question) = &item.question {
        after.question = question.trim().to_owned();
    }
    if let Some(situation) = item.situation {
        let allowed = match situation {
            NodeSituation::Open | NodeSituation::Discarded | NodeSituation::OutOfScope => true,
            NodeSituation::Fog => before.situation == NodeSituation::Fog,
            NodeSituation::Settled => false,
        };
        if !allowed {
            return Err(format!(
                "node {id} does not go from {} to {}; a ticket settles with `resolution`",
                situation_key(before.situation),
                situation_key(situation)
            ));
        }
        after.situation = situation;
    }
    if after.situation == NodeSituation::Open && after.question.is_empty() {
        return Err(format!("node {id} needs `question` to be open"));
    }
    apply_texts(&mut after, item)?;
    if let Some(resolution) = &item.resolution {
        if item.situation.is_some() {
            return Err("send `resolution` or `situation`, not both".to_owned());
        }
        after.resolution = Some(resolution.trim().to_owned());
        after.situation = NodeSituation::Settled;
        after.resolved_run_id = Some(run_id);
    }
    // A draft answers the question the Member read: new options or a new question need a new answer. A title is a label.
    if after.options != before.options || after.situation != before.situation || after.question != before.question {
        after.clear_draft = true;
    }

    Ok(after)
}

/// The texts, options and reason of an item, with their limits.
fn apply_texts(draft: &mut Draft, item: &Item) -> Result<(), String> {
    for text in [
        item.title.as_deref(),
        item.question.as_deref(),
        item.reason.as_deref(),
        item.resolution.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        if text.contains('\0') || text.chars().count() > TEXT_LIMIT {
            return Err("each text takes up to 8000 characters".to_owned());
        }
    }
    if draft.title.chars().count() > TITLE_LIMIT {
        return Err("`title` needs 1 to 120 characters".to_owned());
    }
    if let Some(options) = &item.options {
        if draft.kind != NodeKind::Question && !options.is_empty() {
            return Err("only a question has `options`".to_owned());
        }
        let mut keys = HashSet::new();
        for option in options {
            let fine = OPTION_KEYS.contains(&option.key.as_str())
                && keys.insert(option.key.clone())
                && !option.label.trim().is_empty()
                && option.label.chars().count() <= TEXT_LIMIT
                && option.consequence.chars().count() <= TEXT_LIMIT;
            if !fine {
                return Err("each option has a different key from A to E, a label and a consequence".to_owned());
            }
        }
        draft.options = options.clone();
    }
    if let Some(recommended) = &item.recommended {
        if draft.kind != NodeKind::Question && recommended.is_some() {
            return Err("only a question has `recommended`".to_owned());
        }
        draft.recommended = recommended.clone();
    }
    if let Some(key) = &draft.recommended
        && !draft.options.iter().any(|option| &option.key == key)
    {
        return Err(format!("`recommended` {key} is not one of the options"));
    }
    if let Some(reason) = &item.reason {
        draft.reason = Some(reason.trim().to_owned()).filter(|reason| !reason.is_empty());
    }
    if draft.situation == NodeSituation::Discarded && draft.reason.is_none() {
        return Err("a discarded node needs `reason`".to_owned());
    }

    Ok(())
}

/// Parents, dependencies and cycles of the `Quadro` after the call.
fn check_shape(nodes: &[Draft], rewired: &HashSet<i64>) -> Result<(), String> {
    let by_id: HashMap<i64, &Draft> = nodes.iter().map(|node| (node.id, node)).collect();
    for node in nodes.iter().filter(|node| node.touched) {
        let name = name_of(node);
        if let Some(parent) = node.parent {
            if node.kind != NodeKind::Question {
                return Err(format!("{name}: only a question has a parent."));
            }
            if by_id.get(&parent).map(|parent| parent.kind) != Some(NodeKind::Grilling) {
                return Err(format!("{name}: the parent is not a grilling ticket."));
            }
        }
        if !rewired.contains(&node.id) {
            continue;
        }
        for target in &node.depends_on {
            let situation = by_id[target].situation;
            if matches!(situation, NodeSituation::Discarded | NodeSituation::OutOfScope) {
                return Err(format!(
                    "{name}: it cannot depend on {}, which is {}.",
                    name_of(by_id[target]),
                    situation_key(situation)
                ));
            }
        }
    }
    if let Some(node) = in_a_cycle(nodes) {
        return Err(format!("{}: its dependencies make a cycle.", name_of(node)));
    }

    Ok(())
}

/// A node on a cycle of dependencies, found depth first.
fn in_a_cycle(nodes: &[Draft]) -> Option<&Draft> {
    #[derive(Clone, Copy, PartialEq)]
    enum Mark {
        Unseen,
        OnPath,
        Done,
    }
    let index: HashMap<i64, usize> = nodes.iter().enumerate().map(|(at, node)| (node.id, at)).collect();
    let mut marks = vec![Mark::Unseen; nodes.len()];
    for start in 0..nodes.len() {
        if marks[start] != Mark::Unseen {
            continue;
        }
        let mut stack = vec![(start, 0usize)];
        marks[start] = Mark::OnPath;
        while let Some((at, next)) = stack.pop() {
            let Some(target) = nodes[at].depends_on.get(next) else {
                marks[at] = Mark::Done;
                continue;
            };
            stack.push((at, next + 1));
            let target = index[target];
            match marks[target] {
                Mark::OnPath => return Some(&nodes[target]),
                Mark::Unseen => {
                    marks[target] = Mark::OnPath;
                    stack.push((target, 0));
                }
                Mark::Done => {}
            }
        }
    }

    None
}

/// The rules of a resolution: when each kind of ticket resolves, and one ticket besides `research` per `Run` of the
/// `desbravar`.
fn check_resolutions(
    plan: &InteractivePlan,
    nodes: &[Draft],
    resolved: &[(usize, Draft)],
    run_id: i64,
) -> Result<(), String> {
    for (number, node) in resolved {
        let fail = |refusal: &str| format!("Node {number}: {refusal}.");
        match node.kind {
            NodeKind::Question => return Err(fail("a person settles a question; only a ticket takes `resolution`")),
            NodeKind::Research => {}
            NodeKind::Prototype | NodeKind::Task if !node.answered => {
                return Err(fail("this ticket resolves only after a person answers it"));
            }
            NodeKind::Prototype | NodeKind::Task => {}
            NodeKind::Grilling => {
                let waiting = nodes.iter().any(|child| {
                    child.parent == Some(node.id)
                        && !matches!(child.situation, NodeSituation::Settled | NodeSituation::Discarded)
                });
                if waiting {
                    return Err(fail(
                        "this grilling ticket resolves only when its questions are settled",
                    ));
                }
            }
        }
    }
    if plan.style == InterviewStyle::Desbravar {
        let tickets = nodes
            .iter()
            .filter(|node| node.resolved_run_id == Some(run_id) && node.kind.is_ticket())
            .filter(|node| node.kind != NodeKind::Research)
            .count();
        if tickets > 1 {
            let number = resolved
                .iter()
                .rev()
                .find(|(_, node)| node.kind != NodeKind::Research)
                .map(|(number, _)| *number)
                .unwrap_or(1);
            return Err(format!(
                "Node {number}: a run of the style desbravar resolves one ticket besides research. End this run first."
            ));
        }
    }

    Ok(())
}

/// Writes the changes; the new nodes first, so each `ref` has its id. Returns the id of each `ref`.
async fn save(
    plan: &InteractivePlan,
    saved: &[DecisionNode],
    changes: &Changes,
) -> laravel::Result<Vec<(String, i64)>> {
    let mut ids: HashMap<i64, i64> = HashMap::new();
    for draft in changes.nodes.iter().filter(|draft| draft.id < 0) {
        let node = create!(DecisionNode {
            interactive_plan_id: plan.id,
            kind: draft.kind,
            situation: draft.situation,
            title: draft.title.clone(),
            question: draft.question.clone(),
            options: Json(draft.options.clone()),
            recommended: draft.recommended.clone(),
            reason: draft.reason.clone(),
            resolution: draft.resolution.clone(),
            resolved_run_id: draft.resolved_run_id,
        })
        .await?;
        ids.insert(draft.id, node.id);
    }
    let real = |id: i64| ids.get(&id).copied().unwrap_or(id);
    for draft in changes.nodes.iter().filter(|draft| draft.touched) {
        let mut node = match draft.id < 0 {
            true => DecisionNode::find_or_fail(real(draft.id)).await?,
            false => saved
                .iter()
                .find(|node| node.id == draft.id)
                .cloned()
                .expect("a saved node"),
        };
        let (draft_option, draft_text, draft_member_id) = match draft.clear_draft {
            true => (None, None, None),
            false => (node.draft_option.clone(), node.draft_text.clone(), node.draft_member_id),
        };
        update!(node {
            situation: draft.situation,
            title: draft.title.clone(),
            question: draft.question.clone(),
            options: Json(draft.options.clone()),
            recommended: draft.recommended.clone(),
            reason: draft.reason.clone(),
            resolution: draft.resolution.clone(),
            resolved_run_id: draft.resolved_run_id,
            parent_id: draft.parent.map(real),
            draft_option: draft_option,
            draft_text: draft_text,
            draft_member_id: draft_member_id,
        })
        .await?;
        if !changes.rewired.contains(&draft.id) {
            continue;
        }
        DecisionNodeDependency::query()
            .filter(DecisionNodeDependency::decision_node_id.eq(node.id))
            .delete()
            .await?;
        for target in &draft.depends_on {
            create!(DecisionNodeDependency {
                decision_node_id: node.id,
                depends_on_id: real(*target),
            })
            .await?;
        }
    }

    Ok(changes
        .refs
        .iter()
        .map(|(reference, temporary)| (reference.clone(), real(*temporary)))
        .collect())
}

fn name_of(node: &Draft) -> String {
    match node.id > 0 {
        true => format!("node {}", node.id),
        false => format!("the new node \"{}\"", node.title),
    }
}

fn kind_key(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Question => "question",
        NodeKind::Research => "research",
        NodeKind::Prototype => "prototype",
        NodeKind::Grilling => "grilling",
        NodeKind::Task => "task",
    }
}

fn situation_key(situation: NodeSituation) -> &'static str {
    match situation {
        NodeSituation::Open => "open",
        NodeSituation::Settled => "settled",
        NodeSituation::Fog => "fog",
        NodeSituation::OutOfScope => "out_of_scope",
        NodeSituation::Discarded => "discarded",
    }
}
