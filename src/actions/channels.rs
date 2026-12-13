use laravel::db::{self, AnyTransaction};
use laravel::model::create;

use crate::actions::routines;
use crate::events::MembershipChanged;
use crate::models::{Channel, ChannelParticipant, ChannelVisibility, Member, is_valid_name, normalize_name};

pub async fn join_channel(tx: &mut AnyTransaction<'_>, member: &Member, channel: &Channel) -> laravel::Result<()> {
    let (channel_id, member_id, now) = (channel.id, member.id, laravel::now());

    db::query!(
        tx,
        "INSERT INTO channel_participants (channel_id, member_id, created_at)
         VALUES ({channel_id}, {member_id}, {now})
         ON CONFLICT (channel_id, member_id) DO NOTHING"
    )
    .insert()
    .await?;

    // A newcomer starts with the history read, at the newest `Message` (none yet: null).
    db::query!(
        tx,
        "INSERT INTO read_markers (member_id, channel_id, last_read_sequence, updated_at)
         SELECT {member_id}, id, nullif(last_sequence, 0), {now} FROM channels WHERE id = {channel_id}
         ON CONFLICT (member_id, channel_id) DO NOTHING"
    )
    .insert()
    .await?;

    Ok(())
}

#[derive(Debug, thiserror::Error)]
pub enum ChannelError {
    #[error("Use letras, números e hífens.")]
    InvalidName,
    #[error("Já existe um canal com este nome.")]
    NameTaken,
    #[error("{0}")]
    Database(laravel::Error),
}

// `laravel::Error` isn't a `std::error::Error`, so thiserror's `#[from]` can't derive this.
impl From<laravel::Error> for ChannelError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

pub async fn create_channel(
    member: &Member,
    raw_name: &str,
    visibility: ChannelVisibility,
) -> Result<Channel, ChannelError> {
    let name = normalize_name(raw_name);
    if !is_valid_name(&name) {
        return Err(ChannelError::InvalidName);
    }

    let created = db::transaction(async |tx| {
        let channel = create!(Channel {
            workspace_id: member.workspace_id,
            name: name.as_str(),
            visibility,
            creator_member_id: member.id,
        })
        .await?;
        join_channel(tx, member, &channel).await?;
        // The `Maestro` takes part in every `Channel`, also while it has no `Device`.
        let (channel_id, workspace_id, now) = (channel.id, channel.workspace_id, laravel::now());
        db::query!(
            tx,
            "INSERT INTO agent_channel_participants (channel_id, agent_id, created_at)
             SELECT {channel_id}, id, {now} FROM agents WHERE workspace_id = {workspace_id} AND is_maestro
             ON CONFLICT (channel_id, agent_id) DO NOTHING"
        )
        .insert()
        .await?;
        membership_changed(tx, member).await?;

        Ok(channel)
    })
    .await;

    match created {
        Err(error) if db::is_unique_violation(&error) => Err(ChannelError::NameTaken),
        created => Ok(created?),
    }
}

pub async fn enter_channel(member: &Member, channel: &Channel) -> laravel::Result<()> {
    add_participant(member, channel).await
}

pub async fn leave_channel(member: &Member, channel: &Channel) -> laravel::Result<()> {
    db::transaction(async |tx| {
        ChannelParticipant::query()
            .filter(ChannelParticipant::channel_id.eq(channel.id) & ChannelParticipant::member_id.eq(member.id))
            .delete()
            .await?;
        let (channel_id, member_id) = (channel.id, member.id);
        db::query!(
            tx,
            "DELETE FROM read_markers WHERE member_id = {member_id}
             AND channel_id IN (SELECT id FROM channels WHERE id = {channel_id} OR root_channel_id = {channel_id})"
        )
        .delete()
        .await?;
        routines::pause_orphans(tx, channel.workspace_id).await?;

        membership_changed(tx, member).await
    })
    .await
}

pub async fn add_participant(target: &Member, channel: &Channel) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let participates = ChannelParticipant::query()
            .filter(ChannelParticipant::channel_id.eq(channel.id) & ChannelParticipant::member_id.eq(target.id))
            .exists()
            .await?;
        if participates {
            return Ok(());
        }

        join_channel(tx, target, channel).await?;
        membership_changed(tx, target).await
    })
    .await
}

async fn membership_changed(tx: &mut AnyTransaction<'_>, member: &Member) -> laravel::Result<()> {
    let changed = MembershipChanged {
        workspace_id: member.workspace_id,
        user_id: member.user_id,
    };

    tx.after_commit(|| async move { changed.dispatch().await }).await
}
