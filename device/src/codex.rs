//! `codex app-server`: JSON-RPC em linhas, sem o campo `jsonrpc`. `initialize` → `thread/start|resume` → `turn/start`.

use crate::adapter::{self, Adapter, Launch, Outcome, Parts, Step, cut_message, inside};
use crate::approval::capped;
use crate::claude::cut_output;
use regents_protocol::channel::{Autonomy, Decision};
use regents_protocol::run::{ApprovalAction, ApprovalAsk, Part, PlanItem, PlanState, RunEvent, Tokens, ToolState};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tokio::process::Command;

const INITIALIZE: u64 = 1;
const THREAD: u64 = 2;
const TURN: u64 = 3;
const INTERRUPT: u64 = 4;
/// Acima dos 30 minutos que um `ApprovalRequest` do gateway pode esperar.
const MCP_TOOL_TIMEOUT_SECONDS: u64 = 1900;

/// O `codex` roda com um `CODEX_HOME` do daemon: a config e os MCPs globais do usuário não entram no `Run`.
pub fn command(launch: &Launch) -> std::io::Result<Command> {
    let home = launch.home.join("codex");
    std::fs::create_dir_all(&home)?;
    adapter::link_login(&home, &user_home(launch.env), "auth.json")?;
    let mut command = adapter::base("REGENTS_CODEX_BIN", "codex", launch);
    command
        .args(["app-server", "-c", "features.apps=false"])
        .env("CODEX_HOME", &home);
    Ok(command)
}

/// O `codex` lê as skills de `~/.agents/skills` mesmo com o `CODEX_HOME` do daemon: cada uma entra desligada.
fn user_skills(env: &HashMap<String, String>) -> Vec<Value> {
    let dir = Path::new(env.get("HOME").map_or("", String::as_str)).join(".agents/skills");
    let mut skills: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path().join("SKILL.md"))
        .filter(|skill| skill.is_file())
        .collect();
    skills.sort();
    skills
        .into_iter()
        .map(|path| json!({ "path": path, "enabled": false }))
        .collect()
}

fn user_home(env: &HashMap<String, String>) -> PathBuf {
    match env.get("CODEX_HOME") {
        Some(home) if !home.is_empty() => PathBuf::from(home),
        _ => Path::new(env.get("HOME").map_or("", String::as_str)).join(".codex"),
    }
}

/// O modo nativo de cada nível: nunca mais solto que o `AutonomyLevel`. Com `untrusted` o `codex` pede cada
/// comando e cada edição (medido no 0.172: até `ls`); em `EditsAllowed` o adapter aprova a edição que fica
/// toda dentro da raiz.
pub fn mode(autonomy: Autonomy) -> (&'static str, &'static str) {
    match autonomy {
        Autonomy::Autonomous => ("never", "danger-full-access"),
        Autonomy::EditsAllowed => ("untrusted", "workspace-write"),
        Autonomy::Supervised | Autonomy::Unknown => ("untrusted", "read-only"),
    }
}

/// Um bloco por arquivo: `add` e `delete` trazem o conteúdo inteiro, `update` já traz o diff.
fn change_diff(change: &Value) -> String {
    let path = change["path"].as_str().unwrap_or_default();
    let diff = change["diff"].as_str().unwrap_or_default();
    match change["kind"]["type"].as_str() {
        Some("add") => adapter::unified(path, "", diff),
        Some("delete") => adapter::unified(path, diff, ""),
        _ => format!("--- {path}\n+++ {path}\n{diff}"),
    }
}

struct Item {
    part: u32,
    kind: Kind,
    name: String,
    input: Value,
    text: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Text,
    Reasoning,
    Tool,
}

#[derive(Default)]
pub struct Translator {
    input: String,
    /// Os caminhos das imagens dos anexos: o `localImage` do `turn/start` as lê do disco, de qualquer pasta.
    images: Vec<PathBuf>,
    model: Option<String>,
    resume: Option<String>,
    autonomy: Autonomy,
    root: PathBuf,
    servers: Map<String, Value>,
    skills: Vec<Value>,
    parts: Parts,
    thread: Option<String>,
    turn: Option<String>,
    items: HashMap<String, Item>,
    plan: Option<(u32, Vec<PlanItem>)>,
    started: bool,
    lost: bool,
    tokens: Option<Tokens>,
    error: Option<String>,
    outcome: Option<Outcome>,
}

impl Translator {
    pub fn new(launch: &Launch) -> Self {
        let autonomous = launch.autonomy == Autonomy::Autonomous;
        let servers = launch
            .mcp_servers
            .iter()
            .map(|(name, server)| {
                let mut server = server.as_object().cloned().unwrap_or_default();
                if name == "regents" {
                    // O gateway já aplica a política do `McpServer`.
                    server.insert("default_tools_approval_mode".into(), json!("approve"));
                    server.insert("tool_timeout_sec".into(), json!(MCP_TOOL_TIMEOUT_SECONDS));
                } else {
                    let mode = if autonomous { "approve" } else { "prompt" };
                    server.insert("default_tools_approval_mode".into(), json!(mode));
                }
                (name.clone(), Value::Object(server))
            })
            .collect();
        Self {
            input: launch.input.to_owned(),
            images: launch.delivery.map_or_else(Vec::new, |delivery| {
                delivery.images.iter().map(|image| image.path.clone()).collect()
            }),
            model: launch.model.map(str::to_owned),
            resume: launch.resume.map(str::to_owned),
            autonomy: launch.autonomy,
            root: launch.root.to_owned(),
            servers,
            skills: user_skills(launch.env),
            ..Self::default()
        }
    }

    fn thread_params(&self) -> Value {
        let (policy, sandbox) = mode(self.autonomy);
        let mut params = json!({
            "cwd": self.root,
            "approvalPolicy": policy,
            "sandbox": sandbox,
            "approvalsReviewer": "user",
            "config": {
                "mcp_servers": self.servers,
                "skills": { "config": self.skills },
                "sandbox_workspace_write": { "network_access": false, "exclude_slash_tmp": true, "exclude_tmpdir_env_var": true },
            },
        });
        if let Some(model) = &self.model {
            params["model"] = json!(model);
        }
        if let Some(thread) = &self.resume {
            params["threadId"] = json!(thread);
            params["excludeTurns"] = json!(true);
        }
        params
    }

    fn fail(&mut self, steps: &mut Vec<Step>, error: &Value) {
        let message = error["message"].as_str().unwrap_or("o `codex` recusou o pedido");
        self.outcome = Some(Outcome {
            success: false,
            error: cut_message(message),
            tokens: self.tokens.unwrap_or(adapter::NO_TOKENS),
        });
        steps.push(Step::CloseInput);
    }

    fn response(&mut self, message: &Value, steps: &mut Vec<Step>) {
        let error = &message["error"];
        match message["id"].as_u64() {
            Some(INITIALIZE) if error.is_null() => {
                let method = if self.resume.is_some() {
                    "thread/resume"
                } else {
                    "thread/start"
                };
                steps.push(Step::Write(json!({ "method": "initialized" }).to_string()));
                steps.push(Step::Write(request(THREAD, method, self.thread_params())));
            }
            Some(THREAD) if error.is_null() => {
                let thread = message["result"]["thread"]["id"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                self.started = true;
                self.thread = Some(thread.clone());
                self.parts.event(
                    steps,
                    RunEvent::Started {
                        native_session_id: thread.clone(),
                    },
                );
                let mut input = vec![json!({ "type": "text", "text": self.input })];
                input.extend(self.images.iter().flat_map(|path| {
                    [
                        json!({ "type": "text", "text": crate::attachments::label(path) }),
                        json!({ "type": "localImage", "path": path }),
                    ]
                }));
                steps.push(Step::Write(request(
                    TURN,
                    "turn/start",
                    json!({ "threadId": thread, "input": input }),
                )));
            }
            Some(THREAD) if self.resume.is_some() && is_missing_thread(error) => {
                self.lost = true;
                steps.push(Step::CloseInput);
            }
            Some(INITIALIZE | THREAD | TURN) if !error.is_null() => self.fail(steps, error),
            _ => {}
        }
    }

    fn ask(&mut self, message: &Value, steps: &mut Vec<Step>) {
        let params = &message["params"];
        let key = match &message["id"] {
            Value::String(id) => id.clone(),
            id => id.to_string(),
        };
        let item = params["itemId"].as_str().and_then(|id| self.items.get(id));
        let reason = params["reason"]
            .as_str()
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        let action = match message["method"].as_str() {
            Some("item/commandExecution/requestApproval") => ApprovalAction::Command {
                command: cut_output(params["command"].as_str().unwrap_or_default()),
            },
            Some("item/fileChange/requestApproval") => {
                let changes = item.map(|item| &item.input["changes"]).cloned().unwrap_or_default();
                let changes = changes.as_array().cloned().unwrap_or_default();
                let paths: Vec<String> = changes
                    .iter()
                    .map(|change| change["path"].as_str().unwrap_or_default().to_owned())
                    .collect();
                let free = self.autonomy != Autonomy::Supervised
                    && self.autonomy != Autonomy::Unknown
                    && !paths.is_empty()
                    && paths.iter().all(|path| !path.is_empty() && inside(&self.root, path));
                if free {
                    let reply = self.reply(message, Decision::ApproveOnce, None);
                    steps.extend(reply.into_iter().map(Step::Write));
                    return;
                }
                let diffs: Vec<String> = changes.iter().map(change_diff).collect();
                adapter::edit(&paths, &diffs, Value::Null)
            }
            Some("mcpServer/elicitation/request") if params["_meta"]["codex_approval_kind"] == "mcp_tool_call" => {
                let server = params["serverName"].as_str().unwrap_or_default();
                let tool = params["_meta"]["tool_name"].as_str().unwrap_or_default();
                ApprovalAction::Tool {
                    name: format!("mcp__{server}__{tool}"),
                    input: capped(&params["_meta"]["tool_params"]),
                }
            }
            // Pedidos que o Regents não sabe mostrar: a resposta de erro vale como recusa.
            _ => {
                let error = json!({ "code": -32601, "message": "Regents does not support this request" });
                steps.push(Step::Write(json!({ "id": message["id"], "error": error }).to_string()));
                return;
            }
        };
        let part = item.map(|item| item.part);
        steps.extend(self.parts.flush().map(Step::Event));
        steps.push(Step::Ask {
            request: message.clone(),
            ask: ApprovalAsk {
                key,
                part,
                action,
                reason,
                session_rules: Vec::new(),
            },
        });
    }

    fn item_started(&mut self, item: &Value, steps: &mut Vec<Step>) {
        let Some(id) = item["id"].as_str() else { return };
        let (kind, name, input) = match item["type"].as_str() {
            Some("agentMessage") => (Kind::Text, String::new(), Value::Null),
            Some("reasoning") => (Kind::Reasoning, String::new(), Value::Null),
            Some("commandExecution") => (Kind::Tool, "Bash".to_owned(), json!({ "command": item["command"] })),
            Some("fileChange") => (Kind::Tool, "Edit".to_owned(), json!({ "changes": item["changes"] })),
            Some("mcpToolCall") => {
                let name = format!(
                    "mcp__{}__{}",
                    item["server"].as_str().unwrap_or_default(),
                    item["tool"].as_str().unwrap_or_default()
                );
                (Kind::Tool, name, capped(&item["arguments"]))
            }
            Some("webSearch") => (Kind::Tool, "WebSearch".to_owned(), json!({ "query": item["query"] })),
            _ => return,
        };
        if self.items.contains_key(id) {
            return;
        }
        let part = self.parts.open();
        let opened = match kind {
            Kind::Text => Part::Text { text: String::new() },
            Kind::Reasoning => Part::Reasoning { text: String::new() },
            Kind::Tool => Part::Tool {
                name: name.clone(),
                input: input.clone(),
                state: ToolState::Running,
                output: None,
            },
        };
        self.items.insert(
            id.to_owned(),
            Item {
                part,
                kind,
                name,
                input,
                text: String::new(),
            },
        );
        self.parts.event(
            steps,
            RunEvent::PartOpened {
                index: part,
                part: opened,
            },
        );
    }

    fn item_completed(&mut self, item: &Value, steps: &mut Vec<Step>) {
        let Some(open) = item["id"].as_str().and_then(|id| self.items.remove(id)) else {
            return;
        };
        let closed = match open.kind {
            Kind::Text => Part::Text {
                text: item["text"].as_str().map_or(open.text, str::to_owned),
            },
            Kind::Reasoning => {
                let summary = texts(&item["summary"]);
                Part::Reasoning {
                    text: if summary.is_empty() { open.text } else { summary },
                }
            }
            Kind::Tool => {
                let failed = matches!(item["status"].as_str(), Some("failed" | "declined"));
                let input = match item["type"].as_str() {
                    Some("fileChange") => json!({ "changes": item["changes"] }),
                    _ => open.input,
                };
                Part::Tool {
                    name: open.name,
                    input,
                    state: if failed {
                        ToolState::Failed
                    } else {
                        ToolState::Completed
                    },
                    output: Some(cut_output(&tool_output(item))),
                }
            }
        };
        self.parts.event(
            steps,
            RunEvent::PartClosed {
                index: open.part,
                part: closed,
            },
        );
    }

    fn delta(&mut self, params: &Value, steps: &mut Vec<Step>) {
        let Some(item) = params["itemId"].as_str().and_then(|id| self.items.get_mut(id)) else {
            return;
        };
        let Some(text) = params["delta"].as_str().filter(|text| !text.is_empty()) else {
            return;
        };
        item.text.push_str(text);
        let part = item.part;
        self.parts.delta(steps, part, text);
    }

    fn plan(&mut self, params: &Value, steps: &mut Vec<Step>) {
        let items: Vec<PlanItem> = params["plan"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|step| PlanItem {
                text: step["step"].as_str().unwrap_or_default().to_owned(),
                state: match step["status"].as_str() {
                    Some("inProgress" | "in_progress") => PlanState::InProgress,
                    Some("completed") => PlanState::Completed,
                    _ => PlanState::Pending,
                },
            })
            .collect();
        match self.plan.as_mut() {
            Some((index, kept)) => {
                kept.clone_from(&items);
                let index = *index;
                self.parts.event(steps, RunEvent::PlanUpdated { index, items });
            }
            None => {
                let index = self.parts.open();
                self.plan = Some((index, items.clone()));
                self.parts.event(
                    steps,
                    RunEvent::PartOpened {
                        index,
                        part: Part::Plan { items },
                    },
                );
            }
        }
    }

    /// `last` é o uso de um pedido ao modelo; a soma dá o turno, sem o histórico de uma thread retomada.
    fn count(&mut self, params: &Value, steps: &mut Vec<Step>) {
        let last = &params["tokenUsage"]["last"];
        let count = |field: &str| last[field].as_u64().unwrap_or_default();
        let tokens = self.tokens.get_or_insert(adapter::NO_TOKENS);
        tokens.input += count("inputTokens").saturating_sub(count("cachedInputTokens"));
        tokens.cache_read += count("cachedInputTokens");
        tokens.cache_write += count("cacheWriteInputTokens");
        tokens.output += count("outputTokens");
        let total = *tokens;
        self.parts.event(steps, RunEvent::UsageUpdated { tokens: total });
    }

    fn turn_completed(&mut self, params: &Value, steps: &mut Vec<Step>) {
        let turn = &params["turn"];
        let status = turn["status"].as_str().unwrap_or_default();
        let error = turn["error"]["message"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| self.error.take())
            .unwrap_or_else(|| format!("o turno terminou como `{status}`"));
        self.outcome = Some(Outcome {
            success: status == "completed",
            error: cut_message(&error),
            tokens: self.tokens.unwrap_or(adapter::NO_TOKENS),
        });
        steps.push(Step::CloseInput);
    }
}

impl Adapter for Translator {
    fn opening(&mut self) -> Vec<String> {
        let info = json!({ "clientInfo": { "name": "regents", "version": env!("CARGO_PKG_VERSION") } });
        vec![request(INITIALIZE, "initialize", info)]
    }

    fn feed(&mut self, message: &Value) -> Vec<Step> {
        let mut steps = Vec::new();
        let Some(method) = message["method"].as_str() else {
            self.response(message, &mut steps);
            return steps;
        };
        if !message["id"].is_null() {
            self.ask(message, &mut steps);
            return steps;
        }
        let params = &message["params"];
        match method {
            "turn/started" => self.turn = params["turn"]["id"].as_str().map(str::to_owned),
            "item/started" => self.item_started(&params["item"], &mut steps),
            "item/completed" => self.item_completed(&params["item"], &mut steps),
            "item/agentMessage/delta" | "item/reasoning/summaryTextDelta" => self.delta(params, &mut steps),
            "turn/plan/updated" => self.plan(params, &mut steps),
            "thread/tokenUsage/updated" => self.count(params, &mut steps),
            "turn/completed" => self.turn_completed(params, &mut steps),
            "error" if params["willRetry"] != true => {
                self.error = params["error"]["message"].as_str().map(str::to_owned);
            }
            _ => {}
        }
        steps
    }

    fn reply(&mut self, request: &Value, decision: Decision, _message: Option<&str>) -> Vec<String> {
        let approved = matches!(decision, Decision::ApproveOnce | Decision::ApproveRun);
        let result = if request["method"] == "mcpServer/elicitation/request" {
            match approved {
                true => json!({ "action": "accept", "content": {} }),
                false => json!({ "action": "decline", "content": null }),
            }
        } else {
            let decision = match decision {
                Decision::ApproveOnce => "accept",
                Decision::ApproveRun => "acceptForSession",
                Decision::Reject | Decision::Unknown => "decline",
            };
            json!({ "decision": decision })
        };
        vec![json!({ "id": request["id"], "result": result }).to_string()]
    }

    fn interrupt(&mut self) -> Vec<Step> {
        match (&self.thread, &self.turn) {
            (Some(thread), Some(turn)) => vec![Step::Write(request(
                INTERRUPT,
                "turn/interrupt",
                json!({ "threadId": thread, "turnId": turn }),
            ))],
            // Sem turno ainda: fechar a entrada encerra o `app-server`.
            _ => vec![Step::CloseInput],
        }
    }

    fn has_pending(&self) -> bool {
        self.parts.has_pending()
    }

    fn flush(&mut self) -> Option<RunEvent> {
        self.parts.flush()
    }

    fn session_lost(&self, _stderr: &str) -> bool {
        self.lost
    }

    fn finish(&mut self, exit_code: Option<i32>, stderr: &str, stopped: bool) -> Vec<RunEvent> {
        let mut events: Vec<RunEvent> = self.flush().into_iter().collect();
        if let Some((index, items)) = self.plan.take() {
            events.push(RunEvent::PartClosed {
                index,
                part: Part::Plan { items },
            });
        }
        let outcome = self.outcome.take().or_else(|| {
            self.error.take().map(|error| Outcome {
                success: false,
                error: cut_message(&error),
                tokens: self.tokens.unwrap_or(adapter::NO_TOKENS),
            })
        });
        events.push(adapter::finished(outcome, stopped, exit_code, stderr, "codex"));
        events
    }
}

fn request(id: u64, method: &str, params: Value) -> String {
    json!({ "id": id, "method": method, "params": params }).to_string()
}

/// `thread/resume` de uma thread que o `codex` não guarda: `-32600 no rollout found`.
fn is_missing_thread(error: &Value) -> bool {
    error["message"]
        .as_str()
        .is_some_and(|message| message.contains("no rollout found"))
}

fn texts(value: &Value) -> String {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|text| text.as_str().or_else(|| text["text"].as_str()))
        .collect::<Vec<_>>()
        .join("\n")
}

fn tool_output(item: &Value) -> String {
    match item["type"].as_str() {
        Some("commandExecution") => item["aggregatedOutput"].as_str().unwrap_or_default().to_owned(),
        Some("fileChange") => item["changes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|change| change["diff"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        Some("mcpToolCall") => match item["error"]["message"].as_str() {
            Some(error) => error.to_owned(),
            None => texts(&item["result"]["content"]),
        },
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::{Translator, mode};
    use crate::adapter::{Adapter, Launch, Step};
    use crate::attachments::{Delivery, Image};
    use regents_protocol::channel::Autonomy;
    use regents_protocol::run::ApprovalAction;
    use serde_json::{Map, Value, json};
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};

    #[test]
    fn the_turn_carries_each_image_as_a_local_image_item_with_its_path() {
        let (env, servers) = (HashMap::new(), Map::new());
        let delivery = Delivery {
            dir: PathBuf::from("/tmp/regents-run-7-3"),
            images: vec![Image {
                media_type: "image/png".to_owned(),
                data: "iVBORw==".to_owned(),
                path: PathBuf::from("/tmp/regents-run-7-3/5-print.png"),
            }],
        };
        let launch = Launch {
            cli: "codex",
            model: None,
            resume: None,
            autonomy: Autonomy::Supervised,
            root: Path::new("/w/proj"),
            input: "veja",
            env: &env,
            mcp_config: Path::new("/nada"),
            mcp_servers: &servers,
            home: Path::new("/nada"),
            delivery: Some(&delivery),
        };
        let mut translator = Translator::new(&launch);
        let writes = |steps: Vec<Step>| -> Vec<Value> {
            steps
                .into_iter()
                .filter_map(|step| match step {
                    Step::Write(line) => serde_json::from_str(&line).ok(),
                    _ => None,
                })
                .collect()
        };

        translator.feed(&json!({ "id": 1, "result": {} }));
        let turn = writes(translator.feed(&json!({ "id": 2, "result": { "thread": { "id": "t-1" } } })));

        assert_eq!(turn[0]["method"], "turn/start");
        assert_eq!(
            turn[0]["params"]["input"],
            json!([
                { "type": "text", "text": "veja" },
                { "type": "text", "text": "Image: /tmp/regents-run-7-3/5-print.png" },
                { "type": "localImage", "path": "/tmp/regents-run-7-3/5-print.png" },
            ])
        );
    }

    /// A gravação real de um `codex` 0.172 em `untrusted`: um `apply_patch` com 2 arquivos, `ls` e `head /etc/hosts`.
    fn recorded(autonomy: Autonomy) -> (Vec<ApprovalAction>, Vec<String>) {
        let env = HashMap::new();
        let servers = Map::new();
        let launch = Launch {
            cli: "codex",
            model: None,
            resume: None,
            autonomy,
            root: Path::new("/w/proj"),
            input: "faça",
            env: &env,
            mcp_config: Path::new("/nada"),
            mcp_servers: &servers,
            home: Path::new("/nada"),
            delivery: None,
        };
        let mut translator = Translator::new(&launch);
        let (mut asks, mut writes) = (Vec::new(), Vec::new());
        let script = include_str!("../tests/fixtures/codex/edit.ndjson").replace("__ROOT__", "/w/proj");
        for line in script.lines().filter(|line| !line.contains("\"await\"")) {
            for step in translator.feed(&serde_json::from_str::<Value>(line).unwrap()) {
                match step {
                    Step::Ask { ask, .. } => asks.push(ask.action),
                    Step::Write(line) => writes.push(line),
                    _ => {}
                }
            }
        }
        (asks, writes)
    }

    #[test]
    fn the_card_of_a_recorded_two_file_patch_names_every_file_and_its_diff() {
        let (asks, _) = recorded(Autonomy::Supervised);
        let [
            ApprovalAction::Edit { path, diff, .. },
            ApprovalAction::Command { .. },
            ApprovalAction::Command { command },
        ] = asks.as_slice()
        else {
            panic!("{asks:?}");
        };
        assert_eq!(path, "/w/proj/dois.txt, /w/proj/um.txt");
        let diff = diff.as_deref().unwrap();
        assert!(diff.contains("+++ /w/proj/um.txt") && diff.contains("+um"), "{diff}");
        assert!(
            diff.contains("+++ /w/proj/dois.txt") && diff.contains("+dois"),
            "{diff}"
        );
        assert!(command.contains("head -1 /etc/hosts"));
    }

    #[test]
    fn edits_allowed_approves_the_recorded_patch_inside_the_root_and_still_asks_for_each_command() {
        let (asks, writes) = recorded(Autonomy::EditsAllowed);
        assert!(
            asks.iter().all(|ask| matches!(ask, ApprovalAction::Command { .. })),
            "{asks:?}"
        );
        assert_eq!(asks.len(), 2);
        assert!(
            writes
                .iter()
                .any(|line| line.contains(r#""id":0,"result":{"decision":"accept"}"#)),
            "{writes:?}"
        );
    }

    #[test]
    fn each_level_maps_to_a_mode_never_looser_than_it() {
        assert_eq!(mode(Autonomy::Supervised), ("untrusted", "read-only"));
        assert_eq!(mode(Autonomy::Unknown), ("untrusted", "read-only"));
        assert_eq!(mode(Autonomy::EditsAllowed), ("untrusted", "workspace-write"));
        assert_eq!(mode(Autonomy::Autonomous), ("never", "danger-full-access"));
    }
}
