use std::collections::HashMap;

use laravel::db;
use serde::Serialize;

use crate::actions::mentions::{handle_of, mentioned_names};
use crate::models::{Channel, ConversationKind, Member, NotificationChoice, NotificationLevel, User};

/// The level that counts for a `Member` in a conversation, and whether it is the default or their choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Effective {
    pub level: NotificationLevel,
    pub is_default: bool,
}

/// What a conversation alerts when the `Member` chose nothing. `involved` is the `Member` having written in a `Thread`
/// or been mentioned in it (the creator of a `Task` wrote its first `Message`); it changes only a `Thread`.
pub fn default_level(kind: ConversationKind, involved: bool) -> NotificationLevel {
    match (kind, involved) {
        (ConversationKind::Direct, _) | (ConversationKind::Thread, true) => NotificationLevel::All,
        (ConversationKind::Channel, _) | (ConversationKind::Thread, false) => NotificationLevel::Mentions,
    }
}

/// Whether a `Message` alerts at `level`, given that it mentions the `Member`.
pub fn level_wants(level: NotificationLevel, mentioned: bool) -> bool {
    match level {
        NotificationLevel::All => true,
        NotificationLevel::Mentions => mentioned,
        NotificationLevel::Nothing => false,
    }
}

pub async fn effective_level(member: &Member, conversation: &Channel) -> laravel::Result<Effective> {
    let choice = NotificationChoice::query()
        .filter(NotificationChoice::member_id.eq(member.id) & NotificationChoice::channel_id.eq(conversation.id))
        .first()
        .await?;
    if let Some(choice) = choice {
        return Ok(Effective {
            level: choice.level,
            is_default: false,
        });
    }
    let involved = match conversation.kind {
        ConversationKind::Thread => involved_in_thread(member, conversation).await?,
        ConversationKind::Channel | ConversationKind::Direct => false,
    };

    Ok(Effective {
        level: default_level(conversation.kind, involved),
        is_default: true,
    })
}

async fn involved_in_thread(member: &Member, thread: &Channel) -> laravel::Result<bool> {
    let (member_id, thread_id) = (member.id, thread.id);
    let wrote =
        db::query!("SELECT EXISTS (SELECT 1 FROM messages WHERE channel_id = {thread_id} AND member_id = {member_id})")
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
    if wrote {
        return Ok(true);
    }
    let handle = handle_of(&User::find_or_fail(member.user_id).await?.name);
    let bodies = db::query!("SELECT body FROM messages WHERE channel_id = {thread_id} AND body LIKE '%@%'")
        .select_as::<(String,)>()
        .await?;

    Ok(bodies.iter().any(|(body,)| mentioned_names(body).contains(&handle)))
}

/// The `Member` picks `level` for the conversation; picking again replaces the choice.
pub async fn choose(member: &Member, conversation: &Channel, level: NotificationLevel) -> laravel::Result<()> {
    let (member_id, channel_id, now) = (member.id, conversation.id, laravel::now());
    db::query!(
        "INSERT INTO notification_choices (member_id, channel_id, level, created_at, updated_at)
         VALUES ({member_id}, {channel_id}, {level}, {now}, {now})
         ON CONFLICT (member_id, channel_id) DO UPDATE SET level = excluded.level, updated_at = excluded.updated_at"
    )
    .insert()
    .await?;

    Ok(())
}

/// The `Member` goes back to the default of the conversation.
pub async fn clear(member: &Member, conversation: &Channel) -> laravel::Result<()> {
    let (member_id, channel_id) = (member.id, conversation.id);
    db::query!("DELETE FROM notification_choices WHERE member_id = {member_id} AND channel_id = {channel_id}")
        .statement()
        .await?;

    Ok(())
}

/// [`effective_level`] of each `Channel` or `DirectMessage` in `conversations`, by id, in one query. A `Thread` has no
/// place here: its default depends on what the `Member` wrote in it.
pub async fn plain_levels(member: &Member, conversations: &[&Channel]) -> laravel::Result<HashMap<i64, Effective>> {
    let chosen: HashMap<i64, NotificationLevel> = NotificationChoice::query()
        .filter(NotificationChoice::member_id.eq(member.id))
        .get()
        .await?
        .into_iter()
        .map(|choice| (choice.channel_id, choice.level))
        .collect();

    Ok(conversations
        .iter()
        .map(|conversation| {
            let effective = match chosen.get(&conversation.id) {
                Some(level) => Effective {
                    level: *level,
                    is_default: false,
                },
                None => Effective {
                    level: default_level(conversation.kind, false),
                    is_default: true,
                },
            };

            (conversation.id, effective)
        })
        .collect())
}
