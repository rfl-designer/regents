use std::collections::BTreeMap;

use laravel::crypt::Encrypted;
use laravel::db::Json;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::models::{Agent, Workspace};

/// A remote MCP server of the catalog of a `Workspace`. Its `credential` stays here: it is never serialized.
#[model]
pub struct McpServer {
    pub id: i64,
    pub workspace_id: i64,
    pub name: String,
    pub url: String,
    #[serde(skip)]
    pub credential: Option<Encrypted<String>>,
    /// The tools of the last `tools/list` that answered.
    #[default]
    pub tools: Json<Vec<McpTool>>,
    pub last_error: Option<String>,
    pub checked_at: Option<Timestamp>,
    /// The first listing that answered: only it trusts the `readOnlyHint`s.
    pub listed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub workspace: BelongsTo<Workspace>,
}

/// An `McpServer` that an `Agent` enabled, with the tools the `Agent` restricts further.
#[model]
pub struct AgentMcpServer {
    pub id: i64,
    pub agent_id: i64,
    pub mcp_server_id: i64,
    #[default]
    pub restrictions: Json<BTreeMap<String, ToolRisk>>,
    pub created_at: Timestamp,

    #[belongs_to]
    pub agent: BelongsTo<Agent>,
    #[belongs_to]
    pub mcp_server: BelongsTo<McpServer>,
}

/// A named, write-only value for the environment of the `Run`s of an `Agent`.
#[model]
pub struct AgentSecret {
    pub id: i64,
    pub agent_id: i64,
    pub name: String,
    #[serde(skip)]
    pub value: Encrypted<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub agent: BelongsTo<Agent>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct McpTool {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    /// The `readOnlyHint` of the server, which a later listing can only take away.
    pub read_only: bool,
    /// Gone from the last listing. It stays so that it does not come back looser than it left.
    #[serde(default)]
    pub missing: bool,
    /// What an `Owner` or `Admin` set; without it, the hint decides.
    pub risk: Option<ToolRisk>,
}

/// From the loosest to the strictest, so `max` of two risks is the stricter one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum ToolRisk {
    Allowed,
    Approval,
    Blocked,
}

impl McpServer {
    /// The tools of the last listing.
    pub fn offered(&self) -> impl Iterator<Item = &McpTool> {
        self.tools.0.iter().filter(|tool| !tool.missing)
    }
}

impl McpTool {
    /// The risk in the catalog of the `Workspace`.
    pub fn base_risk(&self) -> ToolRisk {
        self.risk.unwrap_or(match self.read_only {
            true => ToolRisk::Allowed,
            false => ToolRisk::Approval,
        })
    }

    /// The risk for one `Agent`: its restriction only tightens.
    pub fn risk_for(&self, restrictions: &BTreeMap<String, ToolRisk>) -> ToolRisk {
        let base = self.base_risk();
        restrictions.get(&self.name).map_or(base, |own| base.max(*own))
    }
}
