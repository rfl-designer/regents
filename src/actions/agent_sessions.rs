use laravel::db;
use laravel::model::update;

use crate::actions::messages::recipient_user_ids;
use crate::events::SessionReset;
use crate::models::{Agent, AgentSession, Channel, Member, Run, RunStatus, User};

pub enum ResetError {
    NotFound,
    Running,
    Database(laravel::Error),
}

// `laravel::Error` isn't a `std::error::Error`, so thiserror's `#[from]` can't derive this.
impl From<laravel::Error> for ResetError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

/// Ends the native session of the `Agent` in `conversation`: the next `Run` of the `Session` starts a new one and only
/// receives its trigger. The `Session` lock makes the reset safe against the `started` of a `Run` and a root change. A
/// `Running` `Run` is refused, because its `started` may still write the old id. Resetting twice leaves the same state.
/// For the `Maestro`, a `Member` resets only the `Session` of their own origin, and only its `Run`s count.
pub async fn reset_session(conversation: &Channel, agent_id: i64, member: &Member) -> Result<(), ResetError> {
    let maestro = Agent::find_or_fail(agent_id).await?.is_maestro;
    let key = if maestro { member.id } else { 0 };
    db::transaction(async |tx| {
        let Some(mut session) = AgentSession::query()
            .filter(
                AgentSession::agent_id.eq(agent_id)
                    & AgentSession::channel_id.eq(conversation.id)
                    & AgentSession::origin_member_id.eq(key),
            )
            .lock_for_update()
            .first()
            .await?
        else {
            return Ok(Err(ResetError::NotFound));
        };
        let mut running = Run::query().filter(
            Run::agent_id.eq(agent_id) & Run::channel_id.eq(conversation.id) & Run::status.eq(RunStatus::Running),
        );
        if maestro {
            running = running.filter(Run::origin_member_id.eq(member.id));
        }
        let running = running.exists().await?;
        if running {
            return Ok(Err(ResetError::Running));
        }

        let last_sequence = Channel::find_or_fail(conversation.id).await?.last_sequence;
        update!(session {
            native_session_id: None::<String>,
            reseed: false,
            version: session.version + 1,
            last_sequence: last_sequence,
        })
        .await?;

        let event = SessionReset {
            workspace_id: conversation.workspace_id,
            agent_id,
            conversation_id: conversation.id,
            member_name: User::find_or_fail(member.user_id).await?.name,
            at: laravel::now().into(),
            recipient_user_ids: recipient_user_ids(conversation.id).await?,
        };
        tx.after_commit(|| async move { event.dispatch().await }).await?;

        Ok(Ok(()))
    })
    .await?
}
