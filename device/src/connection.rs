use crate::attachments;
use crate::config::{Paths, Result};
use crate::inventory;
use crate::runner::{Runner, StartRun};
use futures_util::{SinkExt, StreamExt};
use regents_protocol::channel::{DaemonMessage, Hello, Platform, ServerMessage};
use regents_protocol::{PROTOCOL_VERSION, Version};
use std::process::ExitCode;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};

const LONGEST_WAIT: Duration = Duration::from_secs(30);

enum Outcome {
    Revoked,
    Incompatible(Version),
    Dropped { welcomed: bool },
}

struct Backoff(Duration);

impl Backoff {
    fn new() -> Self {
        Self(Duration::from_secs(1))
    }

    fn next(&mut self) -> Duration {
        let wait = self.0;
        self.0 = (self.0 * 2).min(LONGEST_WAIT);
        wait
    }
}

/// SIGTERM (launchd, systemd, `kill`) e SIGINT matam os grupos das CLIs e deixam o estado como o de um daemon parado.
async fn stop_on_signal(runner: Runner) {
    use tokio::signal::unix::{SignalKind, signal};
    let (Ok(mut term), Ok(mut interrupt)) = (signal(SignalKind::terminate()), signal(SignalKind::interrupt())) else {
        return tracing::warn!("não ouço os sinais de parada");
    };
    tokio::select! {
        _ = term.recv() => {}
        _ = interrupt.recv() => {}
    }
    tracing::info!("sinal de parada: encerro os Runs");
    runner.shutdown();
    std::process::exit(0);
}

pub async fn run(paths: &Paths) -> ExitCode {
    let token = match paths.token_value() {
        Ok(Some(token)) => token,
        Ok(None) => return fail("Pareie antes com `regents-device pair <url>`.", 1),
        Err(error) => return fail(&error.to_string(), 1),
    };
    attachments::sweep();
    let (runner, mut outgoing) = Runner::new(paths.clone());
    tokio::spawn(stop_on_signal(runner.clone()));
    let mut backoff = Backoff::new();
    loop {
        let outcome = match session(paths, &token, &runner, &mut outgoing).await {
            Ok(outcome) => outcome,
            Err(error) => match error.downcast_ref::<WsError>() {
                Some(WsError::Http(response)) if response.status() == 401 => Outcome::Revoked,
                _ => {
                    tracing::warn!("conexão falhou: {error}");
                    Outcome::Dropped { welcomed: false }
                }
            },
        };
        match outcome {
            Outcome::Revoked => {
                runner.shutdown();
                let _ = paths.delete_token();
                return fail("`Device` revogado.", 1);
            }
            Outcome::Incompatible(expected) => {
                return fail(
                    &format!(
                        "Daemon desatualizado: o servidor espera o protocolo {expected}. Atualize o `regents-device`."
                    ),
                    2,
                );
            }
            Outcome::Dropped { welcomed } => {
                if welcomed {
                    backoff = Backoff::new();
                }
                runner.set_connected(false);
                let wait = backoff.next();
                tracing::info!("reconecto em {} s", wait.as_secs());
                tokio::time::sleep(wait).await;
            }
        }
    }
}

fn fail(message: &str, code: u8) -> ExitCode {
    eprintln!("{message}");
    ExitCode::from(code)
}

async fn session(
    paths: &Paths,
    token: &str,
    runner: &Runner,
    outgoing: &mut UnboundedReceiver<DaemonMessage>,
) -> Result<Outcome> {
    let config = paths.load()?;
    let instance = config
        .instance_url
        .clone()
        .ok_or("o config.json não tem `instance_url`")?;
    let mut request = channel_url(&instance).into_client_request()?;
    request
        .headers_mut()
        .insert("Authorization", format!("Bearer {token}").parse()?);
    tracing::info!("conectando a {instance}");
    let (socket, _) = tokio_tungstenite::connect_async(request).await?;
    let (mut tx, mut rx) = socket.split();

    let hello = Hello {
        protocol: PROTOCOL_VERSION,
        daemon_version: env!("CARGO_PKG_VERSION").to_owned(),
        platform: if cfg!(target_os = "macos") {
            Platform::Macos
        } else {
            Platform::Linux
        },
        roots: live_roots(&config.roots),
        inventory: inventory::collect(paths).await,
        runs: runner.hello_runs(),
        approvals: runner.pending_approvals(),
    };
    send(&mut tx, &DaemonMessage::Hello(hello)).await?;

    let mut welcomed = false;
    loop {
        let frame = tokio::select! {
            frame = rx.next() => match frame {
                Some(frame) => frame?,
                None => break,
            },
            Some(message) = outgoing.recv(), if welcomed => {
                send(&mut tx, &message).await?;
                continue;
            }
        };
        let Message::Text(text) = frame else { continue };
        let message = match serde_json::from_str::<ServerMessage>(&text) {
            Ok(message) => message,
            Err(error) => {
                tracing::warn!("mensagem ilegível do servidor: {error}");
                continue;
            }
        };
        match message {
            ServerMessage::Welcome { device, runs } => {
                tracing::info!("conectado como `{}` (#{})", device.name, device.id);
                let mut config = paths.load()?;
                config.device = Some(device);
                paths.save(&config)?;
                runner.set_connected(true);
                for message in runner.resume(outgoing, &runs) {
                    send(&mut tx, &message).await?;
                }
                welcomed = true;
            }
            ServerMessage::Ack { run_id, sequence } => runner.ack(run_id, sequence),
            ServerMessage::RunStop { run_id } => runner.stop(run_id),
            ServerMessage::WorktreeRemove { task_id, generation } => runner.remove_worktrees(task_id, generation),
            ServerMessage::ApprovalDecided {
                run_id,
                key,
                decision,
                message,
            } => runner.decide(run_id, key, decision, message),
            ServerMessage::Ping => send(&mut tx, &DaemonMessage::Pong).await?,
            ServerMessage::InventoryRefresh => {
                let inventory = inventory::collect(paths).await;
                send(&mut tx, &DaemonMessage::Inventory { inventory }).await?;
            }
            ServerMessage::Incompatible { expected } => return Ok(Outcome::Incompatible(expected)),
            ServerMessage::Revoked => return Ok(Outcome::Revoked),
            ServerMessage::RunStart {
                run_id,
                cli,
                model,
                root,
                native_session_id,
                input,
                autonomy,
                device_mcp,
                env,
                attachments,
                task_id,
                session_root,
            } => runner.start(StartRun {
                run_id,
                cli,
                model,
                root,
                native_session_id,
                input,
                autonomy,
                device_mcp,
                env,
                attachments,
                task_id,
                session_root,
            }),
            ServerMessage::AttachmentChunk {
                run_id,
                attachment_id,
                index,
                last,
                data,
            } => runner.attachment_chunk(run_id, attachment_id, index, last, data),
            ServerMessage::AttachmentFailed { run_id, attachment_id } => {
                runner.attachment_failed(run_id, attachment_id)
            }
            ServerMessage::AttachmentStored {
                run_id,
                upload_id,
                attachment_id,
            } => runner.attachment_stored(run_id, upload_id, attachment_id),
            ServerMessage::UploadFailed {
                run_id,
                upload_id,
                reason,
            } => runner.upload_failed(run_id, upload_id, reason),
            ServerMessage::McpResponse {
                run_id,
                request_id,
                result,
            } => runner.mcp_response(run_id, request_id, result),
            other => tracing::info!("mensagem ainda sem tratamento: {other:?}"),
        }
    }
    Ok(Outcome::Dropped { welcomed })
}

async fn send<S>(tx: &mut S, message: &DaemonMessage) -> Result<()>
where
    S: futures_util::Sink<Message, Error = WsError> + Unpin,
{
    tx.send(Message::text(serde_json::to_string(message)?)).await?;
    Ok(())
}

fn channel_url(instance: &str) -> String {
    let base = instance.trim_end_matches('/');
    let base = match base.split_once("://") {
        Some(("https", rest)) => format!("wss://{rest}"),
        Some(("http", rest)) => format!("ws://{rest}"),
        _ => base.to_owned(),
    };
    format!("{base}/api/device/channel")
}

fn live_roots(roots: &[String]) -> Vec<String> {
    roots
        .iter()
        .filter_map(|root| {
            let real = std::fs::canonicalize(root)
                .ok()
                .filter(|path| path.is_dir())
                .and_then(|path| path.to_str().map(str::to_owned));
            if real.is_none() {
                tracing::warn!("a pasta `{root}` sumiu e fica fora da lista");
            }
            real
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Backoff, channel_url};
    use std::time::Duration;

    #[test]
    fn backoff_doubles_up_to_30_seconds() {
        let mut backoff = Backoff::new();
        let waits: Vec<u64> = (0..8).map(|_| backoff.next().as_secs()).collect();
        assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30, 30]);
        backoff = Backoff::new();
        assert_eq!(backoff.next(), Duration::from_secs(1));
    }

    #[test]
    fn channel_url_swaps_the_scheme() {
        assert_eq!(channel_url("http://a:1"), "ws://a:1/api/device/channel");
        assert_eq!(channel_url("https://a.com/"), "wss://a.com/api/device/channel");
    }
}
