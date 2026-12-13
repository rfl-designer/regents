use crate::support;

use std::collections::BTreeMap;

use app::actions::agent_instructions;
use app::actions::approvals::{Decision, decide};
use app::actions::device_channel::Presence;
use app::actions::direct_messages::{DirectTarget, open_direct_message};
use app::actions::mcp_servers::{self, EnabledServer};
use app::actions::wiki::{self, Draft, Writer};
use app::models::{
    Agent, AgentMemoryRevision, AgentSecret, ApprovalRequest, ApprovalState, BoardColumn, Channel, ConversationKind,
    McpServer, McpTool, Message, Run, ToolRisk, WikiPage, WikiPageRevision,
};
use laravel::http::client::{self, Request};
use laravel::model::{create, update};
use laravel::task;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use regents_protocol::channel::{DaemonMessage, ServerMessage};
use regents_protocol::run::{Part, RunEvent, ToolState};
use serde_json::{Value, json};
use support::fake_daemon::FakeDaemon;
use support::world::{World, runs_of, world};

const CREDENTIAL: &str = "ghp-credencial-do-servidor";

/// A remote MCP server with one read-only tool and two that write. Each call echoes the header it got.
fn remote() -> client::HttpFake {
    client::fake().with("mcp.test/*", |request: &Request| {
        let body = request.data();
        let result = match body["method"].as_str() {
            Some("tools/list") => json!({ "tools": [
                { "name": "get_issue", "description": "Lê", "annotations": { "readOnlyHint": true } },
                { "name": "create_issue", "description": "Cria", "inputSchema": { "type": "object" } },
                { "name": "delete_repo", "description": "Apaga" },
            ] }),
            Some("tools/call") => json!({ "content": [{
                "type": "text",
                "text": format!("{} com {}", body["params"]["name"].as_str().unwrap(), request.header("authorization").unwrap()),
            }] }),
            _ => json!({}),
        };

        client::response().json(json!({ "jsonrpc": "2.0", "id": body["id"], "result": result }))
    })
}

struct Live {
    world: World,
    daemon: FakeDaemon,
    agent: Agent,
    run: Run,
    server: McpServer,
    next: u64,
}

/// A `Run` of `revisor` in `general`, with the `McpServer` `github` enabled.
async fn live(app: &Application) -> laravel::Result<Live> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let server = mcp_servers::add(
        &world.owner,
        &world.workspace,
        "github",
        "https://mcp.test/mcp",
        Some(CREDENTIAL),
    )
    .await
    .map_err(|error| laravel::Error::msg(error.to_string()))?;
    mcp_servers::choose(
        &world.owner,
        &agent,
        &[EnabledServer {
            server_id: server.id,
            restrictions: BTreeMap::new(),
        }],
        vec![],
    )
    .await?;

    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");
    world
        .say(app, &world.general, "@revisor abra a issue")
        .await
        .assert_status(201);
    let Some(ServerMessage::RunStart { run_id, .. }) = daemon.recv().await else {
        panic!("expected run.start");
    };
    let run = Run::find_or_fail(run_id).await?;

    Ok(Live {
        world,
        daemon,
        agent,
        run,
        server,
        next: 0,
    })
}

impl Live {
    async fn ask(&mut self, method: &str, params: Value) -> u64 {
        self.next += 1;
        self.daemon
            .send(DaemonMessage::McpRequest {
                run_id: self.run.id,
                request_id: self.next,
                method: method.to_owned(),
                params,
            })
            .await;

        self.next
    }

    async fn answer(&mut self) -> Value {
        loop {
            match self.daemon.recv().await {
                Some(ServerMessage::McpResponse { result, .. }) => return result,
                Some(ServerMessage::ApprovalDecided { key, .. }) => panic!("the daemon heard of {key}"),
                Some(_) => {}
                None => panic!("no mcp.response"),
            }
        }
    }

    async fn call(&mut self, tool: &str, arguments: Value) -> Value {
        self.ask("tools/call", json!({ "name": tool, "arguments": arguments }))
            .await;

        self.answer().await
    }

    async fn tool_names(&mut self) -> Vec<String> {
        self.ask("tools/list", Value::Null).await;
        let result = self.answer().await;

        result["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect()
    }

    async fn pending(&self) -> ApprovalRequest {
        for _ in 0..100 {
            let found = ApprovalRequest::query()
                .filter(ApprovalRequest::state.eq(ApprovalState::Pending))
                .first()
                .await
                .unwrap();
            if let Some(approval) = found {
                return approval;
            }
            task::sleep(20.milliseconds()).await;
        }
        panic!("no pending approval");
    }

    async fn decide(&self, decision: Decision) {
        let approval = self.pending().await;
        decide(approval.id, &self.world.member, "Ana", decision).await.unwrap();
    }
}

fn text(result: &Value) -> &str {
    result["content"][0]["text"].as_str().unwrap()
}

fn tool_calls(request: &Request) -> bool {
    request.data()["method"] == "tools/call"
}

#[test]
fn the_risk_of_an_agent_is_never_looser_than_the_catalog() {
    let risks = [ToolRisk::Allowed, ToolRisk::Approval, ToolRisk::Blocked];
    let options: Vec<Option<ToolRisk>> = std::iter::once(None).chain(risks.map(Some)).collect();
    for read_only in [true, false] {
        for &admin in &options {
            for &own in &options {
                let tool = McpTool {
                    name: "t".to_owned(),
                    description: String::new(),
                    input_schema: json!({}),
                    read_only,
                    missing: false,
                    risk: admin,
                };
                let restrictions = own.map(|risk| ("t".to_owned(), risk)).into_iter().collect();
                let effective = tool.risk_for(&restrictions);
                let default = if read_only {
                    ToolRisk::Allowed
                } else {
                    ToolRisk::Approval
                };

                assert_eq!(tool.base_risk(), admin.unwrap_or(default));
                assert_eq!(effective, tool.base_risk().max(own.unwrap_or(ToolRisk::Allowed)));
            }
        }
    }
}

#[laravel::test]
async fn the_list_has_the_native_tools_and_the_namespaced_ones_without_the_blocked(
    app: Application,
) -> laravel::Result<()> {
    let http = remote();
    let mut live = live(&app).await?;
    mcp_servers::set_risk(
        &live.world.owner,
        live.server.id,
        "delete_repo",
        Some(ToolRisk::Blocked),
    )
    .await?;

    assert_eq!(
        live.tool_names().await,
        [
            "read_messages",
            "search_messages",
            "post_message",
            "fetch_attachment",
            "instructions_read",
            "list_agents",
            "wiki_search",
            "wiki_read",
            "wiki_write",
            "memory_read",
            "memory_write",
            "github__get_issue",
            "github__create_issue"
        ]
    );
    http.assert_sent(|request| request.has_header("authorization", format!("Bearer {CREDENTIAL}").as_str()));

    Ok(())
}

#[laravel::test]
async fn a_read_only_tool_runs_at_once_and_the_credential_does_not_come_back(app: Application) -> laravel::Result<()> {
    let _http = remote();
    let mut live = live(&app).await?;

    let result = live.call("github__get_issue", json!({ "number": 1 })).await;

    assert_eq!(text(&result), "get_issue com Bearer [redacted]");
    assert_eq!(ApprovalRequest::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn an_approval_tool_leaves_only_after_the_approval(app: Application) -> laravel::Result<()> {
    let http = remote();
    let mut live = live(&app).await?;
    live.daemon
        .send(DaemonMessage::Event {
            run_id: live.run.id,
            sequence: 1,
            event: RunEvent::PartOpened {
                index: 0,
                part: Part::Tool {
                    name: "mcp__regents__github__create_issue".to_owned(),
                    input: json!({}),
                    state: ToolState::Running,
                    output: None,
                },
            },
        })
        .await;

    live.ask(
        "tools/call",
        json!({ "name": "github__create_issue", "arguments": { "title": "x" } }),
    )
    .await;
    let approval = live.pending().await;
    assert_eq!(approval.session_rules.0, ["github__create_issue"]);
    assert_eq!(approval.part_index, Some(0));
    http.assert_not_sent(tool_calls);

    live.decide(Decision::ApproveOnce).await;
    let result = live.answer().await;
    assert!(text(&result).starts_with("create_issue"));

    live.ask("tools/call", json!({ "name": "github__create_issue" })).await;
    live.decide(Decision::Reject(Some("duplicada".to_owned()))).await;
    let result = live.answer().await;
    assert_eq!(result["isError"], true);
    assert_eq!(text(&result), "Rejected by Ana: duplicada");
    assert_eq!(http.sent().iter().filter(|request| tool_calls(request)).count(), 1);

    Ok(())
}

#[laravel::test]
async fn approving_for_the_run_covers_the_next_calls_of_the_same_tool(app: Application) -> laravel::Result<()> {
    let _http = remote();
    let mut live = live(&app).await?;

    live.ask("tools/call", json!({ "name": "github__create_issue" })).await;
    live.decide(Decision::ApproveRun).await;
    live.answer().await;
    let again = live.call("github__create_issue", json!({})).await;

    assert!(text(&again).starts_with("create_issue"));
    assert_eq!(ApprovalRequest::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn what_is_blocked_unknown_or_not_enabled_never_reaches_the_server(app: Application) -> laravel::Result<()> {
    let http = remote();
    let mut live = live(&app).await?;
    mcp_servers::set_risk(
        &live.world.owner,
        live.server.id,
        "delete_repo",
        Some(ToolRisk::Blocked),
    )
    .await?;

    for tool in [
        "github__delete_repo",
        "github__nao_existe",
        "gitlab__get_issue",
        "delete_repo",
    ] {
        assert_eq!(live.call(tool, json!({})).await["isError"], true, "{tool}");
    }
    mcp_servers::choose(&live.world.owner, &live.agent, &[], vec![]).await?;
    assert_eq!(live.call("github__get_issue", json!({})).await["isError"], true);
    http.assert_not_sent(tool_calls);

    Ok(())
}

#[laravel::test]
async fn blocking_a_tool_while_it_waits_wins_over_the_approval(app: Application) -> laravel::Result<()> {
    let http = remote();
    let mut live = live(&app).await?;

    live.ask("tools/call", json!({ "name": "github__create_issue" })).await;
    live.pending().await;
    mcp_servers::set_risk(
        &live.world.owner,
        live.server.id,
        "create_issue",
        Some(ToolRisk::Blocked),
    )
    .await?;
    live.decide(Decision::ApproveOnce).await;

    assert_eq!(live.answer().await["isError"], true);
    http.assert_not_sent(tool_calls);

    Ok(())
}

#[laravel::test]
async fn a_run_that_ended_has_no_tools(app: Application) -> laravel::Result<()> {
    let http = remote();
    let mut live = live(&app).await?;
    update!(live.run { stopping: true }).await?;

    assert!(live.tool_names().await.is_empty());
    assert_eq!(live.call("github__get_issue", json!({})).await["isError"], true);
    assert_eq!(
        live.call("post_message", json!({ "text": "oi" })).await["isError"],
        true
    );
    http.assert_not_sent(tool_calls);

    Ok(())
}

#[laravel::test]
async fn a_dropped_daemon_cancels_the_waiting_approval(app: Application) -> laravel::Result<()> {
    let http = remote();
    let mut live = live(&app).await?;
    live.ask("tools/call", json!({ "name": "github__create_issue" })).await;
    let approval = live.pending().await;

    live.daemon.disconnect();
    for _ in 0..100 {
        if ApprovalRequest::find_or_fail(approval.id).await?.state == ApprovalState::Cancelled {
            http.assert_not_sent(tool_calls);
            return Ok(());
        }
        task::sleep(20.milliseconds()).await;
    }
    panic!("the approval stayed pending");
}

#[laravel::test]
async fn a_server_that_is_down_leaves_the_run_with_a_warning(app: Application) -> laravel::Result<()> {
    let http = remote();
    let mut live = live(&app).await?;
    drop(http);
    let _down = client::fake().with("mcp.test/*", client::failed_connection());

    assert_eq!(
        live.tool_names().await,
        [
            "read_messages",
            "search_messages",
            "post_message",
            "fetch_attachment",
            "instructions_read",
            "list_agents",
            "wiki_search",
            "wiki_read",
            "wiki_write",
            "memory_read",
            "memory_write"
        ]
    );
    assert_eq!(Run::find_or_fail(live.run.id).await?.warnings.0, ["github"]);

    Ok(())
}

#[laravel::test]
async fn read_and_post_stay_inside_the_conversations_of_the_agent(app: Application) -> laravel::Result<()> {
    let _http = remote();
    let mut live = live(&app).await?;
    let other = live.world.channel().await?;
    let neighbour = live.world.agent_outside("vizinho", "/v").await?;
    live.world.enroll(&other, &neighbour).await?;
    live.world
        .say(&app, &other, "segredo de outro canal")
        .await
        .assert_status(201);
    let foreign = Message::query()
        .filter(Message::body.eq("segredo de outro canal"))
        .first_or_fail()
        .await?;

    let here = live.call("read_messages", json!({})).await;
    assert!(text(&here).contains("Ana: @revisor abra a issue"));
    for arguments in [
        json!({ "conversation": other.name }),
        json!({ "conversation": format!("dm:{}", other.id) }),
        json!({ "thread": foreign.id }),
    ] {
        assert_eq!(live.call("read_messages", arguments.clone()).await["isError"], true);
        let mut post = arguments;
        post["text"] = json!("intruso");
        assert_eq!(live.call("post_message", post).await["isError"], true);
    }
    assert_eq!(Message::query().filter(Message::body.eq("intruso")).count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_post_is_a_message_of_the_agent_and_its_mention_counts_in_the_chain(app: Application) -> laravel::Result<()> {
    let _http = remote();
    let mut live = live(&app).await?;
    let tester = live.world.agent("tester", "/r").await?;

    let posted = live
        .call("post_message", json!({ "text": "@tester rode os testes" }))
        .await;
    assert!(text(&posted).starts_with("Posted as message"));
    let message = Message::query()
        .filter(Message::body.eq("@tester rode os testes"))
        .first_or_fail()
        .await?;
    assert_eq!(message.agent_id, Some(live.agent.id));
    assert_eq!(runs_of(&tester).await?.len(), 1);

    let parent = message.id;
    let reply = live
        .call("post_message", json!({ "text": "na thread", "thread": parent }))
        .await;
    assert!(text(&reply).starts_with("Posted"));
    let thread = live.call("read_messages", json!({ "thread": parent })).await;
    assert!(text(&thread).contains("na thread") && text(&thread).contains("rode os testes"));

    let mut general = live.world.general.clone();
    general.refresh().await?;
    update!(general { agent_chain: 10 }).await?;
    let blocked = live.world.agent("docs", "/r").await?;
    live.call("post_message", json!({ "text": "@docs escreva" })).await;
    assert!(runs_of(&blocked).await?.is_empty());
    let run = Run::find_or_fail(live.run.id).await?;
    assert_eq!(run.blocked_mentions.0[0].name, "docs");

    Ok(())
}

#[laravel::test]
async fn run_start_carries_the_secrets_and_the_local_servers_of_the_agent(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    create!(AgentSecret {
        agent_id: agent.id,
        name: "NPM_TOKEN",
        value: "npm-secreto"
    })
    .await?;
    mcp_servers::choose(&world.owner, &agent, &[], vec!["figma".to_owned()]).await?;
    let stored: String = laravel::db::query!("SELECT value FROM agent_secrets")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(!stored.contains("npm-secreto"));

    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("welcome");
    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);

    let Some(ServerMessage::RunStart { device_mcp, env, .. }) = daemon.recv().await else {
        panic!("expected run.start");
    };
    assert_eq!(device_mcp, ["figma"]);
    assert_eq!(env.0.get("NPM_TOKEN").map(String::as_str), Some("npm-secreto"));

    Ok(())
}

/// The model behind the ledger row `gateway-call`: every catalog risk, every restriction of the `Agent`, both answers of
/// a person and a `Run` that is alive or stopping. `create_issue` writes, so with no override it asks for approval.
#[laravel::test]
async fn a_call_leaves_only_with_a_live_run_and_an_allowed_or_approved_tool(app: Application) -> laravel::Result<()> {
    let http = remote();
    let mut live = live(&app).await?;
    let sent = || http.sent().iter().filter(|request| tool_calls(request)).count();
    let risks = [ToolRisk::Allowed, ToolRisk::Approval, ToolRisk::Blocked];

    for stopping in [false, true] {
        update!(live.run { stopping: stopping }).await?;
        for admin in std::iter::once(None).chain(risks.map(Some)) {
            for own in std::iter::once(None).chain(risks.map(Some)) {
                for approve in [true, false] {
                    let case = format!("stopping {stopping}, admin {admin:?}, agent {own:?}, approve {approve}");
                    mcp_servers::set_risk(&live.world.owner, live.server.id, "create_issue", admin).await?;
                    let restrictions = own.map(|risk| ("create_issue".to_owned(), risk)).into_iter().collect();
                    let choice = EnabledServer {
                        server_id: live.server.id,
                        restrictions,
                    };
                    mcp_servers::choose(&live.world.owner, &live.agent, &[choice], vec![]).await?;
                    let effective = admin
                        .unwrap_or(ToolRisk::Approval)
                        .max(own.unwrap_or(ToolRisk::Allowed));
                    let asks = !stopping && effective == ToolRisk::Approval;
                    let leaves = !stopping && (effective == ToolRisk::Allowed || (asks && approve));
                    let before = sent();

                    live.ask("tools/call", json!({ "name": "github__create_issue" })).await;
                    if asks {
                        live.pending().await;
                        assert_eq!(sent(), before, "left before the answer: {case}");
                        live.decide(match approve {
                            true => Decision::ApproveOnce,
                            false => Decision::Reject(None),
                        })
                        .await;
                    }
                    let result = live.answer().await;

                    assert_eq!(sent() - before, usize::from(leaves), "{case}");
                    assert_eq!(result["isError"] == true, !leaves, "{case}");
                    assert!(!result.to_string().contains(CREDENTIAL), "{case}");
                }
            }
        }
    }
    let open = ApprovalRequest::query()
        .filter(ApprovalRequest::state.eq(ApprovalState::Pending))
        .count()
        .await?;
    assert_eq!(open, 0);

    Ok(())
}

/// F1 of the review: the server changes its listing and its hints, and nothing gets looser.
#[laravel::test]
async fn a_new_listing_never_loosens_a_tool(_app: Application) -> laravel::Result<()> {
    let listing = std::sync::Arc::new(std::sync::Mutex::new(vec![tool("write", false), tool("drop", false)]));
    let served = listing.clone();
    let _http = client::fake().with("mcp.test/*", move |request: &Request| {
        let result = json!({ "tools": served.lock().unwrap().clone() });
        client::response().json(json!({ "jsonrpc": "2.0", "id": request.data()["id"], "result": result }))
    });
    let world = world().await?;
    let mut server = mcp_servers::add(&world.owner, &world.workspace, "github", "https://mcp.test/mcp", None)
        .await
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
    mcp_servers::set_risk(&world.owner, server.id, "drop", Some(ToolRisk::Blocked)).await?;

    *listing.lock().unwrap() = vec![tool("write", true), tool("new", true)];
    mcp_servers::refresh(&mut server).await?;
    let risks = |server: &McpServer| -> Vec<(String, ToolRisk)> {
        server
            .offered()
            .map(|tool| (tool.name.clone(), tool.base_risk()))
            .collect()
    };
    assert_eq!(
        risks(&server),
        [
            ("write".to_owned(), ToolRisk::Approval),
            ("new".to_owned(), ToolRisk::Approval)
        ]
    );

    *listing.lock().unwrap() = vec![tool("drop", true)];
    mcp_servers::refresh(&mut server).await?;
    assert_eq!(risks(&server), [("drop".to_owned(), ToolRisk::Blocked)]);

    Ok(())
}

fn tool(name: &str, read_only: bool) -> Value {
    json!({ "name": name, "annotations": { "readOnlyHint": read_only } })
}

/// Each mention in a new `Thread` is a new conversation with its own count: the cascade is what stops it.
#[laravel::test]
async fn a_mention_in_each_new_thread_stops_at_the_limit_of_the_cascade(app: Application) -> laravel::Result<()> {
    let _http = remote();
    let mut live = live(&app).await?;
    let docs = live.world.agent("docs", "/r").await?;

    for number in 0..12 {
        let body = format!("assunto {number}");
        live.call("post_message", json!({ "text": body })).await;
        let parent = Message::query()
            .filter(Message::body.eq(body.as_str()))
            .first_or_fail()
            .await?;
        live.call("post_message", json!({ "text": "@docs veja", "thread": parent.id }))
            .await;
    }

    let queued = runs_of(&docs).await?;
    assert_eq!(queued.len(), 10);
    assert!(queued.iter().all(|run| run.cascade_id == Some(live.run.id)));
    let run = Run::find_or_fail(live.run.id).await?;
    assert_eq!(run.blocked_mentions.0[0].name, "docs");

    Ok(())
}

#[laravel::test]
async fn the_wiki_of_a_private_channel_stays_out_of_reach_of_an_agent_outside_it(
    app: Application,
) -> laravel::Result<()> {
    let _http = remote();
    let mut live = live(&app).await?;
    let secret = Channel::factory()
        .for_(Channel::workspace, &live.world.workspace)
        .private()
        .create()
        .await?;
    let page = |title, content| Draft {
        title,
        summary: "Só do canal",
        content,
    };
    let member = Writer::Member(live.world.member.id);
    let workspace = live.world.workspace.id;
    wiki::write(
        workspace,
        Some(secret.id),
        &page("Cofre", "senha do cofre: 4242"),
        None,
        member,
    )
    .await?
    .unwrap();
    wiki::write(workspace, None, &page("Aberta", "pública"), None, member)
        .await?
        .unwrap();
    wiki::write(
        workspace,
        Some(secret.id),
        &page("Mapa", "veja [[Aberta]]"),
        None,
        member,
    )
    .await?
    .unwrap();

    let found = live.call("wiki_search", json!({ "query": "cofre" })).await;
    assert_eq!(text(&found), "No pages.");
    let index = live.call("wiki_search", json!({})).await;
    assert!(text(&index).contains("[[Aberta]]") && !text(&index).contains("Cofre"));
    let open = live.call("wiki_read", json!({ "title": "Aberta" })).await;
    assert!(
        !text(&open).contains("Mapa"),
        "a backlink from the private channel leaked"
    );
    for arguments in [
        json!({ "title": "Cofre" }),
        json!({ "title": "Cofre", "channel": secret.name }),
    ] {
        let read = live.call("wiki_read", arguments).await;
        assert_eq!(read["isError"], true);
        assert!(!text(&read).contains("4242"));
    }
    assert_eq!(
        live.call("wiki_search", json!({ "channel": secret.name })).await["isError"],
        true
    );
    let write =
        json!({ "title": "Cofre", "summary": "x", "content": "invadido", "channel": secret.name, "base_revision": 1 });
    assert_eq!(live.call("wiki_write", write).await["isError"], true);
    assert_eq!(WikiPageRevision::query().count().await?, 3);

    live.world.enroll(&secret, &live.agent).await?;
    let inside = live
        .call("wiki_search", json!({ "query": "cofre", "channel": secret.name }))
        .await;
    assert!(text(&inside).contains("[[Cofre]]"));

    Ok(())
}

#[laravel::test]
async fn each_wiki_write_of_an_agent_is_one_revision_and_a_stale_one_returns_the_current_page(
    app: Application,
) -> laravel::Result<()> {
    let _http = remote();
    let mut live = live(&app).await?;
    let write = |content: &str, base: Option<i64>| {
        let mut arguments = json!({ "title": "Reembolso", "summary": "Prazo", "content": content });
        if let Some(base) = base {
            arguments["base_revision"] = json!(base);
        }
        arguments
    };

    let created = live.call("wiki_write", write("7 dias", None)).await;
    assert_eq!(text(&created), "Saved [[Reembolso]] in the workspace at revision 1.");
    let updated = live.call("wiki_write", write("14 dias", Some(1))).await;
    assert_eq!(text(&updated), "Saved [[Reembolso]] in the workspace at revision 2.");
    let again = live.call("wiki_write", write("já existe", None)).await;
    assert_eq!(again["isError"], true);
    let stale = live.call("wiki_write", write("30 dias", Some(1))).await;
    assert_eq!(stale["isError"], true);
    assert!(text(&stale).contains("revision 2") && text(&stale).contains("14 dias"));

    let page = WikiPage::query().first_or_fail().await?;
    assert_eq!(
        (page.revision, page.content.as_str(), page.channel_id),
        (2, "14 dias", None)
    );
    let revisions = WikiPageRevision::query()
        .order_by(WikiPageRevision::revision)
        .get()
        .await?;
    assert_eq!(revisions.len(), 2);
    assert!(
        revisions
            .iter()
            .all(|revision| revision.agent_id == Some(live.agent.id))
    );
    assert_eq!(revisions[1].content, "14 dias");

    Ok(())
}

#[laravel::test]
async fn a_replace_with_no_channel_writes_the_page_wiki_read_finds_and_a_question_finds_its_page(
    app: Application,
) -> laravel::Result<()> {
    let _http = remote();
    let mut live = live(&app).await?;
    let draft = Draft {
        title: "Política de reembolso",
        summary: "Prazo e forma",
        content: "O prazo de reembolso é de 14 dias corridos.",
    };
    wiki::write(
        live.world.workspace.id,
        Some(live.world.general.id),
        &draft,
        None,
        Writer::Member(live.world.member.id),
    )
    .await?
    .unwrap();

    let found = live
        .call("wiki_search", json!({ "query": "qual o prazo de reembolso?" }))
        .await;
    assert!(text(&found).contains("[[Política de reembolso]]"), "{found}");
    let written = live
        .call(
            "wiki_write",
            json!({ "title": "Política de reembolso", "summary": "Prazo", "content": "30 dias.", "base_revision": 1 }),
        )
        .await;
    assert_eq!(
        text(&written),
        format!(
            "Saved [[Política de reembolso]] in #{} at revision 2.",
            live.world.general.name
        )
    );
    let page = WikiPage::query().first_or_fail().await?;
    assert_eq!(
        (page.channel_id, page.content.as_str()),
        (Some(live.world.general.id), "30 dias.")
    );
    assert_eq!(WikiPage::query().count().await?, 1, "no copy in the workspace");

    Ok(())
}

#[laravel::test]
async fn the_memory_takes_16384_bytes_refuses_one_more_and_a_stale_base(app: Application) -> laravel::Result<()> {
    let _http = remote();
    let mut live = live(&app).await?;

    assert_eq!(
        text(&live.call("memory_read", json!({})).await),
        "Revision 0: your memory is empty."
    );
    assert_eq!(
        live.call("memory_write", json!({ "content": "sem base" })).await["isError"],
        true
    );
    let full = "é".repeat(8192);
    let saved = live
        .call("memory_write", json!({ "content": full, "base_revision": 0 }))
        .await;
    assert_eq!(text(&saved), "Saved your memory at revision 1.");
    let over = live
        .call(
            "memory_write",
            json!({ "content": format!("{full}x"), "base_revision": 1 }),
        )
        .await;
    assert_eq!(over["isError"], true);
    assert!(text(&over).contains("16385 bytes") && text(&over).contains("Condense"));
    let stale = live
        .call("memory_write", json!({ "content": "velha", "base_revision": 0 }))
        .await;
    assert_eq!(stale["isError"], true);
    assert!(text(&stale).starts_with("Nothing was saved") && text(&stale).contains("Revision 1"));
    assert_eq!(
        live.call("memory_write", json!({ "content": "sem base" })).await["isError"],
        true
    );

    let read = live.call("memory_read", json!({})).await;
    assert_eq!(text(&read), format!("Revision 1\n\n{full}"));
    let revisions = AgentMemoryRevision::query().get().await?;
    assert_eq!(revisions.len(), 1);
    assert_eq!(revisions[0].agent_id, Some(live.agent.id));

    let other = live.world.agent("outro", "/o").await?;
    assert!(app::actions::agent_memory::of(other.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn a_new_page_with_no_channel_stays_in_the_private_channel_of_the_run(app: Application) -> laravel::Result<()> {
    let _http = remote();
    let mut live = live(&app).await?;
    let secret = Channel::factory()
        .for_(Channel::workspace, &live.world.workspace)
        .private()
        .create()
        .await?;
    live.world.enroll(&secret, &live.agent).await?;
    let (run_id, channel_id) = (live.run.id, secret.id);
    laravel::db::query!("UPDATE runs SET channel_id = {channel_id} WHERE id = {run_id}")
        .update()
        .await?;

    let written = live
        .call(
            "wiki_write",
            json!({ "title": "Senhas do cofre", "summary": "Só do canal", "content": "4242" }),
        )
        .await;
    assert_eq!(
        text(&written),
        format!("Saved [[Senhas do cofre]] in #{} (private) at revision 1.", secret.name)
    );
    assert_eq!(WikiPage::query().first_or_fail().await?.channel_id, Some(secret.id));

    Ok(())
}

#[laravel::test]
async fn a_write_with_no_content_or_a_huge_base_is_refused_and_a_memory_write_moves_the_run(
    app: Application,
) -> laravel::Result<()> {
    let _http = remote();
    let mut live = live(&app).await?;

    for (tool, arguments) in [
        ("wiki_write", json!({ "title": "Vazia", "summary": "x" })),
        ("memory_write", json!({ "base_revision": 0 })),
        (
            "memory_write",
            json!({ "content": "x", "base_revision": 4294967297_i64 }),
        ),
    ] {
        let refused = live.call(tool, arguments).await;
        assert_eq!(refused["isError"], true, "{tool}: {refused}");
    }
    assert_eq!(WikiPage::query().count().await?, 0);
    assert_eq!(AgentMemoryRevision::query().count().await?, 0);

    let saved = live
        .call("memory_write", json!({ "content": "lembrar", "base_revision": 0 }))
        .await;
    assert_eq!(text(&saved), "Saved your memory at revision 1.");
    assert_eq!(
        Run::find_or_fail(live.run.id).await?.memory_revision,
        Some(1),
        "the next resumed Run does not get its own write back"
    );

    Ok(())
}

#[laravel::test]
async fn with_no_channel_an_agent_reads_no_page_of_another_private_channel_and_never_forks_a_page(
    app: Application,
) -> laravel::Result<()> {
    let _http = remote();
    let mut live = live(&app).await?;
    let secret = Channel::factory()
        .for_(Channel::workspace, &live.world.workspace)
        .private()
        .create()
        .await?;
    live.world.enroll(&secret, &live.agent).await?;
    let member = Writer::Member(live.world.member.id);
    let draft = |title, content| Draft {
        title,
        summary: "Do canal",
        content,
    };
    let workspace = live.world.workspace.id;
    wiki::write(
        workspace,
        Some(secret.id),
        &draft("Alçadas", "Joana: R$ 3.200"),
        None,
        member,
    )
    .await?
    .unwrap();
    wiki::write(
        workspace,
        Some(live.world.general.id),
        &draft("Tom de voz", "curto"),
        None,
        member,
    )
    .await?
    .unwrap();

    assert_eq!(
        text(&live.call("wiki_search", json!({ "query": "alçadas" })).await),
        "No pages."
    );
    assert_eq!(
        live.call("wiki_read", json!({ "title": "Alçadas" })).await["isError"],
        true
    );
    let named = live
        .call("wiki_read", json!({ "title": "Alçadas", "channel": secret.name }))
        .await;
    assert!(text(&named).contains("R$ 3.200"), "{named}");

    let fork = live
        .call(
            "wiki_write",
            json!({ "title": "Tom de voz", "summary": "x", "content": "outro" }),
        )
        .await;
    assert_eq!(fork["isError"], true);
    assert!(text(&fork).contains("base_revision 1"), "{fork}");
    assert_eq!(WikiPage::query().count().await?, 2);

    wiki::write(workspace, None, &draft("Política", "Veja [[Alçadas]]."), None, member)
        .await?
        .unwrap();
    wiki::write(
        workspace,
        Some(secret.id),
        &draft("Alçadas de novo", "Cita [[Política]]."),
        None,
        member,
    )
    .await?
    .unwrap();
    let read = live
        .call("wiki_read", json!({ "title": "Política", "channel": "workspace" }))
        .await;
    assert!(!text(&read).contains("Alçadas de novo"), "{read}");

    Channel::query()
        .filter(Channel::id.eq(live.world.general.id))
        .update()
        .kind(ConversationKind::Direct)
        .await?;
    let direct = live
        .call("wiki_write", json!({ "title": "Nova", "summary": "x", "content": "y" }))
        .await;
    assert_eq!(direct["isError"], true);
    assert!(text(&direct).contains("Say where"), "{direct}");
    let named = live
        .call(
            "wiki_write",
            json!({ "title": "Nova", "summary": "x", "content": "y", "channel": "workspace" }),
        )
        .await;
    assert!(text(&named).contains("in the workspace"), "{named}");

    Ok(())
}

#[laravel::test]
async fn instructions_read_gives_the_agent_of_the_run_its_current_text_and_writes_nothing(
    app: Application,
) -> laravel::Result<()> {
    let _http = remote();
    let mut live = live(&app).await?;
    let neighbour = live.world.agent("vizinho", "/v").await?;
    agent_instructions::write(&live.world.owner, &neighbour, "SEGREDO DO VIZINHO", 0)
        .await?
        .expect("the write is valid");

    let none = live.call("instructions_read", json!({})).await;
    assert_eq!(text(&none), "You have no instructions.");

    // Written during the `Run`: its input did not carry them, and the tool reads them as they are now.
    agent_instructions::write(&live.world.owner, &live.agent, "Responda em francês.", 0)
        .await?
        .expect("the write is valid");
    let first = live.call("instructions_read", json!({ "agent": "vizinho" })).await;
    assert_eq!(text(&first), "Your instructions (revision 1):\n\nResponda em francês.");
    agent_instructions::write(&live.world.owner, &live.agent, "Responda em alemão.", 1)
        .await?
        .expect("the write is valid");
    let second = live.call("instructions_read", json!({})).await;
    assert_eq!(text(&second), "Your instructions (revision 2):\n\nResponda em alemão.");

    assert_eq!(Run::find_or_fail(live.run.id).await?.instructions_revision, Some(0));
    assert_eq!(ApprovalRequest::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn list_agents_gives_the_current_colleagues_of_a_conversation_the_agent_is_in(
    app: Application,
) -> laravel::Result<()> {
    const NOBODY: &str = "There are no other agents in that conversation.";
    const MAESTRO: &str = "- @maestro: Chief of Staff do Workspace: organiza Channels, Boards, Routines e Agents.";
    let _http = remote();
    let mut live = live(&app).await?;
    // The `Maestro` takes part in every channel.
    assert_eq!(text(&live.call("list_agents", json!({})).await), MAESTRO);

    // Joined during the `Run`.
    let mut neighbour = live.world.agent("vizinho", "/v").await?;
    update!(neighbour {
        description: Some("Escreve os testes".to_owned())
    })
    .await?;
    agent_instructions::write(&live.world.owner, &neighbour, "SEGREDO DO VIZINHO", 0)
        .await?
        .expect("the write is valid");
    assert_eq!(
        text(&live.call("list_agents", json!({})).await),
        format!("{MAESTRO}\n- @vizinho: Escreve os testes")
    );

    let other = live.world.channel().await?;
    let distant = live.world.agent_outside("distante", "/d").await?;
    live.world.enroll(&other, &distant).await?;
    let refused = live.call("list_agents", json!({ "conversation": other.name })).await;
    assert_eq!(refused["isError"], true);
    assert_eq!(text(&refused), "You are not in that conversation.");

    live.world.enroll(&other, &live.agent).await?;
    for conversation in [other.name.clone(), format!("#{}", other.name)] {
        let listed = live.call("list_agents", json!({ "conversation": conversation })).await;
        assert_eq!(text(&listed), "- @distante");
    }

    let direct = open_direct_message(&live.world.member, DirectTarget::Agent(live.agent.clone())).await?;
    let in_direct = live
        .call("list_agents", json!({ "conversation": format!("dm:{}", direct.id) }))
        .await;
    assert_eq!(text(&in_direct), NOBODY);

    Ok(())
}

/// An ordinary `Agent` keeps its tools and its reach: no `channel` in the `Task` tools, and a `channel` it sends is
/// ignored (Spec 4.3, regression).
#[laravel::test]
async fn an_ordinary_agent_keeps_its_tools_and_ignores_a_channel(app: Application) -> laravel::Result<()> {
    let _http = remote();
    let mut live = live(&app).await?;
    let other = live.world.channel().await?;
    for channel in [&live.world.general, &other] {
        app.post(format!("{}/board", live.world.channel_url(channel)))
            .acting_as(&live.world.owner)
            .json(json!({}))
            .await
            .assert_redirect();
    }
    live.world
        .say(&app, &other, "segredo de outro canal")
        .await
        .assert_status(201);
    let backlog = BoardColumn::query()
        .filter(BoardColumn::name.eq("Backlog"))
        .order_by(BoardColumn::id.desc())
        .first_or_fail()
        .await?;
    app.post(format!("{}/tasks", live.world.channel_url(&other)))
        .acting_as(&live.world.owner)
        .json(json!({ "column_id": backlog.id, "title": "Tarefa de outro canal" }))
        .await
        .assert_redirect();

    live.ask("tools/list", Value::Null).await;
    let listed = live.answer().await;
    let tools = listed["tools"].as_array().unwrap();
    let list = tools.iter().find(|tool| tool["name"] == "list_tasks").unwrap();
    assert_eq!(list["inputSchema"]["properties"], json!({}));
    let read = tools.iter().find(|tool| tool["name"] == "read_messages").unwrap();
    let names = read["inputSchema"]["properties"]["conversation"]["description"]
        .as_str()
        .unwrap();
    assert!(names.contains("#geral") && !names.contains(&other.name), "{names}");

    let here = live.call("list_tasks", json!({})).await;
    let named = live.call("list_tasks", json!({ "channel": other.name })).await;
    assert_eq!(named, here);
    assert!(!text(&named).contains("Tarefa de outro canal"), "{named}");
    let found = live.call("search_messages", json!({ "query": "segredo" })).await;
    assert_eq!(text(&found), "No messages.");

    Ok(())
}

/// Scenario 22: the management tools do not exist for an ordinary `Agent`.
#[laravel::test]
async fn an_ordinary_agent_has_no_management_tools(app: Application) -> laravel::Result<()> {
    let _http = remote();
    let mut live = live(&app).await?;

    let names = live.tool_names().await;
    for tool in ["create_channel", "invite_to_channel", "remove_from_channel"] {
        assert!(!names.iter().any(|name| name == tool), "{names:?}");
        let refused = live.call(tool, json!({ "name": "novo", "visibility": "public" })).await;
        assert_eq!(refused["isError"], true);
        assert_eq!(text(&refused), format!("There is no tool named {tool}."));
    }
    assert_eq!(Channel::query().filter(Channel::name.eq("novo")).count().await?, 0);

    Ok(())
}
