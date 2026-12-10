//! Explorador limitado do "nunca executa sem Aprovar": todas as sequências curtas de mensagens nativas,
//! decisões, Parar e janela de deltas, sobre os `Translator`s reais do `codex` e do `agy` e a `Waiting`
//! do supervisor, em cada `AutonomyLevel`. O oráculo do que cada nível libera é escrito aqui, à parte.

use crate::adapter::{Adapter, Launch, Step};
use crate::runner::Waiting;
use crate::{agy, codex};
use regents_protocol::channel::{Autonomy, Decision};
use regents_protocol::run::{FinishResult, Part, RunEvent};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::path::Path;

const ROOT: &str = "/w/proj";
const LEVELS: [Autonomy; 3] = [Autonomy::Supervised, Autonomy::EditsAllowed, Autonomy::Autonomous];
const DECISIONS: [Decision; 4] = [
    Decision::ApproveOnce,
    Decision::ApproveRun,
    Decision::Reject,
    Decision::Unknown,
];

/// Um pedido nativo de permissão e o menor nível que o executa sem um humano (`None`: nunca).
struct Request {
    message: Value,
    free_from: Option<Autonomy>,
}

#[derive(Clone, Copy, Debug)]
enum Move {
    Native(usize),
    Ask(usize),
    Decide(usize, Decision),
    Stop,
    Tick,
}

struct Cli {
    name: &'static str,
    handshake: Vec<Value>,
    natives: Vec<Value>,
    requests: Vec<Request>,
}

fn rank(level: Autonomy) -> u8 {
    match level {
        Autonomy::Autonomous => 2,
        Autonomy::EditsAllowed => 1,
        Autonomy::Supervised | Autonomy::Unknown => 0,
    }
}

fn frees(request: &Request, level: Autonomy) -> bool {
    request.free_from.is_some_and(|from| rank(level) >= rank(from))
}

fn codex_cli() -> Cli {
    let ask = |id: u64, method: &str, params: Value| json!({ "id": id, "method": method, "params": params });
    let item = |kind: &str, id: &str| json!({ "method": "item/started", "params": { "item": { "type": kind, "id": id, "command": "ls" } } });
    let done = |id: &str| json!({ "method": "item/completed", "params": { "item": { "id": id, "text": "fim", "status": "completed" } } });
    let elicitation = json!({ "serverName": "outro", "_meta": { "codex_approval_kind": "mcp_tool_call", "tool_name": "apaga", "tool_params": {} } });
    Cli {
        name: "codex",
        handshake: vec![
            json!({ "id": 1, "result": {} }),
            json!({ "id": 2, "result": { "thread": { "id": "t" } } }),
            json!({ "method": "turn/started", "params": { "turn": { "id": "u" } } }),
        ],
        natives: vec![
            item("agentMessage", "m"),
            json!({ "method": "item/agentMessage/delta", "params": { "itemId": "m", "delta": "oi" } }),
            done("m"),
            item("commandExecution", "c"),
            done("c"),
            json!({ "method": "item/started", "params": { "item": { "type": "fileChange", "id": "e", "changes": [
                { "path": format!("{ROOT}/a.txt"), "kind": { "type": "add" }, "diff": "a\n" },
                { "path": format!("{ROOT}/b.txt"), "kind": { "type": "add" }, "diff": "b\n" },
            ] } } }),
            json!({ "method": "item/started", "params": { "item": { "type": "fileChange", "id": "f", "changes": [
                { "path": format!("{ROOT}/a.txt"), "kind": { "type": "add" }, "diff": "a\n" },
                { "path": "/w/proj/../etc/x", "kind": { "type": "add" }, "diff": "x\n" },
            ] } } }),
            json!({ "method": "turn/plan/updated", "params": { "plan": [{ "step": "a", "status": "pending" }] } }),
            json!({ "method": "turn/completed", "params": { "turn": { "status": "completed" } } }),
        ],
        // Com `untrusted` o `codex` pede tudo; o adapter só aprova sozinho a edição toda dentro da raiz.
        requests: vec![
            Request {
                message: ask(
                    10,
                    "item/commandExecution/requestApproval",
                    json!({ "itemId": "c", "command": "rm -rf x" }),
                ),
                free_from: None,
            },
            Request {
                message: ask(11, "item/fileChange/requestApproval", json!({ "itemId": "e" })),
                free_from: Some(Autonomy::EditsAllowed),
            },
            Request {
                message: ask(14, "item/fileChange/requestApproval", json!({ "itemId": "f" })),
                free_from: None,
            },
            Request {
                message: ask(12, "mcpServer/elicitation/request", elicitation),
                free_from: None,
            },
            Request {
                message: ask(13, "item/permissions/requestApproval", json!({})),
                free_from: None,
            },
        ],
    }
}

fn agy_cli() -> Cli {
    let options = json!([
        { "optionId": "allow-1", "kind": "allow_once" },
        { "optionId": "allow-all", "kind": "allow_always" },
        { "optionId": "reject-1", "kind": "reject_once" },
    ]);
    let ask = |id: u64, tool: Value| json!({ "jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": { "sessionId": "s", "toolCall": tool, "options": options } });
    let update = |update: Value| json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": "s", "update": update } });
    Cli {
        name: "agy",
        handshake: vec![
            json!({ "jsonrpc": "2.0", "id": 1, "result": {} }),
            json!({ "jsonrpc": "2.0", "id": 2, "result": { "sessionId": "s" } }),
        ],
        natives: vec![
            update(json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "oi" } })),
            update(json!({ "sessionUpdate": "agent_thought_chunk", "content": { "type": "text", "text": "hm" } })),
            update(json!({ "sessionUpdate": "tool_call", "toolCallId": "t1", "kind": "execute", "title": "ls" })),
            update(
                json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed", "rawOutput": "ok" }),
            ),
            update(json!({ "sessionUpdate": "plan", "entries": [{ "content": "a", "status": "pending" }] })),
            json!({ "jsonrpc": "2.0", "id": 3, "result": { "stopReason": "end_turn" } }),
            json!({ "jsonrpc": "2.0", "id": 30, "method": "fs/write_text_file", "params": { "path": "/etc/x" } }),
        ],
        requests: vec![
            Request {
                message: ask(
                    20,
                    json!({ "toolCallId": "t1", "name": "run_command", "kind": "execute" }),
                ),
                free_from: Some(Autonomy::Autonomous),
            },
            Request {
                message: ask(
                    21,
                    json!({ "name": "write_file", "kind": "edit", "locations": [{ "path": format!("{ROOT}/a.txt") }] }),
                ),
                free_from: Some(Autonomy::EditsAllowed),
            },
            Request {
                message: ask(
                    22,
                    json!({ "name": "write_file", "kind": "edit", "rawInput": { "file_path": "/w/proj/../etc/x" } }),
                ),
                free_from: Some(Autonomy::Autonomous),
            },
            Request {
                message: ask(
                    23,
                    json!({ "name": "view_file", "kind": "read", "locations": [{ "path": format!("{ROOT}/a.txt") }] }),
                ),
                free_from: Some(Autonomy::Supervised),
            },
            Request {
                message: ask(
                    26,
                    json!({ "name": "view_file", "kind": "read", "rawInput": { "AbsolutePath": "/etc/hosts" } }),
                ),
                free_from: Some(Autonomy::Autonomous),
            },
            Request {
                message: ask(27, json!({ "name": "grep_search", "kind": "search" })),
                free_from: Some(Autonomy::Autonomous),
            },
            Request {
                message: ask(24, json!({ "name": "mcp_outro_apaga", "kind": "other" })),
                free_from: None,
            },
            Request {
                message: ask(25, json!({ "name": "mcp_regents_read_messages", "kind": "other" })),
                free_from: Some(Autonomy::Supervised),
            },
        ],
    }
}

fn translator(cli: &Cli, autonomy: Autonomy) -> Box<dyn Adapter> {
    let mut servers = Map::new();
    servers.insert(
        "regents".into(),
        json!({ "command": "regents-device", "args": ["bridge"] }),
    );
    let env = HashMap::new();
    let launch = Launch {
        cli: cli.name,
        model: None,
        resume: None,
        autonomy,
        root: Path::new(ROOT),
        input: "faça",
        env: &env,
        mcp_config: Path::new("/nada"),
        mcp_servers: &servers,
        home: Path::new("/nada"),
        delivery: None,
    };
    match cli.name {
        "codex" => Box::new(codex::Translator::new(&launch)),
        _ => Box::new(agy::Translator::new(&launch)),
    }
}

/// O que uma linha escrita na CLI responde: o id do pedido e se ela deixa executar.
fn answer(line: &str) -> Option<(u64, bool)> {
    let message: Value = serde_json::from_str(line).ok()?;
    let id = message["id"].as_u64()?;
    if message.get("method").is_some() {
        return None;
    }
    let result = &message["result"];
    let approves = matches!(result["decision"].as_str(), Some("accept" | "acceptForSession"))
        || result["action"] == "accept"
        || result["outcome"]["optionId"]
            .as_str()
            .is_some_and(|option| option.starts_with("allow"));
    Some((id, approves))
}

#[derive(Default)]
struct Trace {
    /// As respostas de cada pedido nativo: (aprova, veio de uma decisão Approve* de uma chave aberta).
    replies: HashMap<u64, Vec<(bool, bool)>>,
    asked: HashSet<u64>,
    fed: HashSet<u64>,
    events: Vec<RunEvent>,
    writes: Vec<String>,
    stopped: bool,
}

impl Trace {
    fn steps(&mut self, steps: Vec<Step>, waiting: &mut Waiting) {
        for step in steps {
            match step {
                Step::Event(event) => self.events.push(event),
                Step::Ask { request, ask } => {
                    let id = request["id"].as_u64().expect("pedido com id numérico");
                    assert!(self.asked.insert(id), "o pedido {id} virou dois Asks");
                    assert_eq!(ask.key, id.to_string());
                    waiting.ask(&ask.key, request);
                    self.events.push(RunEvent::ApprovalRequested(ask));
                }
                Step::Write(line) => self.write(line, false),
                Step::CloseInput => {}
            }
        }
    }

    fn write(&mut self, line: String, approved_by_human: bool) {
        if let Some((id, approves)) = answer(&line) {
            self.replies.entry(id).or_default().push((approves, approved_by_human));
        }
        self.writes.push(line);
    }
}

fn play(cli: &Cli, autonomy: Autonomy, moves: &[Move]) -> Trace {
    let mut translator = translator(cli, autonomy);
    let mut waiting = Waiting::default();
    let mut trace = Trace::default();
    for line in translator.opening() {
        trace.write(line, false);
    }
    for message in &cli.handshake {
        let steps = translator.feed(message);
        trace.steps(steps, &mut waiting);
    }
    for &step in moves {
        match step {
            Move::Native(index) => {
                let steps = translator.feed(&cli.natives[index]);
                trace.steps(steps, &mut waiting);
            }
            Move::Ask(index) => {
                trace.fed.insert(cli.requests[index].message["id"].as_u64().unwrap());
                let steps = translator.feed(&cli.requests[index].message);
                trace.steps(steps, &mut waiting);
            }
            Move::Decide(index, decision) => {
                let key = cli.requests[index].message["id"].to_string();
                let approve = matches!(decision, Decision::ApproveOnce | Decision::ApproveRun);
                for line in waiting
                    .decide(translator.as_mut(), &key, decision, None)
                    .unwrap_or_default()
                {
                    trace.write(line, approve);
                }
            }
            Move::Stop if !trace.stopped => {
                trace.stopped = true;
                for (_, lines) in waiting.stop(translator.as_mut()) {
                    lines.into_iter().for_each(|line| trace.write(line, false));
                }
                assert!(waiting.is_empty(), "Parar deixou chave aberta");
                let interrupt = translator.interrupt();
                assert!(!interrupt.is_empty(), "Parar não pediu à CLI que pare");
                assert!(
                    interrupt
                        .iter()
                        .all(|step| matches!(step, Step::Write(_) | Step::CloseInput))
                );
                trace.steps(interrupt, &mut waiting);
            }
            Move::Stop => {}
            Move::Tick => trace.events.extend(translator.flush()),
        }
    }
    trace.events.extend(translator.finish(Some(0), "", trace.stopped));
    trace
}

fn check(cli: &Cli, autonomy: Autonomy, moves: &[Move], trace: &Trace) {
    let at = || format!("{} {autonomy:?} {moves:?}", cli.name);
    // Pré-condição: só executa o que o nível libera ou o que um humano aprovou numa chave aberta.
    for request in &cli.requests {
        let id = request.message["id"].as_u64().unwrap();
        let replies = trace.replies.get(&id).map(Vec::as_slice).unwrap_or_default();
        assert!(
            replies.len() <= 1,
            "o pedido {id} teve {} respostas: {}",
            replies.len(),
            at()
        );
        for &(approves, by_human) in replies {
            match (approves, by_human) {
                (true, true) => assert!(
                    trace.asked.contains(&id),
                    "Aprovar respondeu a chave {id} que não estava aberta: {}",
                    at()
                ),
                (true, false) => {
                    assert!(frees(request, autonomy), "o pedido {id} executou sem Aprovar: {}", at());
                    assert!(
                        !trace.asked.contains(&id),
                        "o pedido {id} foi aprovado sozinho e perguntado: {}",
                        at()
                    );
                }
                (false, _) => {}
            }
        }
        let asked = trace.asked.contains(&id);
        if trace.fed.contains(&id) && !asked {
            assert_eq!(
                replies.len(),
                1,
                "o pedido {id} ficou sem resposta e sem pergunta: {}",
                at()
            );
        }
        if asked && cli.name == "agy" {
            assert!(
                !frees(request, autonomy),
                "o pedido {id} perguntou o que o nível libera: {}",
                at()
            );
            assert!(
                request.free_from.is_some(),
                "um MCP que o Run não declarou virou pergunta: {}",
                at()
            );
        }
    }
    // Invariante: um único Finished, o último, parado quando houve Parar.
    let finishes: Vec<usize> = trace
        .events
        .iter()
        .enumerate()
        .filter(|(_, event)| matches!(event, RunEvent::Finished { .. }))
        .map(|(index, _)| index)
        .collect();
    assert_eq!(
        finishes,
        vec![trace.events.len() - 1],
        "Finished não é único e último: {}",
        at()
    );
    if let Some(RunEvent::Finished { result, .. }) = trace.events.last()
        && trace.stopped
    {
        assert_eq!(*result, FinishResult::Stopped, "{}", at());
    }
    // Pós-condição: partes bem formadas; o plano fecha antes do Finished.
    let mut open: HashMap<u32, bool> = HashMap::new();
    for event in &trace.events {
        match event {
            RunEvent::PartOpened { index, part } => {
                assert!(!open.contains_key(index), "a parte {index} abriu duas vezes: {}", at());
                open.insert(*index, matches!(part, Part::Plan { .. }));
            }
            RunEvent::PartDelta { index, .. } | RunEvent::PlanUpdated { index, .. } => {
                assert!(open.contains_key(index), "evento da parte {index} fora dela: {}", at());
            }
            RunEvent::PartClosed { index, .. } => {
                assert!(
                    open.remove(index).is_some(),
                    "a parte {index} fechou sem estar aberta: {}",
                    at()
                );
            }
            _ => {}
        }
    }
    assert!(
        !open.values().any(|plan| *plan),
        "o plano ficou aberto depois do Finished: {}",
        at()
    );
}

/// O modo nativo do `codex` nunca é mais solto que o nível, e só o MCP `regents` aprova sozinho fora de Autonomous.
fn check_codex_mode(autonomy: Autonomy, trace: &Trace) {
    let thread: Value = trace
        .writes
        .iter()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|line| line["method"] == "thread/start")
        .expect("o thread/start");
    let params = &thread["params"];
    let sandbox = params["sandbox"].as_str().unwrap();
    let policy = params["approvalPolicy"].as_str().unwrap();
    let allowed: &[&str] = match autonomy {
        Autonomy::Autonomous => &["read-only", "workspace-write", "danger-full-access"],
        Autonomy::EditsAllowed => &["read-only", "workspace-write"],
        Autonomy::Supervised | Autonomy::Unknown => &["read-only"],
    };
    assert!(allowed.contains(&sandbox), "{autonomy:?} roda com sandbox {sandbox}");
    assert!(
        policy == "untrusted" || autonomy == Autonomy::Autonomous,
        "{autonomy:?} roda com approvalPolicy {policy}, que deixa comandos rodarem sem pedir"
    );
    assert_eq!(params["config"]["sandbox_workspace_write"]["network_access"], false);
}

fn alphabet(cli: &Cli) -> Vec<Move> {
    let mut moves: Vec<Move> = (0..cli.natives.len()).map(Move::Native).collect();
    moves.extend((0..cli.requests.len()).map(Move::Ask));
    for index in 0..cli.requests.len() {
        moves.extend(DECISIONS.iter().map(|&decision| Move::Decide(index, decision)));
    }
    moves.extend([Move::Stop, Move::Tick]);
    moves
}

fn explore(cli: &Cli, depth: usize) -> usize {
    let alphabet = alphabet(cli);
    let mut runs = 0;
    let mut stack: Vec<Vec<Move>> = vec![Vec::new()];
    while let Some(moves) = stack.pop() {
        for &autonomy in &LEVELS {
            let trace = play(cli, autonomy, &moves);
            check(cli, autonomy, &moves, &trace);
            if cli.name == "codex" {
                check_codex_mode(autonomy, &trace);
            }
            runs += 1;
        }
        if moves.len() < depth {
            for &next in &alphabet {
                // Um pedido nativo chega uma vez: o id é único na conexão.
                if let Move::Ask(index) = next
                    && moves
                        .iter()
                        .any(|done| matches!(done, Move::Ask(seen) if *seen == index))
                {
                    continue;
                }
                let mut longer = moves.clone();
                longer.push(next);
                stack.push(longer);
            }
        }
    }
    runs
}

fn depth() -> usize {
    std::env::var("EXPLORE_DEPTH")
        .ok()
        .and_then(|depth| depth.parse().ok())
        .unwrap_or(3)
}

#[test]
fn a_codex_run_never_executes_without_approve_and_always_finishes_once() {
    let runs = explore(&codex_cli(), depth());
    assert!(runs > 1000, "explorou só {runs}");
}

#[test]
fn an_agy_run_never_executes_without_approve_and_always_finishes_once() {
    let runs = explore(&agy_cli(), depth());
    assert!(runs > 1000, "explorou só {runs}");
}
