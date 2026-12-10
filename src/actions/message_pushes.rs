use laravel::time::ToSpan;

use crate::actions::mentions::{self, handle_of};
use crate::actions::notification_levels::{effective_level, level_wants};
use crate::actions::push_notifications::{Notice, Outgoing, message_preview, notify_user};
use crate::jobs::PushMessage;
use crate::models::{
    Agent, Channel, ChannelParticipant, ConversationKind, DirectInfo, Member, Message, ReadMarker, Run, Task, User,
    Workspace, conversation_label,
};

/// The push waits this long, so a `Message` read in the meantime never leaves.
const DELAY_SECONDS: i64 = 60;
const TTL: u32 = 24 * 60 * 60;

/// Queues a delayed push of `message` for each `Member` of the conversation that its `NotificationLevel` picks. A
/// `Message` of an `Agent` counts as one of a person; the author gets none, and a mention of an `Agent` alerts no
/// person: only the handle of a `Member` does.
pub async fn schedule_pushes(message: &Message) -> laravel::Result<()> {
    if has_no_author(message) || message.body.trim().is_empty() {
        return Ok(());
    }
    let conversation = Channel::find_or_fail(message.channel_id).await?;
    let participants = ChannelParticipant::query()
        .with(ChannelParticipant::member)
        .filter(ChannelParticipant::channel_id.eq(conversation.root_id()))
        .get()
        .await?;

    for participant in participants {
        let member = participant.member;
        if member.removed_at.is_none()
            && message.member_id != Some(member.id)
            && wants_push(&member, &conversation, message).await?
        {
            PushMessage {
                message_id: message.id,
                member_id: member.id,
            }
            .dispatch()
            .delay(DELAY_SECONDS.seconds())
            .await?;
        }
    }

    Ok(())
}

fn has_no_author(message: &Message) -> bool {
    message.member_id.is_none() && message.agent_id.is_none() && message.routine_id.is_none()
}

/// Whether the level `member` has now alerts for `message`.
async fn wants_push(member: &Member, conversation: &Channel, message: &Message) -> laravel::Result<bool> {
    let user = User::find_or_fail(member.user_id).await?;
    let mentioned = mentions::mentioned(message.id, &handle_of(&user.name, &user.email, member.id)).await?;
    let level = effective_level(member, conversation).await?.level;

    Ok(level_wants(level, mentioned))
}

/// The job of `PushMessage`: decides again with the state of now, then sends through the `DoNotDisturb` gate. It gives up
/// when the `Member` left the `Workspace` or the conversation, read the `Message`, or chose `Nothing` since.
pub async fn push_message(message_id: i64, member_id: i64) -> laravel::Result<()> {
    let Some(message) = Message::find(message_id).await? else {
        return Ok(());
    };
    let Some(member) = Member::find(member_id)
        .await?
        .filter(|member| member.removed_at.is_none())
    else {
        return Ok(());
    };
    let conversation = Channel::find_or_fail(message.channel_id).await?;
    let root = Channel::find_or_fail(conversation.root_id()).await?;
    let participates = ChannelParticipant::query()
        .filter(ChannelParticipant::channel_id.eq(root.id) & ChannelParticipant::member_id.eq(member.id))
        .exists()
        .await?;
    if !participates || message.member_id == Some(member.id) || message.body.trim().is_empty() {
        return Ok(());
    }
    let marker = ReadMarker::query()
        .filter(ReadMarker::member_id.eq(member.id) & ReadMarker::channel_id.eq(conversation.id))
        .first()
        .await?;
    let finished_at = Run::query()
        .filter(Run::message_id.eq(message.id))
        .first()
        .await?
        .and_then(|run| run.finished_at);
    if marker.is_some_and(|marker| marker.has_read(message.sequence, finished_at)) {
        return Ok(());
    }
    if !wants_push(&member, &conversation, &message).await? {
        return Ok(());
    }

    let user = User::find_or_fail(member.user_id).await?;
    let workspace = Workspace::find_or_fail(conversation.workspace_id).await?;
    let direct = match root.kind {
        ConversationKind::Direct => Some(DirectInfo::of(&root).await?),
        ConversationKind::Channel | ConversationKind::Thread => None,
    };
    let label = conversation_label(&conversation, &root, member.id, direct.as_ref());
    let text = match &message.notice {
        Some(notice) => notice.text(user.language()),
        None => message.body.clone(),
    };
    let (title, body) = message_preview(
        user.hide_preview,
        user.language(),
        &workspace.name,
        &label,
        &author_name(&message).await?,
        &text,
    );
    let outgoing = Outgoing {
        notice: Notice {
            title,
            body,
            tag: format!("channel-{}", conversation.id),
            url: message_url(&workspace, &root, &conversation, &message).await?,
            urgent: false,
            at: laravel::now().timestamp(),
            actions: Vec::new(),
            decision_url: None,
        },
        ttl: TTL,
        topic: Some(format!("channel-{}", conversation.id)),
    };

    notify_user(user.id, &outgoing).await
}

async fn author_name(message: &Message) -> laravel::Result<String> {
    match (message.member_id, message.agent_id) {
        (Some(member_id), _) => {
            let member = Member::find_or_fail(member_id).await?;

            Ok(User::find_or_fail(member.user_id).await?.name)
        }
        (None, Some(agent_id)) => Ok(format!("@{}", Agent::find_or_fail(agent_id).await?.name)),
        (None, None) => Ok(message.routine_name.clone().unwrap_or_else(|| "Routine".to_owned())),
    }
}

/// Opens the root at the `Message`: the `Thread` drawer, or the drawer of the `Task`, when the `Message` is in one.
pub(crate) async fn message_url(
    workspace: &Workspace,
    root: &Channel,
    conversation: &Channel,
    message: &Message,
) -> laravel::Result<String> {
    let base = format!("/workspaces/{}/channels/{}", workspace.id, root.id);
    let view = match (conversation.kind, conversation.parent_message_id) {
        (ConversationKind::Thread, Some(parent)) => format!("?thread={parent}"),
        (ConversationKind::Thread, None) => {
            let task = Task::query()
                .filter(Task::channel_id.eq(conversation.id))
                .first()
                .await?;

            task.map_or_else(String::new, |task| format!("?task={}", task.id))
        }
        _ => String::new(),
    };

    Ok(format!("{base}{view}#message-{}", message.id))
}
