use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inventory {
    pub claude: CliInventory,
    /// Os nomes dos `DeviceMcpServer`s que o dono do `Device` declarou. O comando nunca sai do `Device`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp_servers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliInventory {
    pub installed: bool,
    pub version: Option<String>,
    pub logged_in: bool,
}
