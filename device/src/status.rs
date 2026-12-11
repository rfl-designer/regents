use crate::config::{Paths, Result};
use serde::Deserialize;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Deserialize)]
struct State {
    pid: i32,
    instance_url: String,
    connected: bool,
    #[serde(default)]
    runs: Vec<LiveRun>,
}

#[derive(Deserialize)]
struct LiveRun {
    id: i64,
    root: String,
    since: u64,
}

pub fn status(paths: &Paths) -> Result<()> {
    let config = paths.load()?;
    let state = running_state(paths);
    let instance = config
        .instance_url
        .as_deref()
        .or(state.as_ref().map(|state| state.instance_url.as_str()))
        .unwrap_or("nenhuma");
    println!("Instância: {instance}");
    match config.device {
        Some(device) => println!("Device: {} (#{})", device.name, device.id),
        None => println!("Device: não pareado"),
    }
    match state {
        Some(state) => {
            println!(
                "Conexão: {}",
                if state.connected { "conectado" } else { "desconectado" }
            );
            if state.runs.is_empty() {
                println!("Runs: nenhum");
            }
            for run in &state.runs {
                println!("Run #{} em {}, há {}", run.id, run.root, elapsed(run.since));
            }
        }
        None => println!("O daemon não está em execução. Rode `regents-device service`."),
    }
    Ok(())
}

fn elapsed(since: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    match now.saturating_sub(since) {
        seconds if seconds < 60 => format!("{seconds} s"),
        seconds if seconds < 3600 => format!("{} min", seconds / 60),
        seconds => format!("{} h", seconds / 3600),
    }
}

fn running_state(paths: &Paths) -> Option<State> {
    let state: State = serde_json::from_slice(&std::fs::read(paths.state()).ok()?).ok()?;
    // SAFETY: o sinal 0 só confere se o processo existe.
    (unsafe { libc::kill(state.pid, 0) } == 0).then_some(state)
}
