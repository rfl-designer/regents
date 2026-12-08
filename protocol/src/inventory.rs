use serde::{Deserialize, Serialize};

/// As CLIs que um `Agent` pode usar, na ordem em que a tela as mostra.
pub const CLIS: [&str; 3] = ["claude", "codex", "agy"];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inventory {
    pub claude: CliInventory,
    /// Um daemon 2.2 não manda `codex` nem `agy`: a CLI fica "não instalada".
    #[serde(default)]
    pub codex: CliInventory,
    #[serde(default)]
    pub agy: CliInventory,
    /// Os nomes dos `DeviceMcpServer`s que o dono do `Device` declarou. O comando nunca sai do `Device`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp_servers: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliInventory {
    pub installed: bool,
    pub version: Option<String>,
    pub logged_in: bool,
}

impl Inventory {
    pub fn cli(&self, name: &str) -> Option<&CliInventory> {
        match name {
            "claude" => Some(&self.claude),
            "codex" => Some(&self.codex),
            "agy" => Some(&self.agy),
            _ => None,
        }
    }
}
