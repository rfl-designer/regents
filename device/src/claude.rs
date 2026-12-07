use crate::approval;
use regents_protocol::channel::Autonomy;
use regents_protocol::run::{ApprovalAsk, FinishResult, Part, PlanItem, PlanState, RunEvent, Tokens, ToolState};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Stdio;
use tokio::process::Command;

pub const NO_CONVERSATION: &str = "No conversation found";
pub(crate) const OUTPUT_LIMIT: usize = 64 * 1024;
const MESSAGE_LIMIT: usize = 500;
const NO_TOKENS: Tokens = Tokens {
    input: 0,
    cache_write: 0,
    cache_read: 0,
    output: 0,
};

/// Acima dos 30 minutos que um `ApprovalRequest` do gateway pode esperar.
const MCP_TOOL_TIMEOUT_MS: &str = "1900000";

pub fn command(
    model: Option<&str>,
    resume: Option<&str>,
    autonomy: Autonomy,
    root: &Path,
    env: &HashMap<String, String>,
    mcp_config: &Path,
) -> Command {
    let binary = std::env::var("REGENTS_CLAUDE_BIN").unwrap_or_else(|_| "claude".to_owned());
    let mut command = Command::new(binary);
    command
        .args(args(model, resume, autonomy))
        .arg("--mcp-config")
        .arg(mcp_config)
        .current_dir(root)
        .env_clear()
        .envs(env)
        .env("MCP_TOOL_TIMEOUT", MCP_TOOL_TIMEOUT_MS)
        .process_group(0)
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn args(model: Option<&str>, resume: Option<&str>, autonomy: Autonomy) -> Vec<String> {
    let mut args: Vec<String> = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--strict-mcp-config",
        // O gateway já aplica a política do `McpServer`.
        "--allowedTools",
        "mcp__regents",
        "--permission-mode",
        permission_mode(autonomy),
        "--permission-prompt-tool",
        "stdio",
        "--disallowedTools",
        "AskUserQuestion",
    ]
    .map(str::to_owned)
    .into();
    for (flag, value) in [("--model", model), ("--resume", resume)] {
        if let Some(value) = value {
            args.extend([flag.to_owned(), value.to_owned()]);
        }
    }
    args
}

fn permission_mode(autonomy: Autonomy) -> &'static str {
    match autonomy {
        Autonomy::EditsAllowed => "acceptEdits",
        Autonomy::Autonomous => "bypassPermissions",
        Autonomy::Supervised | Autonomy::Unknown => "default",
    }
}

pub fn user_message(input: &str) -> String {
    json!({ "type": "user", "message": { "role": "user", "content": input } }).to_string()
}

pub fn interrupt() -> String {
    json!({ "type": "control_request", "request_id": "regents-interrupt", "request": { "subtype": "interrupt" } })
        .to_string()
}

pub enum Step {
    Event(RunEvent),
    Ask { request: Value, ask: ApprovalAsk },
    CloseInput,
}

struct Block {
    part: u32,
    reasoning: bool,
    text: String,
}

struct OpenTool {
    part: u32,
    name: String,
    input: Value,
}

struct OpenPlan {
    part: u32,
    items: Vec<PlanItem>,
}

struct Outcome {
    success: bool,
    error: String,
    tokens: Tokens,
}

#[derive(Default)]
pub struct Translator {
    next_part: u32,
    blocks: HashMap<u64, Block>,
    tools: HashMap<String, OpenTool>,
    seen: HashSet<String>,
    plan: Option<OpenPlan>,
    pending: Option<(u32, String)>,
    started: bool,
    outcome: Option<Outcome>,
}

impl Translator {
    pub fn started(&self) -> bool {
        self.started
    }

    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn flush(&mut self) -> Option<RunEvent> {
        self.pending
            .take()
            .map(|(index, text)| RunEvent::PartDelta { index, text })
    }

    pub fn feed(&mut self, message: &Value) -> Vec<Step> {
        let mut steps = Vec::new();
        if message["type"] == "control_request" {
            if message["request"]["subtype"] == "can_use_tool" {
                let part = message["request"]["tool_use_id"]
                    .as_str()
                    .and_then(|id| self.tools.get(id))
                    .map(|tool| tool.part);
                steps.extend(self.flush().map(Step::Event));
                steps.push(Step::Ask {
                    request: message.clone(),
                    ask: approval::ask(message, part),
                });
            }
            return steps;
        }
        if !message["parent_tool_use_id"].is_null() {
            return steps;
        }
        match message["type"].as_str() {
            Some("system") if message["subtype"] == "init" => self.init(message, &mut steps),
            Some("stream_event") => self.stream(&message["event"], &mut steps),
            Some("assistant") => self.assistant(message, &mut steps),
            Some("user") => self.tool_results(message, &mut steps),
            Some("result") => {
                self.outcome = Some(Outcome::parse(message));
                steps.push(Step::CloseInput);
            }
            _ => {}
        }
        steps
    }

    pub fn finish(&mut self, exit_code: Option<i32>, stderr: &str, stopped: bool) -> Vec<RunEvent> {
        let mut events: Vec<RunEvent> = self.flush().into_iter().collect();
        if let Some(plan) = self.plan.take() {
            events.push(RunEvent::PartClosed {
                index: plan.part,
                part: Part::Plan { items: plan.items },
            });
        }
        let (result, error, tokens) = match self.outcome.take() {
            outcome if stopped => (
                FinishResult::Stopped,
                None,
                outcome.map_or(NO_TOKENS, |outcome| outcome.tokens),
            ),
            Some(outcome) if outcome.success => (FinishResult::Completed, None, outcome.tokens),
            Some(outcome) => (FinishResult::Failed, Some(outcome.error), outcome.tokens),
            None => {
                let message = match last_chars(stderr.trim(), MESSAGE_LIMIT) {
                    tail if tail.is_empty() => "o `claude` terminou sem resultado".to_owned(),
                    tail => tail,
                };
                (FinishResult::Failed, Some(message), NO_TOKENS)
            }
        };
        events.push(RunEvent::Finished {
            result,
            exit_code,
            error,
            tokens,
        });
        events
    }

    fn event(&mut self, steps: &mut Vec<Step>, event: RunEvent) {
        steps.extend(self.flush().map(Step::Event));
        steps.push(Step::Event(event));
    }

    fn open_part(&mut self) -> u32 {
        let index = self.next_part;
        self.next_part += 1;
        index
    }

    fn init(&mut self, message: &Value, steps: &mut Vec<Step>) {
        if std::mem::replace(&mut self.started, true) {
            return;
        }
        let native_session_id = message["session_id"].as_str().unwrap_or_default().to_owned();
        self.event(steps, RunEvent::Started { native_session_id });
    }

    fn stream(&mut self, event: &Value, steps: &mut Vec<Step>) {
        let block_index = event["index"].as_u64().unwrap_or_default();
        match event["type"].as_str() {
            Some("content_block_start") => {
                let reasoning = match event["content_block"]["type"].as_str() {
                    Some("text") => false,
                    Some("thinking") => true,
                    _ => return,
                };
                let part = self.open_part();
                let block = Block {
                    part,
                    reasoning,
                    text: String::new(),
                };
                let opened = block.part_with(String::new());
                self.blocks.insert(block_index, block);
                self.event(
                    steps,
                    RunEvent::PartOpened {
                        index: part,
                        part: opened,
                    },
                );
            }
            Some("content_block_delta") => {
                let delta = &event["delta"];
                let Some(text) = delta["text"]
                    .as_str()
                    .or_else(|| delta["thinking"].as_str())
                    .filter(|text| !text.is_empty())
                else {
                    return;
                };
                let Some(block) = self.blocks.get_mut(&block_index) else {
                    return;
                };
                block.text.push_str(text);
                let part = block.part;
                if let Some((_, buffered)) = self.pending.as_mut().filter(|pending| pending.0 == part) {
                    buffered.push_str(text);
                } else {
                    steps.extend(self.flush().map(Step::Event));
                    self.pending = Some((part, text.to_owned()));
                }
            }
            Some("content_block_stop") => {
                if let Some(block) = self.blocks.remove(&block_index) {
                    let closed = block.part_with(block.text.clone());
                    self.event(
                        steps,
                        RunEvent::PartClosed {
                            index: block.part,
                            part: closed,
                        },
                    );
                }
            }
            _ => {}
        }
    }

    fn assistant(&mut self, message: &Value, steps: &mut Vec<Step>) {
        for block in content(message) {
            let Some(id) = block["id"].as_str().filter(|_| block["type"] == "tool_use") else {
                continue;
            };
            if !self.seen.insert(id.to_owned()) {
                continue;
            }
            let name = block["name"].as_str().unwrap_or_default();
            if name == "TodoWrite" {
                self.todo(&block["input"]["todos"], steps);
                continue;
            }
            let part = self.open_part();
            let input = block["input"].clone();
            self.tools.insert(
                id.to_owned(),
                OpenTool {
                    part,
                    name: name.to_owned(),
                    input: input.clone(),
                },
            );
            let opened = Part::Tool {
                name: name.to_owned(),
                input,
                state: ToolState::Running,
                output: None,
            };
            self.event(
                steps,
                RunEvent::PartOpened {
                    index: part,
                    part: opened,
                },
            );
        }
    }

    fn todo(&mut self, todos: &Value, steps: &mut Vec<Step>) {
        let items = plan_items(todos);
        if let Some(plan) = self.plan.as_mut() {
            plan.items.clone_from(&items);
            let index = plan.part;
            self.event(steps, RunEvent::PlanUpdated { index, items });
        } else {
            let part = self.open_part();
            self.plan = Some(OpenPlan {
                part,
                items: items.clone(),
            });
            self.event(
                steps,
                RunEvent::PartOpened {
                    index: part,
                    part: Part::Plan { items },
                },
            );
        }
    }

    fn tool_results(&mut self, message: &Value, steps: &mut Vec<Step>) {
        for block in content(message) {
            if block["type"] != "tool_result" {
                continue;
            }
            let Some(tool) = block["tool_use_id"].as_str().and_then(|id| self.tools.remove(id)) else {
                continue;
            };
            let state = if block["is_error"] == true {
                ToolState::Failed
            } else {
                ToolState::Completed
            };
            let closed = Part::Tool {
                name: tool.name,
                input: tool.input,
                state,
                output: Some(cut_output(&result_text(&block["content"]))),
            };
            self.event(
                steps,
                RunEvent::PartClosed {
                    index: tool.part,
                    part: closed,
                },
            );
        }
    }
}

impl Block {
    fn part_with(&self, text: String) -> Part {
        if self.reasoning {
            Part::Reasoning { text }
        } else {
            Part::Text { text }
        }
    }
}

impl Outcome {
    fn parse(message: &Value) -> Self {
        let count = |field: &str| message["usage"][field].as_u64().unwrap_or_default();
        let success = message["subtype"] == "success";
        let errors: Vec<&str> = message["errors"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let error = match (errors.join("; "), message["result"].as_str()) {
            (joined, _) if !joined.is_empty() => joined,
            (_, Some(result)) if !result.is_empty() => result.to_owned(),
            _ => message["subtype"].as_str().unwrap_or("error").to_owned(),
        };
        Self {
            success,
            error: error.chars().take(MESSAGE_LIMIT).collect(),
            tokens: Tokens {
                input: count("input_tokens"),
                cache_write: count("cache_creation_input_tokens"),
                cache_read: count("cache_read_input_tokens"),
                output: count("output_tokens"),
            },
        }
    }
}

fn content(message: &Value) -> impl Iterator<Item = &Value> {
    message["message"]["content"].as_array().into_iter().flatten()
}

fn plan_items(todos: &Value) -> Vec<PlanItem> {
    todos
        .as_array()
        .into_iter()
        .flatten()
        .map(|todo| PlanItem {
            text: todo["content"].as_str().unwrap_or_default().to_owned(),
            state: match todo["status"].as_str() {
                Some("in_progress") => PlanState::InProgress,
                Some("completed") => PlanState::Completed,
                _ => PlanState::Pending,
            },
        })
        .collect()
}

fn result_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|block| block["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

pub(crate) fn cut_output(text: &str) -> String {
    if text.len() <= OUTPUT_LIMIT {
        return text.to_owned();
    }
    let head = text.floor_char_boundary(OUTPUT_LIMIT / 2);
    let tail = text.ceil_char_boundary(text.len() - OUTPUT_LIMIT / 2);
    format!(
        "{}\n[… {} bytes cortados …]\n{}",
        &text[..head],
        tail - head,
        &text[tail..]
    )
}

fn last_chars(text: &str, limit: usize) -> String {
    let skip = text.chars().count().saturating_sub(limit);
    text.chars().skip(skip).collect()
}

#[cfg(test)]
mod tests {
    use super::cut_output;

    #[test]
    fn output_at_the_limit_is_kept_and_one_byte_more_is_cut() {
        let at_limit = "a".repeat(64 * 1024);
        assert_eq!(cut_output(&at_limit), at_limit);
        assert!(cut_output(&format!("{at_limit}a")).contains("[… 1 bytes cortados …]"));
    }

    #[test]
    fn the_cut_never_splits_a_character() {
        let text = "ç".repeat(40_000);
        let cut = cut_output(&text);
        assert!(cut.starts_with('ç') && cut.ends_with('ç'));
    }
}
