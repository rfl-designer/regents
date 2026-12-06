use laravel::axum::extract::FromRequestParts;
use laravel::axum::http::request::Parts;
use laravel::prelude::*;
use laravel::routing::Bound;

use crate::models::{Agent, Channel, ChannelParticipant, ChannelVisibility, DeviceGrant, Member, User, Workspace};

/// The session's active `Member` in the `{workspace}` of the URL. Without one, the request gets a
/// 404, so a stranger can't tell whether the `Workspace` exists.
pub struct CurrentMember {
    pub user: User,
    pub workspace: Workspace,
    pub member: Member,
}

impl<S: Send + Sync> FromRequestParts<S> for CurrentMember {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> laravel::Result<Self> {
        let Authenticated(user) = Authenticated::<User>::from_request_parts(parts, state).await?;
        let Bound(workspace) = Bound::<Workspace>::from_request_parts(parts, state).await?;
        let member = Member::query()
            .filter(Member::workspace_id.eq(workspace.id) & Member::user_id.eq(user.id) & Member::removed_at.is_null())
            .first()
            .await?
            .or_abort(404)?;

        Ok(Self {
            user,
            workspace,
            member,
        })
    }
}

impl CurrentMember {
    /// The `Channel` of this `Workspace` that the `Member` may see, and whether they participate.
    pub async fn visible_channel(&self, id: i64) -> laravel::Result<(Channel, bool)> {
        let channel = Channel::query()
            .filter(Channel::id.eq(id) & Channel::workspace_id.eq(self.workspace.id))
            .first()
            .await?
            .or_abort(404)?;
        let participates = self.participates(channel.id).await?;
        laravel::abort_if(channel.visibility == ChannelVisibility::Private && !participates, 404)?;

        Ok((channel, participates))
    }

    pub async fn participating_channel(&self, id: i64) -> laravel::Result<Channel> {
        let (channel, participates) = self.visible_channel(id).await?;
        laravel::abort_unless(participates, 404)?;

        Ok(channel)
    }

    pub async fn participates(&self, channel_id: i64) -> laravel::Result<bool> {
        ChannelParticipant::query()
            .filter(ChannelParticipant::channel_id.eq(channel_id) & ChannelParticipant::member_id.eq(self.member.id))
            .exists()
            .await
    }

    /// An `Agent` of this `Workspace`, active or paused.
    pub async fn agent(&self, id: i64) -> laravel::Result<Agent> {
        Agent::query()
            .filter(Agent::id.eq(id) & Agent::workspace_id.eq(self.workspace.id))
            .first()
            .await?
            .or_abort(404)
    }

    /// An active `DeviceGrant` of this `Workspace`.
    pub async fn active_grant(&self, id: i64) -> laravel::Result<DeviceGrant> {
        DeviceGrant::query()
            .filter(
                DeviceGrant::id.eq(id)
                    & DeviceGrant::workspace_id.eq(self.workspace.id)
                    & DeviceGrant::revoked_at.is_null(),
            )
            .first()
            .await?
            .or_abort(404)
    }
}
