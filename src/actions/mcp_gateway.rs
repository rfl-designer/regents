//! Answers the `mcp.request`s of the bridge of a `Run`: the native tools and the proxy of the `McpServer`s. The
//! `Agent` acts as itself, and only while its `Run` runs.

use std::time::Duration;

use laravel::db::{self, Json};
use laravel::model::update;
use laravel::task;
use regents_protocol::channel::ServerMessage;
use regents_protocol::run::{ApprovalAction, ApprovalAsk};
use serde_json::{Value, json};

use crate::actions::approvals;
use crate::actions::mcp_maestro_tools;
use crate::actions::mcp_plan_tools;
use crate::actions::mcp_servers;
use crate::actions::mcp_task_tools;
use crate::actions::mcp_tools;
use crate::actions::mcp_wiki_tools;
use crate::actions::runs::publish_run;
use crate::models::{
    Agent, AgentMcpServer, ApprovalRequest, ApprovalScope, ApprovalState, DeviceGrant, McpServer, Run, RunStatus,
    ToolRisk,
};
use crate::services::device_hub::DeviceHub;
use crate::services::mcp_client;

const APPROVAL_POLL: Duration = Duration::from_millis(500);
const INPUT_LIMIT: usize = 64 * 1024;

/// The connection a request came from. A tool runs only while it is still the current one: after a drop, the daemon
/// already told the CLI that the call failed.
#[derive(Clone, Copy)]
pub struct Origin {
    pub device_id: i64,
    pub connection_id: u64,
}

pub async fn answer(
    origin: Origin,
    run_id: i64,
    request_id: u64,
    part: Option<u32>,
    method: String,
    params: Value,
) -> laravel::Result<()> {
    let result = match method.as_str() {
        "tools/list" => json!({ "tools": list(origin, run_id).await? }),
        "tools/call" => match call(origin, run_id, request_id, part, &params).await {
            Ok(result) => result,
            Err(Failure::Tool(message)) => refusal(&message),
            Err(Failure::Server(error)) => {
                tracing::error!(%error, run_id, "the gateway could not answer a tool call");
                refusal("Regents could not run this tool.")
            }
        },
        _ => refusal("Unknown method."),
    };

    let hub = laravel::resolve::<DeviceHub>().await?;
    if hub.is_current(origin.device_id, origin.connection_id) {
        hub.send(
            origin.device_id,
            ServerMessage::McpResponse {
                run_id,
                request_id,
                result,
            },
        );
    }

    Ok(())
}

/// What goes back to the CLI as the error of a tool.
pub(crate) enum Failure {
    Tool(String),
    Server(laravel::Error),
}

impl From<laravel::Error> for Failure {
    fn from(error: laravel::Error) -> Self {
        Self::Server(error)
    }
}

fn refusal(message: &str) -> Value {
    json!({ "isError": true, "content": [{ "type": "text", "text": message }] })
}

/// The `Run` that may use tools now: `Running`, not stopping, of an active `Agent` of the `Device` that asks.
pub(crate) async fn live_run(origin: Origin, run_id: i64) -> laravel::Result<Option<(Run, Agent)>> {
    let Some(run) = Run::find(run_id).await? else {
        return Ok(None);
    };
    if run.status != RunStatus::Running || run.stopping {
        return Ok(None);
    }
    let agent = Agent::find_or_fail(run.agent_id).await?;
    let Some(grant) = (match run.device_grant_id {
        Some(grant_id) => DeviceGrant::find(grant_id).await?,
        None => None,
    }) else {
        return Ok(None);
    };
    let own = grant.device_id == origin.device_id && grant.revoked_at.is_none() && !agent.is_paused();

    Ok(own.then_some((run, agent)))
}

async fn enabled(agent: &Agent) -> laravel::Result<Vec<AgentMcpServer>> {
    AgentMcpServer::query()
        .with(AgentMcpServer::mcp_server)
        .filter(AgentMcpServer::agent_id.eq(agent.id))
        .order_by(AgentMcpServer::id)
        .get()
        .await
}

/// The native tools and the tools of each enabled `McpServer` that answers now, without the `Blocked` ones. A server
/// that does not answer leaves its name in the warnings of the `Run`.
async fn list(origin: Origin, run_id: i64) -> laravel::Result<Vec<Value>> {
    let Some((run, agent)) = live_run(origin, run_id).await? else {
        return Ok(Vec::new());
    };
    let mut tools = mcp_tools::definitions(&run, &agent).await?;
    tools.extend(mcp_task_tools::definitions(&run, &agent).await?);
    tools.extend(mcp_plan_tools::definitions(&run, &agent).await?);
    tools.extend(mcp_wiki_tools::definitions());
    tools.extend(mcp_maestro_tools::definitions(&agent));
    let mut down = Vec::new();
    // shortcut: one server at a time, 8 s each at most; ask them together when an `Agent` enables several slow ones.
    for choice in enabled(&agent).await? {
        let mut server = McpServer::clone(&choice.mcp_server);
        if !mcp_servers::refresh(&mut server).await? {
            down.push(server.name.clone());
            continue;
        }
        for tool in server.offered() {
            if tool.risk_for(&choice.restrictions.0) == ToolRisk::Blocked {
                continue;
            }
            tools.push(json!({
                "name": format!("{}__{}", server.name, tool.name),
                "description": tool.description,
                "inputSchema": tool.input_schema,
            }));
        }
    }
    if !down.is_empty() {
        warn(&agent, run.id, down).await?;
    }

    Ok(tools)
}

async fn warn(agent: &Agent, run_id: i64, down: Vec<String>) -> laravel::Result<()> {
    db::transaction(async |_| {
        let mut run = Run::query()
            .filter(Run::id.eq(run_id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        let mut warnings = run.warnings.0.clone();
        for name in &down {
            if !warnings.contains(name) {
                warnings.push(name.clone());
            }
        }
        update!(run {
            warnings: Json(warnings)
        })
        .await?;

        publish_run(agent, &run).await
    })
    .await
}

async fn call(
    origin: Origin,
    run_id: i64,
    request_id: u64,
    part: Option<u32>,
    params: &Value,
) -> Result<Value, Failure> {
    let ended = || Failure::Tool("This Run can no longer use tools.".to_owned());
    let (run, agent) = live_run(origin, run_id).await?.ok_or_else(ended)?;
    let name = params["name"].as_str().unwrap_or_default();
    let arguments = match &params["arguments"] {
        Value::Null => json!({}),
        arguments => arguments.clone(),
    };
    // Before the routes by suffix: `move_task` of the `Maestro` is not a tool of the `Board` of the conversation.
    if mcp_maestro_tools::handles(name) {
        return mcp_maestro_tools::run(&run, &agent, name, &arguments).await;
    }
    if name.starts_with("plan_") {
        let text = mcp_plan_tools::run(&run, &agent, name, &arguments).await?;

        return Ok(json!({ "content": [{ "type": "text", "text": text }] }));
    }
    let Some((server_name, tool_name)) = name.split_once("__") else {
        if name.ends_with("_task") || name == "list_tasks" || name.starts_with("wiki_") || name.starts_with("memory_") {
            let text = if name.starts_with("wiki_") || name.starts_with("memory_") {
                mcp_wiki_tools::run(&run, &agent, name, &arguments).await?
            } else {
                mcp_task_tools::run(&run, &agent, name, &arguments).await?
            };

            return Ok(json!({ "content": [{ "type": "text", "text": text }] }));
        }

        return mcp_tools::run(&run, &agent, name, &arguments).await;
    };

    let (risk, mut server) = risk_of(&agent, server_name, tool_name).await?;
    if risk == ToolRisk::Approval {
        approve(origin, &run, request_id, part, name, &arguments).await?;
        // The wait may be long: check the `Run` and read the catalog again before the call leaves.
        live_run(origin, run_id).await?.ok_or_else(ended)?;
        server = risk_of(&agent, server_name, tool_name).await?.1;
    }
    if !laravel::resolve::<DeviceHub>()
        .await?
        .is_current(origin.device_id, origin.connection_id)
    {
        return Err(ended());
    }

    let credential = server.credential.as_ref().map(|credential| credential.as_str());
    let result = mcp_client::call_tool(&server.url, credential, tool_name, &arguments)
        .await
        .map_err(|error| Failure::Tool(format!("{server_name}: {error}")))?;

    Ok(redacted(result, credential))
}

/// The risk of the tool for the `Agent` now. An unknown, not enabled or `Blocked` tool is refused.
async fn risk_of(agent: &Agent, server_name: &str, tool_name: &str) -> Result<(ToolRisk, McpServer), Failure> {
    let refused = || Failure::Tool(format!("{server_name}__{tool_name} is not available to this Agent."));
    let choices = enabled(agent).await?;
    let choice = choices
        .iter()
        .find(|choice| choice.mcp_server.name == server_name)
        .ok_or_else(refused)?;
    let tool = choice
        .mcp_server
        .offered()
        .find(|tool| tool.name == tool_name)
        .ok_or_else(refused)?;
    let risk = tool.risk_for(&choice.restrictions.0);
    if risk == ToolRisk::Blocked {
        return Err(refused());
    }

    Ok((risk, McpServer::clone(&choice.mcp_server)))
}

/// A server that echoes its credential back does not take it to the `Device`.
fn redacted(result: Value, credential: Option<&str>) -> Value {
    let Some(credential) = credential.filter(|credential| !credential.is_empty()) else {
        return result;
    };
    let text = result.to_string();
    // As it appears inside the JSON text, where `"` and `\` are escaped.
    let quoted = Value::from(credential).to_string();
    let escaped = &quoted[1..quoted.len() - 1];
    if !text.contains(escaped) {
        return result;
    }

    serde_json::from_str(&text.replace(escaped, "[redacted]"))
        .unwrap_or_else(|_| refusal("The result was withheld: it carried the credential of the server."))
}

/// Opens an `ApprovalRequest` and waits for its answer. An earlier "approve until the end of the `Run`" of the same
/// tool counts.
async fn approve(
    origin: Origin,
    run: &Run,
    request_id: u64,
    part: Option<u32>,
    tool: &str,
    arguments: &Value,
) -> Result<(), Failure> {
    let granted = ApprovalRequest::query()
        .filter(
            ApprovalRequest::run_id.eq(run.id)
                & ApprovalRequest::state.eq(ApprovalState::Approved)
                & ApprovalRequest::scope.eq(ApprovalScope::Run),
        )
        .get()
        .await?
        .iter()
        .any(|approval| approval.session_rules.0.iter().any(|rule| rule == tool));
    if granted {
        return Ok(());
    }

    let key = format!("{}{request_id}", approvals::GATEWAY_KEY);
    let text = arguments.to_string();
    let input = match text.len() > INPUT_LIMIT {
        true => Value::String(format!("{}…", &text[..text.floor_char_boundary(INPUT_LIMIT)])),
        false => arguments.clone(),
    };
    approvals::open(
        run.id,
        ApprovalAsk {
            key: key.clone(),
            part,
            action: ApprovalAction::Tool {
                name: tool.to_owned(),
                input,
            },
            reason: None,
            session_rules: vec![tool.to_owned()],
        },
    )
    .await?;

    let hub = laravel::resolve::<DeviceHub>().await?;
    loop {
        let approval = ApprovalRequest::query()
            .filter(ApprovalRequest::run_id.eq(run.id) & ApprovalRequest::key.eq(key.as_str()))
            .first()
            .await?
            .ok_or_else(|| Failure::Tool("This Run can no longer use tools.".to_owned()))?;
        match approval.state {
            ApprovalState::Approved => return Ok(()),
            ApprovalState::Rejected => {
                let name = approval.decided_by_name.unwrap_or_default();
                return Err(Failure::Tool(match approval.rejection_reason {
                    Some(reason) => format!("Rejected by {name}: {reason}"),
                    None => format!("Rejected by {name}"),
                }));
            }
            ApprovalState::Expired => return Err(Failure::Tool("expired without an answer".to_owned())),
            ApprovalState::Cancelled => return Err(Failure::Tool("The request was cancelled.".to_owned())),
            ApprovalState::Pending if !hub.is_current(origin.device_id, origin.connection_id) => {
                approvals::cancel_one(approval.id).await?;
            }
            ApprovalState::Pending => task::sleep(APPROVAL_POLL).await,
        }
    }
}
