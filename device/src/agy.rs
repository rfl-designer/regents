//! `agy acp`: ACP v1 (JSON-RPC 2.0 em linhas). `initialize` → `session/new|load` → `session/prompt`.

use crate::adapter::{self, Adapter, Launch, Outcome, Parts, Step, cut_message, inside};
use crate::approval::capped;
use crate::attachments::{self, Image};
use crate::claude::cut_output;
use regents_protocol::channel::{Autonomy, Decision};
use regents_protocol::run::{ApprovalAction, ApprovalAsk, Part, PlanItem, PlanState, RunEvent, Tokens, ToolState};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tokio::process::Command;

const INITIALIZE: u64 = 1;
const SESSION: u64 = 2;
const PROMPT: u64 = 3;
/// Só com `model`: o `session/prompt` gravado usa o id 3.
const MODEL: u64 = 4;
/// `session/load` de uma sessão que o `agy` não guarda.
const SESSION_NOT_FOUND: i64 = -32002;

/// O `agy` roda com um `--gemini-dir` do daemon que só tem o login do usuário, por link: as regras globais, os
/// plugins e as skills do usuário não entram no `Run` (medido: `--include-default-customizations=false` não basta).
pub fn command(launch: &Launch) -> std::io::Result<Command> {
    let home = launch.home.join("agy");
    std::fs::create_dir_all(&home)?;
    let user = Path::new(launch.env.get("HOME").map_or("", String::as_str)).join(".gemini");
    for name in LOGIN {
        adapter::link_login(&home, &user, name)?;
    }
    let mut command = adapter::base("REGENTS_AGY_BIN", "agy", launch);
    command
        .args(["acp", "--process-per-session", "--disable-telemetry"])
        .arg("--gemini-dir")
        .arg(&home);
    if let Some(delivery) = launch.delivery {
        command.arg("--add-dir").arg(&delivery.dir);
    }
    Ok(command)
}

const LOGIN: [&str; 4] = ["oauth_creds.json", "google_accounts.json", "installation_id", "user_id"];

/// O que o adapter faz com um `session/request_permission`: o `agy` pede para tudo, e o nível decide.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Ask,
    Reject,
}

/// Leitura e busca dentro da raiz rodam sem pedir; edição dentro da raiz só com `EditsAllowed`; comando, rede,
/// leitura fora da raiz e MCP do `Device` pedem, exceto em `Autonomous`. Um MCP que o `Run` não declarou é sempre
/// recusado.
pub fn verdict(
    autonomy: Autonomy,
    tool: &Value,
    servers: &[String],
    root: &std::path::Path,
    attachments: Option<&std::path::Path>,
) -> Verdict {
    if let Some(rest) = mcp_call(tool) {
        return match servers.iter().find(|server| rest.starts_with(&format!("{server}_"))) {
            Some(server) if server == "regents" => Verdict::Allow,
            Some(_) if autonomy == Autonomy::Autonomous => Verdict::Allow,
            Some(_) => Verdict::Ask,
            None => Verdict::Reject,
        };
    }
    let kind = tool["kind"].as_str().unwrap_or_default();
    let within = |folders: &[&std::path::Path]| {
        let paths = paths(tool);
        !paths.is_empty()
            && paths
                .iter()
                .all(|path| folders.iter().any(|folder| inside(folder, path)))
    };
    // Os anexos do `Run` são para ler: só a leitura entra na pasta deles.
    let readable: Vec<&std::path::Path> = std::iter::once(root).chain(attachments).collect();
    match (autonomy, kind) {
        (Autonomy::Autonomous, _) | (_, "think") => Verdict::Allow,
        (_, "read" | "search") if within(&readable) => Verdict::Allow,
        // Um `move` tem um destino que estes campos não mostram: pede sempre.
        (Autonomy::EditsAllowed, "edit" | "delete") if within(&[root]) => Verdict::Allow,
        _ => Verdict::Ask,
    }
}

fn paths(tool: &Value) -> Vec<String> {
    let located = tool["locations"].as_array().into_iter().flatten();
    let mut paths: Vec<String> = located
        .filter_map(|at| at["path"].as_str())
        .map(str::to_owned)
        .collect();
    let raw = &tool["rawInput"];
    for field in ["TargetFile", "AbsolutePath", "Path", "file_path", "path"] {
        if let Some(path) = raw[field].as_str() {
            paths.push(path.to_owned());
        }
    }
    paths
}

struct Tool {
    part: u32,
    name: String,
    input: Value,
}

#[derive(Default)]
pub struct Translator {
    input: String,
    /// A pasta dos anexos: o `agy` a recebe como diretório extra da sessão, e a leitura dela não pede aprovação.
    attachments: Option<PathBuf>,
    images: Vec<Image>,
    model: Option<String>,
    resume: Option<String>,
    autonomy: Autonomy,
    root: PathBuf,
    servers: Map<String, Value>,
    parts: Parts,
    session: Option<String>,
    /// O `session/load` reenvia o histórico antes da resposta: só o que vem depois do `prompt` conta.
    prompting: bool,
    /// O texto ou raciocínio aberto: o ACP não marca o fim de um bloco.
    block: Option<(u32, bool, String)>,
    tools: HashMap<String, Tool>,
    plan: Option<(u32, Vec<PlanItem>)>,
    started: bool,
    lost: bool,
    outcome: Option<Outcome>,
}

impl Translator {
    pub fn new(launch: &Launch) -> Self {
        Self {
            input: launch.input.to_owned(),
            attachments: launch.delivery.map(|delivery| delivery.dir.clone()),
            images: launch
                .delivery
                .map_or_else(Vec::new, |delivery| delivery.images.clone()),
            model: launch.model.map(str::to_owned),
            resume: launch.resume.map(str::to_owned),
            autonomy: launch.autonomy,
            root: launch.root.to_owned(),
            servers: launch.mcp_servers.clone(),
            ..Self::default()
        }
    }

    fn session_params(&self) -> Value {
        let servers: Vec<Value> = self
            .servers
            .iter()
            .map(|(name, server)| {
                let env: Vec<Value> = server["env"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(|(name, value)| json!({ "name": name, "value": value }))
                    .collect();
                json!({ "name": name, "command": server["command"], "args": server["args"].as_array().cloned().unwrap_or_default(), "env": env })
            })
            .collect();
        let mut params = json!({ "cwd": self.root, "mcpServers": servers });
        if let Some(dir) = &self.attachments {
            params["additionalDirectories"] = json!([dir]);
        }
        if let Some(session) = &self.resume {
            params["sessionId"] = json!(session);
        }
        params
    }

    fn prompt(&mut self, steps: &mut Vec<Step>) {
        self.prompting = true;
        let mut prompt = vec![json!({ "type": "text", "text": self.input })];
        prompt.extend(self.images.iter().flat_map(|image| {
            [
                json!({ "type": "text", "text": attachments::label(&image.path) }),
                json!({ "type": "image", "data": image.data, "mimeType": image.media_type }),
            ]
        }));
        let params = json!({ "sessionId": self.session, "prompt": prompt });
        steps.push(Step::Write(request(PROMPT, "session/prompt", params)));
    }

    fn fail(&mut self, steps: &mut Vec<Step>, error: &str) {
        self.outcome = Some(Outcome {
            success: false,
            error: cut_message(error),
            tokens: adapter::NO_TOKENS,
        });
        steps.push(Step::CloseInput);
    }

    fn response(&mut self, message: &Value, steps: &mut Vec<Step>) {
        let error = &message["error"];
        let failure = error["message"]
            .as_str()
            .unwrap_or("o `agy` recusou o pedido")
            .to_owned();
        match message["id"].as_u64() {
            Some(INITIALIZE) if error.is_null() => {
                let method = if self.resume.is_some() {
                    "session/load"
                } else {
                    "session/new"
                };
                steps.push(Step::Write(request(SESSION, method, self.session_params())));
            }
            Some(SESSION) if error.is_null() => {
                let session = message["result"]["sessionId"]
                    .as_str()
                    .map(str::to_owned)
                    .or(self.resume.clone());
                let session = session.unwrap_or_default();
                self.started = true;
                self.session = Some(session.clone());
                self.parts.event(
                    steps,
                    RunEvent::Started {
                        native_session_id: session.clone(),
                    },
                );
                match self.model.clone() {
                    Some(model) => {
                        let params = json!({ "sessionId": session, "modelId": model });
                        steps.push(Step::Write(request(MODEL, "session/set_model", params)));
                    }
                    None => self.prompt(steps),
                }
            }
            Some(SESSION) if self.resume.is_some() && error["code"].as_i64() == Some(SESSION_NOT_FOUND) => {
                self.lost = true;
                steps.push(Step::CloseInput);
            }
            Some(MODEL) if error.is_null() => self.prompt(steps),
            Some(PROMPT) if error.is_null() => {
                self.close_block(steps);
                let result = &message["result"];
                let reason = result["stopReason"].as_str().unwrap_or_default();
                // Sem `usage.updated`: o `usage_update` do agy é o tamanho do contexto, com cache_read dentro; só este resultado separa os campos.
                let usage = &result["usage"];
                let count = |field: &str| usage[field].as_u64().unwrap_or_default();
                self.outcome = Some(Outcome {
                    success: reason == "end_turn",
                    error: format!("o turno terminou como `{reason}`"),
                    tokens: Tokens {
                        input: count("inputTokens"),
                        cache_write: count("cachedWriteTokens"),
                        cache_read: count("cachedReadTokens"),
                        output: count("outputTokens"),
                    },
                });
                steps.push(Step::CloseInput);
            }
            Some(INITIALIZE | SESSION | MODEL | PROMPT) => self.fail(steps, &failure),
            _ => {}
        }
    }

    fn permission(&mut self, message: &Value, steps: &mut Vec<Step>) {
        let tool = &message["params"]["toolCall"];
        let servers: Vec<String> = self.servers.keys().cloned().collect();
        match verdict(self.autonomy, tool, &servers, &self.root, self.attachments.as_deref()) {
            Verdict::Allow => steps.push(Step::Write(answer(message, Decision::ApproveOnce))),
            Verdict::Reject => steps.push(Step::Write(answer(message, Decision::Reject))),
            Verdict::Ask => {
                let key = match &message["id"] {
                    Value::String(id) => id.clone(),
                    id => id.to_string(),
                };
                let part = tool["toolCallId"]
                    .as_str()
                    .and_then(|id| self.tools.get(id))
                    .map(|tool| tool.part);
                let ask = ApprovalAsk {
                    key,
                    part,
                    action: action(tool),
                    reason: None,
                    session_rules: Vec::new(),
                };
                steps.extend(self.parts.flush().map(Step::Event));
                steps.push(Step::Ask {
                    request: message.clone(),
                    ask,
                });
            }
        }
    }

    fn update(&mut self, update: &Value, steps: &mut Vec<Step>) {
        match update["sessionUpdate"].as_str() {
            Some("agent_message_chunk") => self.chunk(update, false, steps),
            Some("agent_thought_chunk") => self.chunk(update, true, steps),
            Some("tool_call") => self.tool_call(update, steps),
            Some("tool_call_update") => {
                if !update["toolCallId"]
                    .as_str()
                    .is_some_and(|id| self.tools.contains_key(id))
                {
                    self.tool_call(update, steps);
                }
                if matches!(update["status"].as_str(), Some("completed" | "failed")) {
                    self.tool_done(update, steps);
                }
            }
            Some("plan") => self.plan(plan_items(&update["entries"], "content"), steps),
            _ => {}
        }
    }

    fn chunk(&mut self, update: &Value, reasoning: bool, steps: &mut Vec<Step>) {
        let Some(text) = update["content"]["text"].as_str().filter(|text| !text.is_empty()) else {
            return;
        };
        if self.block.as_ref().is_some_and(|block| block.1 != reasoning) {
            self.close_block(steps);
        }
        if self.block.is_none() {
            let index = self.parts.open();
            let part = block_part(reasoning, String::new());
            self.parts.event(steps, RunEvent::PartOpened { index, part });
            self.block = Some((index, reasoning, String::new()));
        }
        let (index, _, kept) = self.block.as_mut().expect("o bloco acabou de abrir");
        kept.push_str(text);
        let index = *index;
        self.parts.delta(steps, index, text);
    }

    fn close_block(&mut self, steps: &mut Vec<Step>) {
        if let Some((index, reasoning, text)) = self.block.take() {
            self.parts.event(
                steps,
                RunEvent::PartClosed {
                    index,
                    part: block_part(reasoning, text),
                },
            );
        }
    }

    fn tool_call(&mut self, update: &Value, steps: &mut Vec<Step>) {
        let Some(id) = update["toolCallId"].as_str() else {
            return;
        };
        if self.tools.contains_key(id) {
            return;
        }
        // O agy dá o plano como a ferramenta `update_steps`, não como `sessionUpdate: "plan"`.
        if update["name"] == "update_steps" {
            let items = plan_items(&update["rawInput"]["steps"], "title");
            if !items.is_empty() {
                self.plan(items, steps);
            }
            return;
        }
        self.close_block(steps);
        let (name, input) = tool_shape(update);
        let index = self.parts.open();
        let opened = Part::Tool {
            name: name.clone(),
            input: input.clone(),
            state: ToolState::Running,
            output: None,
        };
        self.tools.insert(
            id.to_owned(),
            Tool {
                part: index,
                name,
                input,
            },
        );
        self.parts.event(steps, RunEvent::PartOpened { index, part: opened });
    }

    fn tool_done(&mut self, update: &Value, steps: &mut Vec<Step>) {
        let Some(tool) = update["toolCallId"].as_str().and_then(|id| self.tools.remove(id)) else {
            return;
        };
        let output = match &update["rawOutput"] {
            Value::String(text) => text.clone(),
            Value::Null => contents(&update["content"]),
            raw => raw["output"].as_str().map_or_else(|| raw.to_string(), str::to_owned),
        };
        let closed = Part::Tool {
            name: tool.name,
            input: tool.input,
            state: if update["status"] == "failed" {
                ToolState::Failed
            } else {
                ToolState::Completed
            },
            output: Some(cut_output(&output)),
        };
        self.parts.event(
            steps,
            RunEvent::PartClosed {
                index: tool.part,
                part: closed,
            },
        );
    }

    fn plan(&mut self, items: Vec<PlanItem>, steps: &mut Vec<Step>) {
        self.close_block(steps);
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
}

impl Adapter for Translator {
    fn opening(&mut self) -> Vec<String> {
        let params = json!({
            "protocolVersion": 1,
            "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
            "clientInfo": { "name": "regents", "version": env!("CARGO_PKG_VERSION") },
        });
        vec![request(INITIALIZE, "initialize", params)]
    }

    fn feed(&mut self, message: &Value) -> Vec<Step> {
        let mut steps = Vec::new();
        match (message["method"].as_str(), message["id"].is_null()) {
            (None, _) => self.response(message, &mut steps),
            (Some("session/request_permission"), false) => self.permission(message, &mut steps),
            (Some("session/update"), true) if self.prompting => self.update(&message["params"]["update"], &mut steps),
            // Pedidos de arquivo ou terminal: o Regents não os oferece no `initialize`.
            (Some(_), false) => {
                let error = json!({ "code": -32601, "message": "Regents does not support this request" });
                let reply = json!({ "jsonrpc": "2.0", "id": message["id"], "error": error });
                steps.push(Step::Write(reply.to_string()));
            }
            _ => {}
        }
        steps
    }

    fn reply(&mut self, request: &Value, decision: Decision, _message: Option<&str>) -> Vec<String> {
        vec![answer(request, decision)]
    }

    fn interrupt(&mut self) -> Vec<Step> {
        match (&self.session, self.prompting) {
            (Some(session), true) => {
                let cancel =
                    json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": session } });
                vec![Step::Write(cancel.to_string())]
            }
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
        let mut steps = Vec::new();
        self.close_block(&mut steps);
        let mut events: Vec<RunEvent> = steps
            .into_iter()
            .filter_map(|step| match step {
                Step::Event(event) => Some(event),
                _ => None,
            })
            .collect();
        events.extend(self.flush());
        if let Some((index, items)) = self.plan.take() {
            events.push(RunEvent::PartClosed {
                index,
                part: Part::Plan { items },
            });
        }
        events.push(adapter::finished(
            self.outcome.take(),
            stopped,
            exit_code,
            stderr,
            "agy",
        ));
        events
    }
}

fn request(id: u64, method: &str, params: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string()
}

/// A opção que o `agy` ofereceu para a decisão. Aprovar no `Run` nunca usa `allow_always`, que o `agy` pode
/// gravar nas configurações do usuário e durar além do `Run`.
fn answer(request: &Value, decision: Decision) -> String {
    let options = request["params"]["options"].as_array().cloned().unwrap_or_default();
    let pick = |kinds: &[&str]| {
        kinds
            .iter()
            .find_map(|kind| options.iter().find(|option| option["kind"] == *kind))
            .and_then(|option| option["optionId"].as_str())
            .map(str::to_owned)
    };
    let chosen = match decision {
        Decision::ApproveOnce => pick(&["allow_once"]),
        Decision::ApproveRun => pick(&["allow_once"]),
        Decision::Reject | Decision::Unknown => pick(&["reject_once", "reject_always"]),
    };
    let outcome = match chosen {
        Some(option) => json!({ "outcome": "selected", "optionId": option }),
        None => json!({ "outcome": "cancelled" }),
    };
    json!({ "jsonrpc": "2.0", "id": request["id"], "result": { "outcome": outcome } }).to_string()
}

fn plan_items(entries: &Value, text: &str) -> Vec<PlanItem> {
    entries
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| PlanItem {
            text: entry[text].as_str().unwrap_or_default().to_owned(),
            state: match entry["status"].as_str() {
                Some("in_progress") => PlanState::InProgress,
                Some("completed" | "done") => PlanState::Completed,
                _ => PlanState::Pending,
            },
        })
        .collect()
}

fn block_part(reasoning: bool, text: String) -> Part {
    if reasoning {
        Part::Reasoning { text }
    } else {
        Part::Text { text }
    }
}

/// Os nomes que a tela já conhece: `run_command` vira `Bash`, `mcp_regents_x` vira `mcp__regents__x`.
fn tool_shape(tool: &Value) -> (String, Value) {
    let name = tool["name"].as_str().or(tool["title"].as_str()).unwrap_or_default();
    let raw = &tool["rawInput"];
    if let Some((server, tool_name)) = mcp_call(tool).as_deref().and_then(|rest| rest.split_once('_')) {
        let input = if name == CALL_MCP_TOOL { &raw["Arguments"] } else { raw };
        return (format!("mcp__{server}__{tool_name}"), capped(input));
    }
    match (name, tool["kind"].as_str()) {
        ("run_command", _) | (_, Some("execute")) => ("Bash".to_owned(), json!({ "command": command_of(tool) })),
        _ => (name.to_owned(), capped(raw)),
    }
}

/// O `agy` 1.5 chama um MCP por `call_mcp_tool` (`kind: execute`, servidor e ferramenta no `rawInput`); antes, por
/// `mcp_<servidor>_<ferramenta>`.
const CALL_MCP_TOOL: &str = "call_mcp_tool";

/// `<servidor>_<ferramenta>` de uma chamada de MCP, nas duas formas.
fn mcp_call(tool: &Value) -> Option<String> {
    let name = tool["name"].as_str().unwrap_or_default();
    if name == CALL_MCP_TOOL {
        let raw = &tool["rawInput"];
        return Some(format!(
            "{}_{}",
            raw["ServerName"].as_str().unwrap_or_default(),
            raw["ToolName"].as_str().unwrap_or_default()
        ));
    }
    name.strip_prefix("mcp_").map(str::to_owned)
}

fn command_of(tool: &Value) -> String {
    let raw = &tool["rawInput"];
    ["CommandLine", "command"]
        .iter()
        .find_map(|field| raw[field].as_str())
        .or(tool["title"].as_str())
        .unwrap_or_default()
        .to_owned()
}

fn action(tool: &Value) -> ApprovalAction {
    let (name, input) = tool_shape(tool);
    match tool["kind"].as_str() {
        Some("execute") if mcp_call(tool).is_none() => ApprovalAction::Command {
            command: cut_output(&command_of(tool)),
        },
        Some("edit" | "delete" | "move") => {
            let diffs: Vec<String> = tool["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|content| content["type"] == "diff")
                .map(|diff| {
                    adapter::unified(
                        diff["path"].as_str().unwrap_or_default(),
                        diff["oldText"].as_str().unwrap_or_default(),
                        diff["newText"].as_str().unwrap_or_default(),
                    )
                })
                .collect();
            adapter::edit(&paths(tool), &diffs, capped(&tool["rawInput"]))
        }
        _ => ApprovalAction::Tool { name, input },
    }
}

fn contents(content: &Value) -> String {
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item["content"]["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::{Launch, Translator, Verdict, action, command, verdict};
    use crate::adapter::{Adapter, Step};
    use crate::attachments::{Delivery, Image};
    use regents_protocol::channel::Autonomy;
    use regents_protocol::run::{ApprovalAction, Part, PlanState, RunEvent};
    use serde_json::{Map, Value, json};
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};

    /// A gravação real de um `agy` 1.5.19: um plano de 2 passos que cria `um.txt` e `dois.txt`.
    fn recorded(autonomy: Autonomy) -> (Vec<ApprovalAction>, Vec<String>) {
        let (asks, writes, _) = recorded_events(autonomy);
        (asks, writes)
    }

    fn recorded_events(autonomy: Autonomy) -> (Vec<ApprovalAction>, Vec<String>, Vec<RunEvent>) {
        let env = HashMap::new();
        let servers = Map::new();
        let launch = Launch {
            cli: "agy",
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
        let (mut asks, mut writes, mut events) = (Vec::new(), Vec::new(), Vec::new());
        let script = include_str!("../tests/fixtures/agy/edit.ndjson").replace("__ROOT__", "/w/proj");
        for line in script.lines().filter(|line| !line.contains("\"await\"")) {
            for step in translator.feed(&serde_json::from_str::<Value>(line).unwrap()) {
                match step {
                    Step::Ask { ask, .. } => asks.push(ask.action),
                    Step::Write(line) => writes.push(line),
                    Step::Event(event) => events.push(event),
                    _ => {}
                }
            }
        }
        events.extend(translator.flush());
        (asks, writes, events)
    }

    #[test]
    fn the_update_steps_tool_of_a_recorded_run_is_a_plan_part_and_not_a_tool() {
        let (_, _, events) = recorded_events(Autonomy::EditsAllowed);
        let tools: Vec<_> = events
            .iter()
            .filter(|event| matches!(event, RunEvent::PartOpened { part: Part::Tool { name, .. }, .. } if name == "update_steps"))
            .collect();
        assert!(tools.is_empty(), "{tools:?}");
        let Some(RunEvent::PartOpened {
            index,
            part: Part::Plan { items },
        }) = events.iter().find(|event| {
            matches!(
                event,
                RunEvent::PartOpened {
                    part: Part::Plan { .. },
                    ..
                }
            )
        })
        else {
            panic!("sem parte de plano: {events:?}");
        };
        assert_eq!(items[0].text, "Criar um.txt com a linha um");
        assert_eq!(items[0].state, PlanState::InProgress);
        let Some(RunEvent::PlanUpdated { index: last, items }) = events
            .iter()
            .rev()
            .find(|event| matches!(event, RunEvent::PlanUpdated { .. }))
        else {
            panic!("sem plan.updated: {events:?}");
        };
        assert_eq!(last, index);
        assert!(items.iter().all(|item| item.state == PlanState::Completed), "{items:?}");
    }

    #[test]
    fn the_cards_of_a_recorded_edit_name_each_file_and_its_new_text() {
        let (asks, _) = recorded(Autonomy::Supervised);
        let [
            ApprovalAction::Edit {
                path: um, diff: first, ..
            },
            ApprovalAction::Edit {
                path: dois,
                diff: second,
                ..
            },
        ] = asks.as_slice()
        else {
            panic!("{asks:?}");
        };
        assert_eq!((um.as_str(), dois.as_str()), ("/w/proj/um.txt", "/w/proj/dois.txt"));
        assert!(first.as_deref().unwrap().contains("+um"), "{first:?}");
        assert!(second.as_deref().unwrap().contains("+dois"), "{second:?}");
    }

    #[test]
    fn edits_allowed_answers_the_recorded_edits_inside_the_root_with_allow_once() {
        let (asks, writes) = recorded(Autonomy::EditsAllowed);
        assert!(asks.is_empty(), "{asks:?}");
        let answers: Vec<_> = writes.iter().filter(|line| line.contains("optionId")).collect();
        assert_eq!(answers.len(), 2, "{writes:?}");
        assert!(
            answers.iter().all(|line| line.contains(r#""optionId":"allow""#)),
            "{answers:?}"
        );
    }

    fn delivered() -> Delivery {
        Delivery {
            dir: PathBuf::from("/tmp/regents-run-7-3"),
            images: vec![Image {
                media_type: "image/png".to_owned(),
                data: "iVBORw==".to_owned(),
                path: PathBuf::from("/tmp/regents-run-7-3/5-print.png"),
            }],
        }
    }

    #[test]
    fn the_session_gets_the_attachments_folder_and_the_prompt_carries_the_image_block() {
        let (env, servers, delivery) = (HashMap::new(), Map::new(), delivered());
        for resume in [None, Some("sessao-1")] {
            let launch = Launch {
                cli: "agy",
                model: None,
                resume,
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

            let session = writes(translator.feed(&json!({ "id": 1, "result": {} })));
            let prompt = writes(translator.feed(&json!({ "id": 2, "result": { "sessionId": "s-1" } })));

            let method = if resume.is_some() {
                "session/load"
            } else {
                "session/new"
            };
            assert_eq!(session[0]["method"], method);
            assert_eq!(
                session[0]["params"]["additionalDirectories"],
                json!(["/tmp/regents-run-7-3"])
            );
            assert_eq!(prompt.last().unwrap()["method"], "session/prompt");
            assert_eq!(
                prompt.last().unwrap()["params"]["prompt"],
                json!([
                    { "type": "text", "text": "veja" },
                    { "type": "text", "text": "Image: /tmp/regents-run-7-3/5-print.png" },
                    { "type": "image", "data": "iVBORw==", "mimeType": "image/png" },
                ])
            );
        }
    }

    #[test]
    fn the_attachments_folder_is_readable_without_asking_and_never_writable() {
        let (root, folder) = (Path::new("/w/proj"), Path::new("/tmp/regents-run-7-3"));
        let read = json!({ "name": "view_file", "kind": "read", "locations": [{ "path": "/tmp/regents-run-7-3/5-print.png" }] });
        let write =
            json!({ "name": "write_file", "kind": "edit", "locations": [{ "path": "/tmp/regents-run-7-3/x" }] });
        let elsewhere =
            json!({ "name": "view_file", "kind": "read", "locations": [{ "path": "/tmp/regents-run-8-1/a" }] });

        assert_eq!(
            verdict(Autonomy::Supervised, &read, &[], root, Some(folder)),
            Verdict::Allow
        );
        assert_eq!(verdict(Autonomy::Supervised, &read, &[], root, None), Verdict::Ask);
        assert_eq!(
            verdict(Autonomy::EditsAllowed, &write, &[], root, Some(folder)),
            Verdict::Ask
        );
        assert_eq!(
            verdict(Autonomy::Supervised, &elsewhere, &[], root, Some(folder)),
            Verdict::Ask
        );
    }

    #[test]
    fn the_agy_dir_of_the_daemon_holds_only_the_login_of_the_user() {
        let dir = tempfile::tempdir().unwrap();
        let gemini = dir.path().join("user/.gemini");
        std::fs::create_dir_all(&gemini).unwrap();
        std::fs::write(gemini.join("oauth_creds.json"), "{}").unwrap();
        std::fs::write(gemini.join("GEMINI.md"), "regra global").unwrap();
        let env = HashMap::from([("HOME".to_owned(), dir.path().join("user").display().to_string())]);
        let servers = Map::new();
        let home = dir.path().join("daemon");
        let launch = Launch {
            cli: "agy",
            model: None,
            resume: None,
            autonomy: Autonomy::Supervised,
            root: dir.path(),
            input: "faça",
            env: &env,
            mcp_config: Path::new("/nada"),
            mcp_servers: &servers,
            home: &home,
            delivery: None,
        };
        let command = command(&launch).unwrap();
        let args: Vec<_> = command.as_std().get_args().collect();
        assert!(!args.iter().any(|arg| *arg == "--add-dir"));
        let ours = home.join("agy");
        assert!(
            args.windows(2)
                .any(|pair| pair[0] == "--gemini-dir" && pair[1] == ours.as_os_str()),
            "{args:?}"
        );
        assert_eq!(
            std::fs::read_link(ours.join("oauth_creds.json")).unwrap(),
            gemini.join("oauth_creds.json")
        );
        assert!(!ours.join("GEMINI.md").exists());
    }

    #[test]
    fn each_level_allows_only_what_it_frees_and_a_foreign_mcp_is_always_rejected() {
        let root = Path::new("/w/proj");
        let servers = ["regents".to_owned(), "github".to_owned()];
        let read = json!({ "name": "view_file", "kind": "read", "locations": [{ "path": "/w/proj/a.txt" }] });
        let edit_in = json!({ "name": "write_to_file", "kind": "edit", "locations": [{ "path": "/w/proj/a.txt" }] });
        let edit_out = json!({ "name": "write_to_file", "kind": "edit", "locations": [{ "path": "/etc/hosts" }] });
        let edit_unknown = json!({ "name": "write_to_file", "kind": "edit" });
        let command = json!({ "name": "run_command", "kind": "execute" });
        let fetch = json!({ "name": "read_url", "kind": "fetch" });
        let regents = json!({ "name": "mcp_regents_post_message", "kind": "other" });
        let github = json!({ "name": "mcp_github_list_issues", "kind": "other" });
        let foreign = json!({ "name": "mcp_herdr_send", "kind": "other" });
        let call = |server: &str| {
            json!({ "name": "call_mcp_tool", "kind": "execute", "title": "MCP Tool x",
                "rawInput": { "ServerName": server, "ToolName": "wiki_search", "Arguments": {} } })
        };
        for autonomy in [
            Autonomy::Supervised,
            Autonomy::EditsAllowed,
            Autonomy::Unknown,
            Autonomy::Autonomous,
        ] {
            assert_eq!(
                verdict(autonomy, &call("regents"), &servers, root, None),
                Verdict::Allow
            );
            assert_eq!(verdict(autonomy, &call("herdr"), &servers, root, None), Verdict::Reject);
        }
        assert_eq!(
            verdict(Autonomy::Supervised, &call("github"), &servers, root, None),
            Verdict::Ask
        );
        assert_eq!(
            verdict(Autonomy::Autonomous, &call("github"), &servers, root, None),
            Verdict::Allow
        );
        let shown = action(&call("github"));
        assert!(
            matches!(&shown, ApprovalAction::Tool { name, .. } if name == "mcp__github__wiki_search"),
            "{shown:?}"
        );
        let table = [
            (
                Autonomy::Supervised,
                [
                    Verdict::Allow,
                    Verdict::Ask,
                    Verdict::Ask,
                    Verdict::Ask,
                    Verdict::Ask,
                    Verdict::Ask,
                    Verdict::Allow,
                    Verdict::Ask,
                    Verdict::Reject,
                ],
            ),
            (
                Autonomy::Unknown,
                [
                    Verdict::Allow,
                    Verdict::Ask,
                    Verdict::Ask,
                    Verdict::Ask,
                    Verdict::Ask,
                    Verdict::Ask,
                    Verdict::Allow,
                    Verdict::Ask,
                    Verdict::Reject,
                ],
            ),
            (
                Autonomy::EditsAllowed,
                [
                    Verdict::Allow,
                    Verdict::Allow,
                    Verdict::Ask,
                    Verdict::Ask,
                    Verdict::Ask,
                    Verdict::Ask,
                    Verdict::Allow,
                    Verdict::Ask,
                    Verdict::Reject,
                ],
            ),
            (
                Autonomy::Autonomous,
                [
                    Verdict::Allow,
                    Verdict::Allow,
                    Verdict::Allow,
                    Verdict::Allow,
                    Verdict::Allow,
                    Verdict::Allow,
                    Verdict::Allow,
                    Verdict::Allow,
                    Verdict::Reject,
                ],
            ),
        ];
        for (autonomy, expected) in table {
            let tools = [
                &read,
                &edit_in,
                &edit_out,
                &edit_unknown,
                &command,
                &fetch,
                &regents,
                &github,
                &foreign,
            ];
            for (tool, expected) in tools.into_iter().zip(expected) {
                assert_eq!(
                    verdict(autonomy, tool, &servers, root, None),
                    expected,
                    "{autonomy:?} {tool}"
                );
            }
        }
    }

    #[test]
    fn a_move_always_asks_below_autonomous_and_the_path_field_of_agy_counts() {
        let root = Path::new("/w/proj");
        let moved = json!({ "name": "move_file", "kind": "move", "locations": [{ "path": "/w/proj/a.txt" }] });
        assert_eq!(verdict(Autonomy::EditsAllowed, &moved, &[], root, None), Verdict::Ask);
        assert_eq!(verdict(Autonomy::Autonomous, &moved, &[], root, None), Verdict::Allow);
        let read = |path: &str| json!({ "name": "view_file", "kind": "read", "rawInput": { "Path": path } });
        assert_eq!(
            verdict(Autonomy::Supervised, &read("/w/proj/a.txt"), &[], root, None),
            Verdict::Allow
        );
        assert_eq!(
            verdict(Autonomy::Supervised, &read("/etc/hosts"), &[], root, None),
            Verdict::Ask
        );
    }

    #[test]
    fn a_read_or_search_outside_the_root_or_without_a_path_asks_below_autonomous() {
        let root = Path::new("/w/proj");
        let outside = json!({ "name": "view_file", "kind": "read", "rawInput": { "AbsolutePath": "/etc/hosts" } });
        let unknown = json!({ "name": "grep_search", "kind": "search" });
        for tool in [&outside, &unknown] {
            for autonomy in [Autonomy::Supervised, Autonomy::EditsAllowed, Autonomy::Unknown] {
                assert_eq!(
                    verdict(autonomy, tool, &[], root, None),
                    Verdict::Ask,
                    "{autonomy:?} {tool}"
                );
            }
            assert_eq!(verdict(Autonomy::Autonomous, tool, &[], root, None), Verdict::Allow);
        }
    }
}
