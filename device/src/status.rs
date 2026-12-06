use crate::config::{Paths, Result};
use serde::Deserialize;

#[derive(Deserialize)]
struct State {
    pid: i32,
    instance_url: String,
    connected: bool,
    #[serde(default)]
    runs: Vec<i64>,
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
            let runs: Vec<String> = state.runs.iter().map(|id| format!("#{id}")).collect();
            println!(
                "Runs: {}",
                if runs.is_empty() {
                    "nenhum".to_owned()
                } else {
                    runs.join(", ")
                }
            );
        }
        None => println!("O `regents-device run` não está em execução."),
    }
    Ok(())
}

fn running_state(paths: &Paths) -> Option<State> {
    let state: State = serde_json::from_slice(&std::fs::read(paths.state()).ok()?).ok()?;
    // SAFETY: o sinal 0 só confere se o processo existe.
    (unsafe { libc::kill(state.pid, 0) } == 0).then_some(state)
}
