use crate::adapter::{self, Adapter, Launch, Outcome, Parts, Step, cut_message};
use crate::approval;
use crate::attachments::{self, Image};
use regents_protocol::channel::{Autonomy, Decision};
use regents_protocol::run::{Part, PlanItem, PlanState, RunEvent, Tokens, ToolState};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use tokio::process::Command;

const NO_CONVERSATION: &str = "No conversation found";
pub(crate) const OUTPUT_LIMIT: usize = 64 * 1024;
pub(crate) const CUT_START: &str = "\n[… ";
pub(crate) const CUT_END: &str = " bytes cortados …]\n";

/// Acima dos 30 minutos que um `ApprovalRequest` do gateway pode esperar.
const MCP_TOOL_TIMEOUT_MS: &str = "1900000";

pub fn command(launch: &Launch) -> Command {
    let mut command = adapter::base("REGENTS_CLAUDE_BIN", "claude", launch);
    command
        .args(args(launch.model, launch.resume, launch.autonomy))
        .arg("--mcp-config")
        .arg(launch.mcp_config)
        .env("MCP_TOOL_TIMEOUT", MCP_TOOL_TIMEOUT_MS);
    // A leitura da pasta dos anexos vale só para o processo: precisa ir em todo início e em todo `--resume`.
    if let Some(delivery) = launch.delivery {
        command.arg("--add-dir").arg(&delivery.dir);
    }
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

#[derive(Default)]
pub struct Translator {
    input: String,
    images: Vec<Image>,
    parts: Parts,
    blocks: HashMap<u64, Block>,
    tools: HashMap<String, OpenTool>,
    seen: HashSet<String>,
    plan: Option<OpenPlan>,
    /// O uso por `message.id`: o `message_start` abre, o `message_delta` fecha; os eventos `assistant` trazem `output_tokens` velho.
    usage: HashMap<String, Tokens>,
    message: Option<String>,
    started: bool,
    outcome: Option<Outcome>,
}

impl Adapter for Translator {
    fn opening(&mut self) -> Vec<String> {
        let content = match self.images.is_empty() {
            true => json!(self.input),
            false => {
                let mut blocks = vec![json!({ "type": "text", "text": self.input })];
                blocks.extend(self.images.iter().flat_map(|image| {
                    [
                        json!({ "type": "text", "text": attachments::label(&image.path) }),
                        json!({ "type": "image", "source": { "type": "base64", "media_type": image.media_type, "data": image.data } }),
                    ]
                }));
                json!(blocks)
            }
        };
        vec![json!({ "type": "user", "message": { "role": "user", "content": content } }).to_string()]
    }

    fn reply(&mut self, request: &Value, decision: Decision, message: Option<&str>) -> Vec<String> {
        vec![approval::reply(request, decision, message)]
    }

    fn interrupt(&mut self) -> Vec<Step> {
        let line = json!({ "type": "control_request", "request_id": "regents-interrupt", "request": { "subtype": "interrupt" } });
        vec![Step::Write(line.to_string())]
    }

    fn has_pending(&self) -> bool {
        self.parts.has_pending()
    }

    fn flush(&mut self) -> Option<RunEvent> {
        self.parts.flush()
    }

    fn session_lost(&self, stderr: &str) -> bool {
        !self.started && stderr.contains(NO_CONVERSATION)
    }

    fn feed(&mut self, message: &Value) -> Vec<Step> {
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
            Some("stream_event") => {
                let id = message["api_message_id"].as_str();
                self.stream(&message["event"], id, &mut steps);
            }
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

    fn finish(&mut self, exit_code: Option<i32>, stderr: &str, stopped: bool) -> Vec<RunEvent> {
        let mut events: Vec<RunEvent> = self.flush().into_iter().collect();
        if let Some(plan) = self.plan.take() {
            events.push(RunEvent::PartClosed {
                index: plan.part,
                part: Part::Plan { items: plan.items },
            });
        }
        events.push(adapter::finished(
            self.outcome.take(),
            stopped,
            exit_code,
            stderr,
            "claude",
        ));
        events
    }
}

impl Translator {
    pub fn new(launch: &Launch) -> Self {
        Self {
            input: launch.input.to_owned(),
            images: launch
                .delivery
                .map_or_else(Vec::new, |delivery| delivery.images.clone()),
            ..Self::default()
        }
    }

    fn event(&mut self, steps: &mut Vec<Step>, event: RunEvent) {
        self.parts.event(steps, event);
    }

    fn open_part(&mut self) -> u32 {
        self.parts.open()
    }

    fn init(&mut self, message: &Value, steps: &mut Vec<Step>) {
        if std::mem::replace(&mut self.started, true) {
            return;
        }
        let native_session_id = message["session_id"].as_str().unwrap_or_default().to_owned();
        self.event(steps, RunEvent::Started { native_session_id });
    }

    /// `api_message_id`: the envelope's id of the message this event belongs to; a `message_delta` has no id of its own.
    fn stream(&mut self, event: &Value, api_message_id: Option<&str>, steps: &mut Vec<Step>) {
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
                self.parts.delta(steps, part, text);
            }
            Some("message_start") => {
                let id = event["message"]["id"].as_str().unwrap_or_default().to_owned();
                self.usage
                    .insert(id.clone(), tokens_of(&event["message"]["usage"], adapter::NO_TOKENS));
                self.message = Some(id);
            }
            Some("message_delta") => {
                let id = api_message_id.or(self.message.as_deref());
                let Some(tokens) = id.and_then(|id| self.usage.get_mut(id)) else {
                    return;
                };
                *tokens = tokens_of(&event["usage"], *tokens);
                let total = self.usage.values().fold(adapter::NO_TOKENS, |sum, tokens| Tokens {
                    input: sum.input + tokens.input,
                    cache_write: sum.cache_write + tokens.cache_write,
                    cache_read: sum.cache_read + tokens.cache_read,
                    output: sum.output + tokens.output,
                });
                self.event(steps, RunEvent::UsageUpdated { tokens: total });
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
    fn parse(message: &Value) -> Outcome {
        let count = |field: &str| message["usage"][field].as_u64().unwrap_or_default();
        // A CLI manda subtype "success" com is_error para erro de modelo e de apiKeyHelper.
        let success = message["subtype"] == "success" && message["is_error"] != true;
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
            error: cut_message(&error),
            tokens: Tokens {
                input: count("input_tokens"),
                cache_write: count("cache_creation_input_tokens"),
                cache_read: count("cache_read_input_tokens"),
                output: count("output_tokens"),
            },
        }
    }
}

/// Os campos nulos ou ausentes ficam como estavam em `base`.
fn tokens_of(usage: &Value, base: Tokens) -> Tokens {
    let field = |name: &str, old: u64| usage[name].as_u64().unwrap_or(old);
    Tokens {
        input: field("input_tokens", base.input),
        cache_write: field("cache_creation_input_tokens", base.cache_write),
        cache_read: field("cache_read_input_tokens", base.cache_read),
        output: field("output_tokens", base.output),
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
    format!("{}{CUT_START}{}{CUT_END}{}", &text[..head], tail - head, &text[tail..])
}

#[cfg(test)]
mod tests {
    use super::{Translator, command, cut_output};
    use crate::adapter::{Adapter, Launch};
    use crate::attachments::{Delivery, Image};
    use regents_protocol::channel::Autonomy;
    use serde_json::{Value, json};
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};

    fn delivery() -> Delivery {
        Delivery {
            dir: PathBuf::from("/tmp/regents-run-7-3"),
            images: vec![Image {
                media_type: "image/png".to_owned(),
                data: "iVBORw==".to_owned(),
                path: PathBuf::from("/tmp/regents-run-7-3/5-print.png"),
            }],
        }
    }

    fn launch<'a>(
        env: &'a HashMap<String, String>,
        servers: &'a serde_json::Map<String, Value>,
        resume: Option<&'a str>,
        delivery: Option<&'a Delivery>,
    ) -> Launch<'a> {
        Launch {
            cli: "claude",
            model: None,
            resume,
            autonomy: Autonomy::Supervised,
            root: Path::new("/w/proj"),
            input: "veja",
            env,
            mcp_config: Path::new("/nada"),
            mcp_servers: servers,
            home: Path::new("/nada"),
            delivery,
        }
    }

    #[test]
    fn the_attachments_folder_is_added_on_every_start_and_every_resume() {
        let (env, servers, delivery) = (HashMap::new(), serde_json::Map::new(), delivery());
        for resume in [None, Some("sessao-1")] {
            let command = command(&launch(&env, &servers, resume, Some(&delivery)));
            let args: Vec<_> = command.as_std().get_args().map(|arg| arg.to_str().unwrap()).collect();
            let at = args.iter().position(|arg| *arg == "--add-dir").expect("--add-dir");
            assert_eq!(args[at + 1], "/tmp/regents-run-7-3", "{resume:?}");
            assert_eq!(args.contains(&"--resume"), resume.is_some());
        }
        let without = command(&launch(&env, &servers, None, None));
        assert!(!without.as_std().get_args().any(|arg| arg == "--add-dir"));
    }

    #[test]
    fn an_image_goes_in_the_first_user_message_as_a_base64_block() {
        let (env, servers, delivery) = (HashMap::new(), serde_json::Map::new(), delivery());

        let lines = Translator::new(&launch(&env, &servers, None, Some(&delivery))).opening();

        let message: Value = serde_json::from_str(&lines[0]).unwrap();
        assert_eq!(
            message,
            json!({ "type": "user", "message": { "role": "user", "content": [
                { "type": "text", "text": "veja" },
                { "type": "text", "text": "Image: /tmp/regents-run-7-3/5-print.png" },
                { "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "iVBORw==" } },
            ] } })
        );
        let plain = Translator::new(&launch(&env, &servers, None, None)).opening();
        let plain: Value = serde_json::from_str(&plain[0]).unwrap();
        assert_eq!(plain["message"]["content"], "veja");
    }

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
