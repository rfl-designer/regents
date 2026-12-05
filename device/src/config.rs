use regents_protocol::channel::DeviceRef;
use serde::{Deserialize, Serialize};
use std::error::Error;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Clone)]
pub struct Paths {
    home: PathBuf,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub instance_url: Option<String>,
    pub device: Option<DeviceRef>,
    pub roots: Vec<String>,
}

impl Paths {
    pub fn from_env() -> Result<Self> {
        let var = |name| {
            std::env::var_os(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        let home = match (var("REGENTS_DEVICE_HOME"), var("XDG_CONFIG_HOME"), var("HOME")) {
            (Some(home), _, _) => home,
            (None, Some(xdg), _) => xdg.join("regents-device"),
            (None, None, Some(user_home)) => user_home.join(".config/regents-device"),
            (None, None, None) => return Err("não achei a pasta de configuração: defina HOME".into()),
        };
        Ok(Self { home })
    }

    pub fn state(&self) -> PathBuf {
        self.home.join("state.json")
    }

    fn config(&self) -> PathBuf {
        self.home.join("config.json")
    }

    fn token(&self) -> PathBuf {
        self.home.join("token")
    }

    fn ensure_home(&self) -> Result<()> {
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&self.home)?;
        fs::set_permissions(&self.home, fs::Permissions::from_mode(0o700))?;
        Ok(())
    }

    pub fn load(&self) -> Result<Config> {
        match fs::read(self.config()) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(error) => Err(error.into()),
        }
    }

    pub fn save(&self, config: &Config) -> Result<()> {
        self.ensure_home()?;
        fs::write(self.config(), serde_json::to_vec_pretty(config)?)?;
        Ok(())
    }

    pub fn token_value(&self) -> Result<Option<String>> {
        match fs::read_to_string(self.token()) {
            Ok(token) => Ok(Some(token.trim().to_owned())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub fn save_token(&self, token: &str) -> Result<()> {
        self.ensure_home()?;
        let path = self.token();
        let _ = fs::remove_file(&path);
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?
            .write_all(token.as_bytes())?;
        Ok(())
    }

    pub fn delete_token(&self) -> Result<()> {
        match fs::remove_file(self.token()) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }

    pub fn add_root(&self, raw: &str) -> Result<Option<PathBuf>> {
        let root = fs::canonicalize(raw)
            .ok()
            .filter(|path| path.is_dir())
            .ok_or_else(|| format!("`{raw}` não é uma pasta que existe"))?;
        let text = root.to_str().ok_or("o caminho da pasta não é UTF-8")?.to_owned();
        let mut config = self.load()?;
        if config.roots.contains(&text) {
            return Ok(None);
        }
        config.roots.push(text);
        self.save(&config)?;
        Ok(Some(root))
    }

    pub fn remove_root(&self, raw: &str) -> Result<()> {
        let key = fs::canonicalize(raw)
            .ok()
            .and_then(|path| path.to_str().map(str::to_owned))
            .unwrap_or_else(|| raw.to_owned());
        let mut config = self.load()?;
        let before = config.roots.len();
        config.roots.retain(|root| *root != key);
        if config.roots.len() == before {
            return Err(format!("`{raw}` não está na lista de pastas liberadas").into());
        }
        self.save(&config)
    }
}
