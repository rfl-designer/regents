//! O daemon como serviço da pessoa: `LaunchAgent` no macOS, `systemd --user` no Linux. Nunca como root, porque as CLIs
//! usam os logins e as chaves dela.

use crate::config::{Paths, Result};
use crate::pairing;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const LABEL: &str = "dev.regents.device";
const UNIT: &str = "regents-device.service";

/// Escreve o serviço e o (re)inicia, então rodar de novo aplica um binário ou uma lista de pastas nova.
pub fn install(paths: &Paths) -> Result<()> {
    refuse_root()?;
    let file = service_file()?;
    let program = std::env::current_exe()?;
    let env = service_env(paths);
    fs::create_dir_all(file.parent().ok_or("sem pasta para o serviço")?)?;
    if cfg!(target_os = "macos") {
        fs::write(&file, launch_agent(&program, &env)?)?;
        start_launch_agent(&file)?;
    } else {
        fs::write(&file, systemd_unit(&program, &env)?)?;
        run("systemctl", &["--user", "daemon-reload"])?;
        run("systemctl", &["--user", "enable", UNIT])?;
        run("systemctl", &["--user", "restart", UNIT])?;
    }
    println!("O daemon está em execução e inicia sozinho ({}).", file.display());
    Ok(())
}

/// O `unpair` vem antes: sem o token, ninguém mais revoga o `Device` a partir desta máquina.
pub async fn uninstall(paths: &Paths) -> Result<()> {
    if paths.token_value()?.is_some() {
        pairing::unpair(paths).await?;
    }
    let file = service_file()?;
    if file.exists() {
        // Um serviço já parado responde com erro, e o que importa é o arquivo sair.
        if cfg!(target_os = "macos") {
            let _ = quiet("launchctl", &["bootout", &format!("{}/{LABEL}", gui())]);
        } else {
            let _ = quiet("systemctl", &["--user", "disable", "--now", UNIT]);
        }
        fs::remove_file(&file)?;
    }
    fs::remove_file(std::env::current_exe()?)?;
    println!(
        "O `regents-device` saiu desta máquina. A lista de pastas continua em {}.",
        paths.home().display()
    );
    Ok(())
}

fn refuse_root() -> Result<()> {
    // SAFETY: `geteuid` não tem precondição.
    if unsafe { libc::geteuid() } == 0 {
        return Err("O `regents-device` não roda como root: use o seu usuário.".into());
    }
    Ok(())
}

fn service_file() -> Result<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").ok_or("defina HOME")?);
    Ok(if cfg!(target_os = "macos") {
        home.join(format!("Library/LaunchAgents/{LABEL}.plist"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map_or_else(|| home.join(".config"), PathBuf::from)
            .join("systemd/user")
            .join(UNIT)
    })
}

/// Um serviço não herda o shell da pessoa, e o `PATH` dela é onde estão o `claude`, o `codex` e o `agy`.
fn service_env(paths: &Paths) -> Vec<(&'static str, String)> {
    let mut env = vec![("REGENTS_DEVICE_HOME", paths.home().display().to_string())];
    env.extend(
        ["PATH", "SHELL", "XDG_STATE_HOME"]
            .into_iter()
            .filter_map(|name| Some((name, std::env::var(name).ok()?))),
    );
    env
}

fn launch_agent(program: &Path, env: &[(&str, String)]) -> Result<String> {
    let program = xml(program.to_str().ok_or("o caminho do programa não é UTF-8")?);
    let env: String = env
        .iter()
        .map(|(name, value)| format!("        <key>{name}</key><string>{}</string>\n", xml(value)))
        .collect();
    // `Background` freia a CPU e a rede do daemon e das CLIs; por isso `Interactive`.
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key><string>{LABEL}</string>
    <key>ProgramArguments</key>
    <array><string>{program}</string><string>run</string></array>
    <key>EnvironmentVariables</key>
    <dict>
{env}    </dict>
    <key>RunAtLoad</key><true/>
    <key>KeepAlive</key><true/>
    <key>ThrottleInterval</key><integer>5</integer>
    <key>ProcessType</key><string>Interactive</string>
</dict>
</plist>
"#
    ))
}

fn systemd_unit(program: &Path, env: &[(&str, String)]) -> Result<String> {
    let program = quoted(program.to_str().ok_or("o caminho do programa não é UTF-8")?);
    let env: String = env
        .iter()
        .map(|(name, value)| format!("Environment={}\n", quoted(&format!("{name}={value}"))))
        .collect();
    Ok(format!(
        "[Unit]
Description=Regents Device
# Uma queda longa de rede não pode fazer o systemd desistir.
StartLimitIntervalSec=0

[Service]
ExecStart={program} run
{env}Restart=always
RestartSec=5s

[Install]
WantedBy=default.target
"
    ))
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Um valor entre aspas de uma unit: o `%` inicia um especificador do systemd.
fn quoted(text: &str) -> String {
    format!(
        "\"{}\"",
        text.replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%")
    )
}

fn gui() -> String {
    // SAFETY: `getuid` não tem precondição.
    format!("gui/{}", unsafe { libc::getuid() })
}

fn start_launch_agent(file: &Path) -> Result<()> {
    let file = file.to_str().ok_or("o caminho do serviço não é UTF-8")?;
    let _ = quiet("launchctl", &["bootout", &format!("{}/{LABEL}", gui())]);
    // O `bootout` volta antes de o processo antigo sair, e até lá o `bootstrap` falha.
    for _ in 0..20 {
        if quiet("launchctl", &["bootstrap", &gui(), file])? {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    run("launchctl", &["bootstrap", &gui(), file])
}

fn quiet(program: &str, args: &[&str]) -> Result<bool> {
    Ok(Command::new(program).args(args).output()?.status.success())
}

fn run(program: &str, args: &[&str]) -> Result<()> {
    let status = Command::new(program).args(args).status()?;
    if !status.success() {
        return Err(format!("`{program} {}` falhou", args.join(" ")).into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_unit_quotes_what_systemd_would_expand() {
        let unit = systemd_unit(
            Path::new("/home/ana/meus programas/regents-device"),
            &[("PATH", "/opt/100%/\"x\"".to_owned())],
        )
        .unwrap();

        assert!(unit.contains("ExecStart=\"/home/ana/meus programas/regents-device\" run\n"));
        assert!(unit.contains("Environment=\"PATH=/opt/100%%/\\\"x\\\"\"\n"), "{unit}");
    }

    #[test]
    fn the_launch_agent_escapes_xml_and_never_runs_in_background() {
        let plist = launch_agent(
            Path::new("/Users/ana/bin/regents-device"),
            &[("PATH", "/a&b/<c>".to_owned())],
        )
        .unwrap();

        assert!(plist.contains("<key>PATH</key><string>/a&amp;b/&lt;c&gt;</string>"));
        assert!(plist.contains("<key>ProcessType</key><string>Interactive</string>"));
    }
}
