//! O servidor MCP `regents` de um `Run`. O `claude` inicia `regents-device mcp --run <id>`, que só liga o
//! `stdio` ao socket do daemon. O daemon responde ao protocolo e repassa as ferramentas pelo canal `wss`,
//! então nenhuma credencial chega ao processo da CLI.

use crate::config::{Paths, Result};
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;
use tokio::sync::mpsc::unbounded_channel;
use tokio::task::{JoinHandle, JoinSet};

/// A ponte: copia o `stdio` para o socket e de volta.
pub fn bridge(paths: &Paths, run_id: i64) -> Result<()> {
    let mut from_daemon = UnixStream::connect(paths.socket(run_id))?;
    let mut to_daemon = from_daemon.try_clone()?;
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin().lock(), &mut to_daemon);
        let _ = to_daemon.shutdown(std::net::Shutdown::Write);
    });
    std::io::copy(&mut from_daemon, &mut std::io::stdout())?;
    Ok(())
}

/// Atende as pontes de um `Run` até a tarefa ser abortada. `forward` leva `tools/list` e `tools/call`
/// ao servidor Regents e devolve o `result`.
pub fn serve<F, Fut>(listener: UnixListener, forward: F) -> JoinHandle<()>
where
    F: Fn(String, Value) -> Fut + Clone + Send + 'static,
    Fut: Future<Output = Value> + Send + 'static,
{
    tokio::spawn(async move {
        // O `JoinSet` aborta as conexões quando o `Run` acaba.
        let mut connections = JoinSet::new();
        while let Ok((stream, _)) = listener.accept().await {
            let forward = forward.clone();
            connections.spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut lines = BufReader::new(read).lines();
                let (replies, mut queued) = unbounded_channel::<Value>();
                let mut calls = JoinSet::new();
                loop {
                    tokio::select! {
                        line = lines.next_line() => {
                            let Ok(Some(line)) = line else { break };
                            let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
                            let (forward, replies) = (forward.clone(), replies.clone());
                            calls.spawn(async move {
                                if let Some(reply) = answer(message, forward).await {
                                    let _ = replies.send(reply);
                                }
                            });
                        }
                        Some(reply) = queued.recv() => {
                            if write.write_all(format!("{reply}\n").as_bytes()).await.is_err() {
                                break;
                            }
                        }
                    }
                }
            });
        }
    })
}

/// `None` para uma notificação, que não tem resposta.
async fn answer<F, Fut>(message: Value, forward: F) -> Option<Value>
where
    F: Fn(String, Value) -> Fut,
    Fut: Future<Output = Value>,
{
    let id = message.get("id")?.clone();
    let method = message["method"].as_str()?;
    let result = match method {
        "initialize" => json!({
            "protocolVersion": message["params"]["protocolVersion"],
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "regents", "version": env!("CARGO_PKG_VERSION") },
        }),
        "ping" => json!({}),
        "tools/list" | "tools/call" => forward(method.to_owned(), message["params"].clone()).await,
        _ => {
            let error = json!({ "code": -32601, "message": "method not found" });
            return Some(json!({ "jsonrpc": "2.0", "id": id, "error": error }));
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}
