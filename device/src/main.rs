mod approval;
mod claude;
mod config;
mod connection;
mod environment;
mod inventory;
mod logging;
mod pairing;
mod power;
mod runner;
mod status;

use config::{Paths, Result};
use regents_protocol::PROTOCOL_VERSION;
use std::process::ExitCode;

const USAGE: &str = "\
Uso: regents-device <comando>

Comandos:
  pair <url>           Pareia este computador com uma instância do Regents
  run                  Conecta à instância e executa os Runs
  unpair               Revoga o Device e apaga o token local
  status               Mostra o estado do pareamento e da conexão
  roots add <pasta>    Libera uma pasta para os Agents
  roots remove <pasta> Remove uma pasta liberada
  roots list           Lista as pastas liberadas
  --version            Mostra a versão do daemon e a do protocolo
";

const RESTART: &str = "Reinicie `regents-device run` para o servidor ver a lista nova.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();

    if args == ["run"] {
        return run_daemon();
    }

    let outcome = match args[..] {
        ["--version"] => {
            println!(
                "regents-device {} (protocolo {PROTOCOL_VERSION})",
                env!("CARGO_PKG_VERSION")
            );
            Ok(())
        }
        ["pair", url] => run_async(|paths| async move { pairing::pair(&paths, url).await }),
        ["unpair"] => run_async(|paths| async move { pairing::unpair(&paths).await }),
        ["status"] => Paths::from_env().and_then(|paths| status::status(&paths)),
        ["roots", "add", folder] => Paths::from_env().and_then(|paths| roots_add(&paths, folder)),
        ["roots", "remove", folder] => Paths::from_env().and_then(|paths| roots_remove(&paths, folder)),
        ["roots", "list"] => Paths::from_env().and_then(|paths| roots_list(&paths)),
        _ => {
            eprint!("{USAGE}");
            return ExitCode::from(2);
        }
    };

    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run_daemon() -> ExitCode {
    let paths = match Paths::from_env() {
        Ok(paths) => paths,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    let _log_guard = logging::init();
    match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime.block_on(connection::run(&paths)),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run_async<F, Fut>(command: F) -> Result<()>
where
    F: FnOnce(Paths) -> Fut,
    Fut: Future<Output = Result<()>>,
{
    let paths = Paths::from_env()?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(command(paths))
}

fn roots_add(paths: &Paths, folder: &str) -> Result<()> {
    match paths.add_root(folder)? {
        Some(root) => println!("Pasta liberada: {}\n{RESTART}", root.display()),
        None => println!("Esta pasta já está liberada."),
    }
    Ok(())
}

fn roots_remove(paths: &Paths, folder: &str) -> Result<()> {
    paths.remove_root(folder)?;
    println!("Pasta removida.\n{RESTART}");
    Ok(())
}

fn roots_list(paths: &Paths) -> Result<()> {
    let roots = paths.load()?.roots;
    if roots.is_empty() {
        println!("Nenhuma pasta liberada.");
    }
    roots.iter().for_each(|root| println!("{root}"));
    Ok(())
}
