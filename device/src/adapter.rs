//! O que o supervisor (`runner.rs`) pede a cada CLI: as linhas de abertura, a tradução do fio nativo para
//! `RunEvent`, a resposta a uma decisão e o pedido de parada.

use crate::attachments::Delivery;
use crate::claude::cut_output;
use crate::{agy, claude, codex};
use regents_protocol::channel::{Autonomy, Decision};
use regents_protocol::run::{ApprovalAction, ApprovalAsk, FinishResult, RunEvent, Tokens};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use tokio::process::Command;

pub const MESSAGE_LIMIT: usize = 500;
pub const NO_TOKENS: Tokens = Tokens {
    input: 0,
    cache_write: 0,
    cache_read: 0,
    output: 0,
};

pub enum Step {
    Event(RunEvent),
    /// Um pedido nativo que só a decisão humana responde.
    Ask {
        request: Value,
        ask: ApprovalAsk,
    },
    /// Uma linha para o `stdin` da CLI: o handshake, o turno ou uma resposta automática.
    Write(String),
    CloseInput,
}

pub trait Adapter: Send {
    fn opening(&mut self) -> Vec<String>;
    fn feed(&mut self, message: &Value) -> Vec<Step>;
    fn reply(&mut self, request: &Value, decision: Decision, message: Option<&str>) -> Vec<String>;
    fn interrupt(&mut self) -> Vec<Step>;
    fn has_pending(&self) -> bool;
    fn flush(&mut self) -> Option<RunEvent>;
    /// A sessão nativa pedida não existe mais: o servidor recusa o `Run` com `session_lost`.
    fn session_lost(&self, stderr: &str) -> bool;
    fn finish(&mut self, exit_code: Option<i32>, stderr: &str, stopped: bool) -> Vec<RunEvent>;
}

/// O que um `Run` pede à CLI, sem o processo.
pub struct Launch<'a> {
    pub cli: &'a str,
    pub model: Option<&'a str>,
    pub resume: Option<&'a str>,
    pub autonomy: Autonomy,
    pub root: &'a Path,
    pub input: &'a str,
    pub env: &'a HashMap<String, String>,
    pub mcp_config: &'a Path,
    pub mcp_servers: &'a serde_json::Map<String, Value>,
    pub home: &'a Path,
    /// Os anexos do `Run`: a pasta que a CLI lê e as imagens da entrada. Sem pasta, a CLI roda sem eles.
    pub delivery: Option<&'a Delivery>,
}

pub fn launch(launch: &Launch) -> std::io::Result<(Command, Box<dyn Adapter>)> {
    Ok(match launch.cli {
        "claude" => (claude::command(launch), Box::new(claude::Translator::new(launch))),
        "codex" => (codex::command(launch)?, Box::new(codex::Translator::new(launch))),
        "agy" => (agy::command(launch)?, Box::new(agy::Translator::new(launch))),
        other => return Err(std::io::Error::other(format!("a CLI `{other}` não existe"))),
    })
}

/// O login é o do usuário, por link. Quando a CLI troca o link por um arquivo novo (refresh do token),
/// o arquivo volta ao usuário antes do próximo `Run`, para o token girado não deslogar a CLI dele.
pub fn link_login(home: &Path, user: &Path, name: &str) -> std::io::Result<()> {
    let ours = home.join(name);
    let theirs = user.join(name);
    let meta = std::fs::symlink_metadata(&ours).ok();
    if meta.as_ref().is_some_and(|meta| meta.file_type().is_symlink()) {
        return Ok(());
    }
    let modified = |meta: &std::fs::Metadata| meta.modified().ok();
    let newer = match (meta.as_ref().and_then(modified), std::fs::metadata(&theirs).ok()) {
        (Some(ours), Some(theirs)) => theirs.modified().ok().is_none_or(|theirs| ours > theirs),
        // Sem o arquivo do usuário (um logout), o token do daemon não volta para ele.
        _ => false,
    };
    if newer {
        std::fs::create_dir_all(user)?;
        std::fs::copy(&ours, &theirs)?;
    }
    if meta.is_some() {
        std::fs::remove_file(&ours)?;
    }
    std::os::unix::fs::symlink(&theirs, &ours)
}

/// O processo da CLI: ambiente só com o login e os segredos, grupo próprio para o kill, `stdio` em pipe.
pub fn base(binary_variable: &str, binary: &str, launch: &Launch) -> Command {
    let binary = std::env::var(binary_variable).unwrap_or_else(|_| binary.to_owned());
    let mut command = Command::new(binary);
    command
        .current_dir(launch.root)
        .env_clear()
        .envs(launch.env)
        .process_group(0)
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// Os números das partes e o texto que espera a janela de deltas.
#[derive(Default)]
pub struct Parts {
    next: u32,
    pending: Option<(u32, String)>,
}

impl Parts {
    pub fn open(&mut self) -> u32 {
        let index = self.next;
        self.next += 1;
        index
    }

    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn flush(&mut self) -> Option<RunEvent> {
        self.pending
            .take()
            .map(|(index, text)| RunEvent::PartDelta { index, text })
    }

    pub fn event(&mut self, steps: &mut Vec<Step>, event: RunEvent) {
        steps.extend(self.flush().map(Step::Event));
        steps.push(Step::Event(event));
    }

    pub fn delta(&mut self, steps: &mut Vec<Step>, part: u32, text: &str) {
        if let Some((_, buffered)) = self.pending.as_mut().filter(|pending| pending.0 == part) {
            buffered.push_str(text);
        } else {
            steps.extend(self.flush().map(Step::Event));
            self.pending = Some((part, text.to_owned()));
        }
    }
}

pub struct Outcome {
    pub success: bool,
    pub error: String,
    pub tokens: Tokens,
}

/// O último evento de um `Run`: parado ganha de qualquer resultado; sem resultado, falha com o fim do `stderr`.
pub fn finished(outcome: Option<Outcome>, stopped: bool, exit_code: Option<i32>, stderr: &str, cli: &str) -> RunEvent {
    let (result, error, tokens) = match outcome {
        outcome if stopped => (
            FinishResult::Stopped,
            None,
            outcome.map_or(NO_TOKENS, |outcome| outcome.tokens),
        ),
        Some(outcome) if outcome.success => (FinishResult::Completed, None, outcome.tokens),
        Some(outcome) => (FinishResult::Failed, Some(outcome.error), outcome.tokens),
        None => {
            let message = match last_chars(stderr.trim(), MESSAGE_LIMIT) {
                tail if tail.is_empty() => format!("o `{cli}` terminou sem resultado"),
                tail => tail,
            };
            (FinishResult::Failed, Some(message), NO_TOKENS)
        }
    };
    let tail = stderr.trim_end();
    RunEvent::Finished {
        result,
        exit_code,
        error,
        tokens,
        stderr: (!tail.is_empty()).then(|| tail.to_owned()),
    }
}

/// Tira as sequências de escape (cores, cursor) que uma CLI escreve no `stderr`.
pub fn strip_ansi(line: &str) -> String {
    let mut plain = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            plain.push(c);
            continue;
        }
        match chars.next() {
            Some('[') => {
                chars.find(|c| ('@'..='~').contains(c));
            }
            // It ends in BEL or in `ESC \`, as the links of a terminal (OSC 8) do.
            Some(']') => {
                while let Some(c) = chars.next() {
                    if c == '\u{7}' || (c == '\u{1b}' && chars.next() == Some('\\')) {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    plain
}

pub fn cut_message(text: &str) -> String {
    text.chars().take(MESSAGE_LIMIT).collect()
}

fn last_chars(text: &str, limit: usize) -> String {
    let skip = text.chars().count().saturating_sub(limit);
    text.chars().skip(skip).collect()
}

/// O caminho fica dentro da raiz, sem `..` que suba e sem symlink que saia: a parte que existe é resolvida.
pub fn inside(root: &Path, path: &str) -> bool {
    let path = root.join(path);
    let mut depth: Vec<std::path::Component> = Vec::new();
    for component in path.components() {
        match component {
            std::path::Component::ParentDir => {
                if depth.pop().is_none() {
                    return false;
                }
            }
            std::path::Component::CurDir => {}
            other => depth.push(other),
        }
    }
    resolved(&depth.iter().collect::<std::path::PathBuf>()).starts_with(resolved(root))
}

/// O caminho com o maior ancestral que existe trocado pelo caminho real dele.
fn resolved(path: &Path) -> std::path::PathBuf {
    path.ancestors()
        .find_map(|ancestor| {
            let real = ancestor.canonicalize().ok()?;
            Some(real.join(path.strip_prefix(ancestor).ok()?))
        })
        .unwrap_or_else(|| path.to_owned())
}

/// A ação de uma edição de vários arquivos: todos os caminhos no título e um diff por arquivo.
pub fn edit(paths: &[String], diffs: &[String], input: Value) -> ApprovalAction {
    let mut unique: Vec<&str> = Vec::new();
    for path in paths {
        if !unique.contains(&path.as_str()) {
            unique.push(path);
        }
    }
    ApprovalAction::Edit {
        path: unique.join(", "),
        diff: (!diffs.is_empty()).then(|| cut_output(&diffs.join("\n"))),
        input: diffs.is_empty().then_some(input),
    }
}

/// O diff unificado de `old` para `new`, com o caminho no cabeçalho.
pub fn unified(path: &str, old: &str, new: &str) -> String {
    similar::TextDiff::from_lines(old, new)
        .unified_diff()
        .context_radius(3)
        .header(path, path)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::{inside, strip_ansi};
    use std::path::Path;

    #[test]
    fn strip_ansi_removes_colors_and_cursor_moves_and_keeps_the_text() {
        assert_eq!(
            strip_ansi("\u{1b}[31mERROR\u{1b}[0m x \u{1b}[1;32mok\u{1b}[m \u{1b}]0;título\u{7}fim"),
            "ERROR x ok fim"
        );
        assert_eq!(
            strip_ansi("veja \u{1b}]8;;https://ex.com\u{1b}\\a doc\u{1b}]8;;\u{1b}\\ fim"),
            "veja a doc fim"
        );
        assert_eq!(strip_ansi("sem cor"), "sem cor");
    }

    #[test]
    fn a_path_is_inside_only_without_climbing_out() {
        let root = Path::new("/w/proj");
        assert!(inside(root, "a.txt"));
        assert!(inside(root, "/w/proj/src/a.rs"));
        assert!(inside(root, "src/../a.txt"));
        assert!(!inside(root, "../other/a.txt"));
        assert!(!inside(root, "/w/proj-2/a.txt"));
        assert!(!inside(root, "/etc/passwd"));
        assert!(!inside(root, "src/../../x"));
    }

    #[test]
    fn a_symlink_inside_the_root_that_points_out_is_outside() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), root.path().join("link")).unwrap();
        assert!(!inside(root.path(), "link/hosts"));
        assert!(inside(root.path(), "real/hosts"));
    }
}
