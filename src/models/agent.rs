use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};

use laravel::db::Condition;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use regents_protocol::channel::Autonomy;
use serde::{Deserialize, Serialize};

use crate::models::{BudgetWindow, Channel, DeviceGrant, Workspace};

#[model]
pub struct Agent {
    pub id: i64,
    pub workspace_id: i64,
    /// `None` only for the `Maestro` before an `Owner` or `Admin` binds it; the database refuses it for any other `Agent`.
    pub device_grant_id: Option<i64>,
    pub name: String,
    pub description: Option<String>,
    pub instructions: Option<String>,
    /// Grows with each write that changes the `instructions`.
    #[default]
    pub instructions_revision: i32,
    pub cli: AgentCli,
    pub model: Option<String>,
    pub root: String,
    #[default]
    pub autonomy: AutonomyLevel,
    pub kit_shape: AgentShape,
    pub kit_color: AgentColor,
    pub kit_eyes: AgentEyes,
    pub paused_at: Option<Timestamp>,
    pub archived_at: Option<Timestamp>,
    pub budget_tokens: Option<i64>,
    pub budget_window: Option<BudgetWindow>,
    /// The `DeviceMcpServer`s the `Agent` enables, by name.
    #[default]
    pub device_mcp: laravel::db::Json<Vec<String>>,
    #[default]
    pub is_maestro: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub workspace: BelongsTo<Workspace>,
    #[belongs_to]
    pub device_grant: BelongsTo<Option<DeviceGrant>>,
}

#[model]
pub struct AgentChannelParticipant {
    pub id: i64,
    pub channel_id: i64,
    pub agent_id: i64,
    pub created_at: Timestamp,

    #[belongs_to]
    pub channel: BelongsTo<Channel>,
    #[belongs_to]
    pub agent: BelongsTo<Agent>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum AgentCli {
    Claude,
    Codex,
    Agy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum AgentShape {
    Square,
    Wide,
    Tall,
    Hexagon,
    Screen,
    Shield,
    Diamond,
    /// Only the `Maestro`: the screen draws the mark of Regents, and no kit picker or seed offers it.
    Maestro,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum AgentColor {
    Pink,
    Lilac,
    Indigo,
    Mint,
    Lime,
    Orchid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum AgentEyes {
    Grain,
    Bean,
    Pill,
    Moon,
    Pixel,
    Cyclops,
}

/// Which CLI-native actions of an `Agent` need an `ApprovalRequest`. The variants run from the strictest to the loosest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum AutonomyLevel {
    Supervised,
    EditsAllowed,
    Autonomous,
}

impl AutonomyLevel {
    /// The lower of the level of the `Agent` and the cap of its `DeviceGrant`.
    pub fn effective(self, cap: Self) -> Self {
        self.min(cap)
    }

    /// The name the interface shows.
    pub fn label(self) -> &'static str {
        match self {
            Self::Supervised => "Supervisionado",
            Self::EditsAllowed => "Edições permitidas",
            Self::Autonomous => "Autônomo",
        }
    }
}

impl From<AutonomyLevel> for Autonomy {
    fn from(level: AutonomyLevel) -> Self {
        match level {
            AutonomyLevel::Supervised => Self::Supervised,
            AutonomyLevel::EditsAllowed => Self::EditsAllowed,
            AutonomyLevel::Autonomous => Self::Autonomous,
        }
    }
}

/// What the `Agent` is doing, for the ring of its avatar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentActivity {
    Idle,
    Running,
    Queued,
    AwaitingApproval,
}

const SHAPES: [AgentShape; 7] = [
    AgentShape::Square,
    AgentShape::Wide,
    AgentShape::Tall,
    AgentShape::Hexagon,
    AgentShape::Screen,
    AgentShape::Shield,
    AgentShape::Diamond,
];
const COLORS: [AgentColor; 6] = [
    AgentColor::Pink,
    AgentColor::Lilac,
    AgentColor::Indigo,
    AgentColor::Mint,
    AgentColor::Lime,
    AgentColor::Orchid,
];
const EYES: [AgentEyes; 6] = [
    AgentEyes::Grain,
    AgentEyes::Bean,
    AgentEyes::Pill,
    AgentEyes::Moon,
    AgentEyes::Pixel,
    AgentEyes::Cyclops,
];
const KITS: usize = SHAPES.len() * COLORS.len() * EYES.len();

/// The look of an `Agent`: unique inside a `Workspace`.
#[laravel::input]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct Kit {
    pub shape: AgentShape,
    pub color: AgentColor,
    pub eyes: AgentEyes,
}

impl Kit {
    /// The kit that `seed` picks (FNV-1a, 32 bits), or the next free one in order (eyes, then color, then shape).
    pub fn seeded(seed: &str, used: &HashSet<Kit>) -> Kit {
        let hash = seed.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
        });
        let start = (hash as usize % SHAPES.len()) * COLORS.len() * EYES.len()
            + ((hash >> 8) as usize % COLORS.len()) * EYES.len()
            + (hash >> 16) as usize % EYES.len();

        (0..KITS)
            .map(|step| Self::nth((start + step) % KITS))
            .find(|kit| !used.contains(kit))
            .unwrap_or_else(|| Self::nth(start))
    }

    fn nth(index: usize) -> Kit {
        Kit {
            shape: SHAPES[index / (COLORS.len() * EYES.len())],
            color: COLORS[index / EYES.len() % COLORS.len()],
            eyes: EYES[index % EYES.len()],
        }
    }
}

impl AgentCli {
    /// The name of the CLI in the protocol.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Agy => "agy",
        }
    }

    /// What the owner of the `Device` runs to log in.
    pub fn login_hint(self) -> &'static str {
        match self {
            Self::Claude => "Rode claude e faça login na máquina.",
            Self::Codex => "Rode codex login na máquina.",
            Self::Agy => "Rode agy e faça login na máquina.",
        }
    }
}

impl Agent {
    pub fn kit(&self) -> Kit {
        Kit {
            shape: self.kit_shape,
            color: self.kit_color,
            eyes: self.kit_eyes,
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused_at.is_some()
    }

    pub fn is_archived(&self) -> bool {
        self.archived_at.is_some()
    }

    /// Whether the `Agent` has a `DeviceGrant`, a root and a CLI to run with. Only the `Maestro` can be unbound.
    pub fn is_bound(&self) -> bool {
        self.device_grant_id.is_some()
    }

    /// The `Agent`s that are not archived: the only ones that lists show and that take a trigger.
    pub fn active() -> Condition {
        Agent::archived_at.is_null()
    }
}

/// 1–100 characters of `[A-Za-z0-9._:-]`.
pub fn is_valid_model(raw: &str) -> bool {
    (1..=100).contains(&raw.len())
        && raw
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-'))
}

#[factory(Agent)]
pub struct AgentFactory;

static NEXT_KIT: AtomicUsize = AtomicUsize::new(0);

impl AgentFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Agent> {
        let kit = Kit::nth(NEXT_KIT.fetch_add(1, Ordering::Relaxed) % KITS);

        create!(Agent {
            workspace: Workspace::factory(),
            device_grant: DeviceGrant::factory(),
            name: fake.unique().slug(),
            cli: AgentCli::Claude,
            root: "/work",
            kit_shape: kit.shape,
            kit_color: kit.color,
            kit_eyes: kit.eyes,
        })
    }

    pub fn paused(self) -> Self {
        self.state(|agent, _| agent.paused_at(laravel::now()))
    }
}
