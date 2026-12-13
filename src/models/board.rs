use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{Channel, Member, MemberRole};

#[model]
pub struct Board {
    pub id: i64,
    pub channel_id: i64,
    /// How many `Handoff`s a `Task` takes, one after the other, before a person must act.
    #[default]
    pub handoff_limit: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub channel: BelongsTo<Channel>,
}

/// The `Column` of the glossary.
#[model]
pub struct BoardColumn {
    pub id: i64,
    pub board_id: i64,
    pub name: String,
    pub kind: ColumnKind,
    pub position: i32,
    pub agent_id: Option<i64>,
    pub instruction: Option<String>,
    pub next_column_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum ColumnKind {
    Passive,
    Agent,
    Review,
    /// The fixed first `Column` of every `Board`: an `Agent` interviews the `Member`s on a `Quadro`.
    InteractivePlan,
}

impl ColumnKind {
    /// Starts a `Run` of its `Agent` on entry and on a `Message` without a mention, and hands the `Task` on.
    pub fn runs_agent(self) -> bool {
        matches!(self, Self::Agent | Self::InteractivePlan)
    }
}

#[model]
pub struct Task {
    pub id: i64,
    pub board_id: i64,
    pub column_id: i64,
    /// The dedicated `Thread` of the `Task`: a `Thread` without a parent `Message`.
    pub channel_id: i64,
    pub title: String,
    pub description: String,
    /// Grows each time the `Task` enters a `Column`, so a `Run` knows whether the `Task` is still where it started.
    #[default]
    pub entry: i32,
    /// The `Handoff`s since the last action of a person.
    #[default]
    pub handoffs: i32,
    pub paused_at: Option<Timestamp>,
    /// The person who last moved the `Task`, or who created it before any move.
    pub moved_by_member_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct TaskMove {
    pub id: i64,
    pub task_id: i64,
    pub from_column_id: Option<i64>,
    pub to_column_id: Option<i64>,
    pub created_at: Timestamp,
}

/// What the `Agent` of a `Column` asks for the `Task` when its `Run` completes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum Signal {
    Complete,
    Reject,
}

/// Why a `Handoff` does not happen. The `Task` stays and waits for a person, except for `Stale` and `Superseded`, where
/// someone or something else already decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Held {
    /// The `Task` left the `Column` of the `Run`, or the `Run` is not of the `Agent` of the `Column`.
    Stale,
    Paused,
    /// Another `Run` of the `Agent` waits in the `Thread`: it decides with what arrived meanwhile.
    Superseded,
    NoSignal,
    NoDestination,
    Limit,
}

/// Everything a `Handoff` depends on, read under the locks of the `Task`.
#[derive(Clone, Copy, Debug)]
pub struct Facts {
    pub signal: Option<Signal>,
    pub run_agent_id: i64,
    pub column_agent_id: Option<i64>,
    pub run_entry: Option<i32>,
    pub task_entry: i32,
    pub paused: bool,
    pub waiting_run: bool,
    pub handoffs: i32,
    pub limit: i32,
    /// The configured destination of the `Column`.
    pub next: Option<i64>,
    /// The `Column` the `Task` most recently came from.
    pub origin: Option<i64>,
}

/// The `Column` a completed `Run` hands the `Task` to.
pub fn handoff(facts: Facts) -> Result<i64, Held> {
    if facts.run_entry != Some(facts.task_entry) || facts.column_agent_id != Some(facts.run_agent_id) {
        return Err(Held::Stale);
    }
    if facts.paused {
        return Err(Held::Paused);
    }
    if facts.waiting_run {
        return Err(Held::Superseded);
    }
    let destination = match facts.signal {
        None => return Err(Held::NoSignal),
        Some(Signal::Complete) => facts.next,
        Some(Signal::Reject) => facts.origin,
    };
    let destination = destination.ok_or(Held::NoDestination)?;
    if facts.handoffs >= facts.limit {
        return Err(Held::Limit);
    }

    Ok(destination)
}

/// `Owner`s, `Admin`s and who created the `Channel` configure its `Board`.
pub fn can_configure(member: &Member, channel: &Channel) -> bool {
    matches!(member.role, MemberRole::Owner | MemberRole::Admin) || channel.creator_member_id == Some(member.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every combination of what a `Handoff` depends on, against the rule written as a sentence.
    #[test]
    fn a_handoff_needs_every_condition() {
        let mut seen = 0;
        for signal in [None, Some(Signal::Complete), Some(Signal::Reject)] {
            for (run_agent_id, column_agent_id) in [(1, Some(1)), (1, Some(2)), (1, None)] {
                for run_entry in [None, Some(1), Some(2), Some(3)] {
                    for (paused, waiting_run) in [(false, false), (true, false), (false, true), (true, true)] {
                        for (handoffs, limit) in [(0, 0), (0, 2), (1, 2), (2, 2), (3, 2)] {
                            for (next, origin) in [(None, None), (Some(7), None), (None, Some(8)), (Some(7), Some(8))] {
                                let facts = Facts {
                                    signal,
                                    run_agent_id,
                                    column_agent_id,
                                    run_entry,
                                    task_entry: 2,
                                    paused,
                                    waiting_run,
                                    handoffs,
                                    limit,
                                    next,
                                    origin,
                                };
                                let wanted = match signal {
                                    Some(Signal::Complete) => next,
                                    Some(Signal::Reject) => origin,
                                    None => None,
                                };
                                let allowed = run_entry == Some(2)
                                    && column_agent_id == Some(run_agent_id)
                                    && !paused
                                    && !waiting_run
                                    && handoffs < limit;

                                assert_eq!(handoff(facts).ok(), wanted.filter(|_| allowed), "{facts:?}");
                                seen += 1;
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(seen, 3 * 3 * 4 * 4 * 5 * 4);
    }
}
