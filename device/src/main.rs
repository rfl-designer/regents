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

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--version"] => {
            println!(
                "regents-device {} (protocolo {PROTOCOL_VERSION})",
                env!("CARGO_PKG_VERSION")
            );
            ExitCode::SUCCESS
        }
        _ => {
            eprint!("{USAGE}");
            ExitCode::from(2)
        }
    }
}
