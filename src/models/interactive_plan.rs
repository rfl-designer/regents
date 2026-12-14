use laravel::db::Json;
use laravel::model::model;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

/// The `Quadro` of the glossary: the interview of one `Task` in the InteractivePlan.
#[model]
pub struct InteractivePlan {
    pub id: i64,
    pub task_id: i64,
    pub style: InterviewStyle,
    #[default]
    pub state: PlanState,
    #[default]
    pub round: i32,
    /// The destination of the map of the `wayfinder`.
    pub destination: Option<String>,
    /// The `DecisionDocument`: the reference, not the title, names it.
    pub wiki_page_id: Option<i64>,
    pub confirmed_at: Option<Timestamp>,
    pub document_at: Option<Timestamp>,
    /// What the `Agent` wrote when it proposed the end.
    pub closing_summary: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct DecisionNode {
    pub id: i64,
    pub interactive_plan_id: i64,
    /// The `grilling` ticket a `question` of the `wayfinder` belongs to.
    pub parent_id: Option<i64>,
    pub kind: NodeKind,
    pub situation: NodeSituation,
    pub title: String,
    pub question: String,
    #[default]
    pub options: Json<Vec<NodeOption>>,
    pub recommended: Option<String>,
    /// Why a later decision discarded it.
    pub reason: Option<String>,
    /// How the `Agent` resolved a ticket.
    pub resolution: Option<String>,
    pub answer_option: Option<String>,
    pub answer_text: Option<String>,
    pub answered_by_member_id: Option<i64>,
    pub answered_round: Option<i32>,
    /// The `Run` that resolved a ticket: a `Run` of the `wayfinder` resolves one ticket besides `research`.
    pub resolved_run_id: Option<i64>,
    pub draft_option: Option<String>,
    pub draft_text: Option<String>,
    pub draft_member_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct DecisionNodeDependency {
    pub id: i64,
    pub decision_node_id: i64,
    pub depends_on_id: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeOption {
    pub key: String,
    pub label: String,
    pub consequence: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum InterviewStyle {
    Wayfinder,
    GrillMe,
    #[default]
    GrillWithDocs,
}

impl InterviewStyle {
    /// How the interface writes it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Wayfinder => "wayfinder",
            Self::GrillMe => "grill-me",
            Self::GrillWithDocs => "grill-with-docs",
        }
    }

    /// How the HTTP and the tools write it.
    pub fn key(self) -> &'static str {
        match self {
            Self::Wayfinder => "wayfinder",
            Self::GrillMe => "grill_me",
            Self::GrillWithDocs => "grill_with_docs",
        }
    }

    /// The kinds of `DecisionNode` an `Agent` creates in this style.
    pub fn has_kind(self, kind: NodeKind) -> bool {
        self == Self::Wayfinder || kind == NodeKind::Question
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum PlanState {
    #[default]
    Open,
    Closing,
    Confirmed,
    Closed,
}

impl PlanState {
    pub fn key(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closing => "closing",
            Self::Confirmed => "confirmed",
            Self::Closed => "closed",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Question,
    Research,
    Prototype,
    Grilling,
    Task,
}

impl NodeKind {
    /// A `Member` answers it with a draft: `research` the `Agent` resolves alone, `grilling` its questions resolve.
    pub fn takes_answer(self) -> bool {
        matches!(self, Self::Question | Self::Prototype | Self::Task)
    }

    /// A ticket of the `wayfinder`.
    pub fn is_ticket(self) -> bool {
        self != Self::Question
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum NodeSituation {
    Open,
    Settled,
    Fog,
    OutOfScope,
    Discarded,
}
