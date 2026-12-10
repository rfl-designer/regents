use laravel::axum::extract::FromRequestParts;
use laravel::axum::http::request::Parts;
use laravel::db;
use laravel::prelude::*;
use laravel::routing::Bound;

use crate::models::{Agent, Channel, ChannelVisibility, DeviceGrant, Member, User, Workspace};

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

    /// Whether the `Member` participates in the conversation, or in the root of a `Thread`.
    pub async fn participates(&self, channel_id: i64) -> laravel::Result<bool> {
        let member_id = self.member.id;
        let participates = db::query!(
            "SELECT EXISTS (SELECT 1 FROM channel_participants
                            WHERE member_id = {member_id}
                              AND channel_id = coalesce((SELECT root_channel_id FROM channels WHERE id = {channel_id}),
                                                        {channel_id}))"
        )
        .scalar::<bool>()
        .await?;

        Ok(participates.unwrap_or(false))
    }

    /// The one rule of reading: the `Member` reads a conversation of this `Workspace` when it is a public `Channel` or
    /// when they participate in it. The search, the page of a public `Channel` they have not joined and the route
    /// of an `Attachment` all ask it. A `Thread` is read through its root.
    pub async fn reads(&self, channel_id: i64) -> laravel::Result<bool> {
        let (member_id, workspace_id) = (self.member.id, self.workspace.id);
        let reads = db::query!(
            "SELECT EXISTS (SELECT 1 FROM channels r
                            WHERE r.id = coalesce((SELECT root_channel_id FROM channels WHERE id = {channel_id}),
                                                  {channel_id})
                              AND r.workspace_id = {workspace_id}
                              AND ((r.kind = 'channel' AND r.visibility = 'public')
                                   OR EXISTS (SELECT 1 FROM channel_participants p
                                              WHERE p.channel_id = r.id AND p.member_id = {member_id})))"
        )
        .scalar::<bool>()
        .await?;

        Ok(reads.unwrap_or(false))
    }

    /// The conversation `id` (a `Channel`, a `DirectMessage` or a `Thread`) when the `Member` reads it, else a 404.
    pub async fn reading_channel(&self, id: i64) -> laravel::Result<Channel> {
        laravel::abort_unless(self.reads(id).await?, 404)?;

        Channel::find_or_fail(id).await
    }

    /// The conversations a tab has open: the page's `channel` and its `thread`, each only if the `Member` may see it.
    pub async fn open_channel_ids(&self, channel: Option<i64>, thread: Option<i64>) -> laravel::Result<Vec<i64>> {
        let Some(channel_id) = channel else {
            return Ok(Vec::new());
        };
        if !self.participates(channel_id).await? {
            return Ok(Vec::new());
        }
        let mut open = vec![channel_id];
        if let Some(thread_id) = thread
            && Channel::query()
                .filter(Channel::id.eq(thread_id) & Channel::root_channel_id.eq(channel_id))
                .exists()
                .await?
        {
            open.push(thread_id);
        }

        Ok(open)
    }

    /// An `Agent` of this `Workspace`: active, paused or archived.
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
