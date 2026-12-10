use std::collections::HashMap;

use laravel::db;
use laravel::time::{Timestamp, ToSpan};
use serde::{Deserialize, Serialize};

use crate::actions::do_not_disturb::tomorrow_morning;
use crate::actions::mentions::{handle_of, mentioned_names};
use crate::models::{Channel, ConversationKind, Member, NotificationChoice, NotificationLevel, User};

/// The level that counts for a `Member` in a conversation, and whether it is the default or their choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Effective {
    pub level: NotificationLevel,
    pub is_default: bool,
    /// When a choice of the `Member` stops counting; none for the default and for a permanent choice.
    pub until: Option<Timestamp>,
}

/// How long a `Member` silences a conversation. No duration means until they turn it back on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
pub enum MuteFor {
    #[serde(rename = "1h")]
    OneHour,
    #[serde(rename = "8h")]
    EightHours,
    #[serde(rename = "tomorrow")]
    Tomorrow,
}

/// What the `Member` chose, if it counts now: a silence that has not ended wins over the level; without it, the level.
fn chosen(choice: &NotificationChoice, now: Timestamp) -> Option<Effective> {
    match (choice.until, choice.level) {
        (Some(until), _) if until > now => Some(Effective {
            level: NotificationLevel::Nothing,
            is_default: false,
            until: Some(until),
        }),
        (_, Some(level)) => Some(Effective {
            level,
            is_default: false,
            until: None,
        }),
        (_, None) => None,
    }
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
    if let Some(effective) = choice.and_then(|choice| chosen(&choice, laravel::now().timestamp())) {
        return Ok(effective);
    }
    let involved = match conversation.kind {
        ConversationKind::Thread => involved_in_thread(member, conversation).await?,
        ConversationKind::Channel | ConversationKind::Direct => false,
    };

    Ok(Effective {
        level: default_level(conversation.kind, involved),
        is_default: true,
        until: None,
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
    let user = User::find_or_fail(member.user_id).await?;
    let handle = handle_of(&user.name, &user.email, member.id);
    let bodies = db::query!("SELECT body FROM messages WHERE channel_id = {thread_id} AND body LIKE '%@%'")
        .select_as::<(String,)>()
        .await?;

    Ok(bodies.iter().any(|(body,)| mentioned_names(body).contains(&handle)))
}

/// The `Member` picks `level` for the conversation, for good; picking again replaces the choice and ends a silence.
pub async fn choose(member: &Member, conversation: &Channel, level: NotificationLevel) -> laravel::Result<()> {
    let (member_id, channel_id, now) = (member.id, conversation.id, laravel::now());
    db::query!(
        "INSERT INTO notification_choices (member_id, channel_id, level, until, created_at, updated_at)
         VALUES ({member_id}, {channel_id}, {level}, NULL, {now}, {now})
         ON CONFLICT (member_id, channel_id)
         DO UPDATE SET level = excluded.level, until = NULL, updated_at = excluded.updated_at"
    )
    .insert()
    .await?;

    Ok(())
}

/// The `Member` silences the conversation (`Nothing`) for `duration`, or until they turn it back on. A silence with an
/// end keeps the level the `Member` chose: it comes back when the silence ends.
pub async fn mute(member: &Member, conversation: &Channel, duration: Option<MuteFor>) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let until = match duration {
        None => return choose(member, conversation, NotificationLevel::Nothing).await,
        Some(MuteFor::OneHour) => now + 1.hour(),
        Some(MuteFor::EightHours) => now + 8.hours(),
        Some(MuteFor::Tomorrow) => {
            let timezone = User::find_or_fail(member.user_id).await?.effective_timezone().await?;
            tomorrow_morning(now, &timezone)?
        }
    };
    let (member_id, channel_id, now) = (member.id, conversation.id, laravel::now());
    db::query!(
        "INSERT INTO notification_choices (member_id, channel_id, level, until, created_at, updated_at)
         VALUES ({member_id}, {channel_id}, NULL, {until}, {now}, {now})
         ON CONFLICT (member_id, channel_id)
         DO UPDATE SET until = excluded.until, updated_at = excluded.updated_at"
    )
    .insert()
    .await?;

    Ok(())
}

/// The `Member` goes back to the default of the conversation. A silence with an end only loses the end: the level the
/// `Member` chose before it comes back.
pub async fn clear(member: &Member, conversation: &Channel) -> laravel::Result<()> {
    let (member_id, channel_id) = (member.id, conversation.id);
    db::query!(
        "DELETE FROM notification_choices
         WHERE member_id = {member_id} AND channel_id = {channel_id} AND (level IS NULL OR until IS NULL)"
    )
    .statement()
    .await?;
    db::query!(
        "UPDATE notification_choices SET until = NULL WHERE member_id = {member_id} AND channel_id = {channel_id}"
    )
    .statement()
    .await?;

    Ok(())
}

/// [`effective_level`] of each `Channel` or `DirectMessage` in `conversations`, by id, in one query. A `Thread` has no
/// place here: its default depends on what the `Member` wrote in it.
pub async fn plain_levels(member: &Member, conversations: &[&Channel]) -> laravel::Result<HashMap<i64, Effective>> {
    let now = laravel::now().timestamp();
    let chosen_levels: HashMap<i64, Effective> = NotificationChoice::query()
        .filter(NotificationChoice::member_id.eq(member.id))
        .get()
        .await?
        .into_iter()
        .filter_map(|choice| Some((choice.channel_id, chosen(&choice, now)?)))
        .collect();

    Ok(conversations
        .iter()
        .map(|conversation| {
            let effective = match chosen_levels.get(&conversation.id) {
                Some(effective) => *effective,
                None => Effective {
                    level: default_level(conversation.kind, false),
                    is_default: true,
                    until: None,
                },
            };

            (conversation.id, effective)
        })
        .collect())
}
