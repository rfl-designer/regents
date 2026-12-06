use crate::config::{Paths, Result};
use regents_protocol::channel::Platform;
use regents_protocol::pairing::{PairingStarted, StartPairing, TokenPoll, TokenStatus};
use reqwest::StatusCode;
use std::ffi::CStr;
use std::time::{Duration, Instant};

const LOST: &str = "Pareamento perdido. Rode `regents-device pair` de novo.";

pub async fn pair(paths: &Paths, url: &str) -> Result<()> {
    let mut config = paths.load()?;
    if paths.token_value()?.is_some() {
        let instance = config.instance_url.as_deref().unwrap_or("outra instância");
        return Err(format!("Este daemon já está pareado com {instance}. Rode `regents-device unpair` antes.").into());
    }
    let base = url.trim_end_matches('/');
    let client = reqwest::Client::new();

    let start = StartPairing {
        hostname: hostname()?,
        platform: platform()?,
        daemon_version: env!("CARGO_PKG_VERSION").to_owned(),
    };
    let started: PairingStarted = client
        .post(format!("{base}/api/device/pairings"))
        .json(&start)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    println!("Código: {}", started.user_code);
    println!("Abra {} e confira o código.", started.approval_url);

    let deadline = Instant::now() + Duration::from_secs(started.expires_in);
    let poll = TokenPoll {
        device_code: started.device_code,
    };
    while Instant::now() < deadline {
        tokio::time::sleep(Duration::from_secs(started.interval)).await;
        let response = client
            .post(format!("{base}/api/device/pairings/token"))
            .json(&poll)
            .send()
            .await?;
        if response.status() == StatusCode::NOT_FOUND {
            break;
        }
        match response.error_for_status()?.json().await? {
            TokenStatus::Pending => {}
            TokenStatus::Approved {
                token,
                approved_by,
                device,
            } => {
                config.instance_url = Some(base.to_owned());
                config.device = Some(device);
                paths.save(&config)?;
                paths.save_token(&token)?;
                println!("Aprovado por {approved_by}");
                return Ok(());
            }
            TokenStatus::Expired => break,
        }
    }
    Err(LOST.into())
}

pub async fn unpair(paths: &Paths) -> Result<()> {
    let mut config = paths.load()?;
    let Some(token) = paths.token_value()? else {
        return Err("Este daemon não está pareado.".into());
    };
    let instance = config.instance_url.clone().unwrap_or_default();

    let answer = reqwest::Client::new()
        .delete(format!("{instance}/api/device"))
        .bearer_auth(token)
        .send()
        .await;
    match answer {
        Ok(response) if matches!(response.status(), StatusCode::NO_CONTENT | StatusCode::UNAUTHORIZED) => {
            println!("`Device` revogado.");
        }
        Ok(response) => return Err(format!("{instance} recusou a revogação ({}).", response.status()).into()),
        Err(_) => println!(
            "Sem conexão com {instance}. O `Device` continua na lista do dono até a revogação em Meus `Device`s."
        ),
    }
    paths.delete_token()?;
    config.device = None;
    paths.save(&config)
}

fn platform() -> Result<Platform> {
    match std::env::consts::OS {
        "macos" => Ok(Platform::Macos),
        "linux" => Ok(Platform::Linux),
        _ => Err("plataforma não suportada".into()),
    }
}

fn hostname() -> Result<String> {
    let mut buffer = [0 as libc::c_char; 256];
    // SAFETY: o buffer tem 256 bytes e `gethostname` termina o texto com NUL dentro dele.
    if unsafe { libc::gethostname(buffer.as_mut_ptr(), buffer.len() - 1) } != 0 {
        return Err("não consegui ler o nome da máquina".into());
    }
    // SAFETY: o último byte do buffer fica em zero, então há um NUL.
    let name = unsafe { CStr::from_ptr(buffer.as_ptr()) };
    Ok(name.to_string_lossy().chars().take(80).collect())
}
