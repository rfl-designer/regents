use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Sentry {
    #[env("SENTRY_DSN")]
    pub dsn: Option<String>,
}

impl Sentry {
    pub fn dsn(&self) -> Option<&str> {
        self.dsn.as_deref().filter(|dsn| !dsn.trim().is_empty())
    }
}

#[derive(Debug, Clone, Section)]
pub struct Instance {
    /// The name of the machine that runs this instance, as the installer recorded it.
    #[env("REGENTS_HOST")]
    pub host: Option<String>,
}

impl Instance {
    /// Cut as a pairing request cuts the name of its `Device`.
    pub fn host(&self) -> Option<String> {
        let host: String = self.host.as_deref()?.trim().chars().take(80).collect();

        Some(host).filter(|host| !host.is_empty())
    }
}

#[derive(Debug, Clone, Section)]
pub struct Tailscale {
    /// Only `tailscale serve` reaches this server, so its identity headers are true.
    #[env("TAILSCALE_SERVE", default = false)]
    pub serve: bool,
    /// O host ligou o Funnel; o app recusa o Funnel sem isto mesmo que o nó o encaminhe.
    #[env("REGENTS_PUBLIC_ACCESS", default = false)]
    pub public_access: bool,
}
