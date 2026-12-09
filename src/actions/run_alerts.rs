//! A `Run` that ends badly while nobody watches: the person who started it hears at once, and the shell lists it until
//! their `ReadMarker` passes the reply. Nothing here is stored: the status, the cause and the `ReadMarker` say it all.

use crate::actions::push_notifications::{Notice, Outgoing, notify_user};
use crate::actions::tasks::of_thread;
use crate::jobs::PushRunEnd;
use crate::models::{
    Agent, Channel, ChannelParticipant, ConversationKind, DirectInfo, Member, Message, ReadMarker, Run, RunCause,
    RunStatus, RunTrigger, User, Workspace, conversation_label,
};

const TTL: u32 = 24 * 60 * 60;

/// Whether the end of `run` calls for attention: it failed, lost its process, or the `Budget` cut it. A stop that a
/// person asked for, or that a moved `Task` caused, never does.
pub fn ends_for_attention(run: &Run) -> bool {
    match run.status {
        RunStatus::Failed | RunStatus::Interrupted => true,
        RunStatus::Stopped => run.cause == Some(RunCause::Budget),
        RunStatus::Queued | RunStatus::Running | RunStatus::Completed => false,
    }
}

/// Queues the push of a `Run` that just ended. Each change to a final status calls it once, inside its transaction: the
/// job waits for the commit.
pub async fn announce_end(run: &Run) -> laravel::Result<()> {
    if ends_for_attention(run) {
        PushRunEnd { run_id: run.id }.dispatch().await?;
    }

    Ok(())
}

/// The person the end of `run` is for: whoever wrote the first trigger of its chain, else, for a `Task` that an `Agent`
/// handed over, whoever moved the `Task` last or created it. A `Routine` has none.
pub async fn origin_user_id(run: &Run) -> laravel::Result<Option<i64>> {
    let first = run.cascade_id.unwrap_or(run.id);
    let trigger = RunTrigger::query()
        .filter(RunTrigger::run_id.eq(first))
        .order_by(RunTrigger::id)
        .first()
        .await?;
    if let Some(trigger) = trigger
        && let Some(member_id) = Message::find_or_fail(trigger.message_id).await?.member_id
    {
        return Ok(Some(Member::find_or_fail(member_id).await?.user_id));
    }
    if run.task_entry.is_none() {
        return Ok(None);
    }
    let thread = Channel::find_or_fail(run.channel_id).await?;
    let Some((task, _)) = of_thread(&thread).await? else {
        return Ok(None);
    };
    let Some(member_id) = task.moved_by_member_id else {
        return Ok(None);
    };

    Ok(Some(Member::find_or_fail(member_id).await?.user_id))
}

/// A `Run` the `Member` has not read past: the reply of the `Run` comes after their `ReadMarker` in its conversation.
pub async fn is_unread(run: &Run, member_id: i64) -> laravel::Result<bool> {
    let reply = Message::find_or_fail(run.message_id).await?;
    let marker = ReadMarker::query()
        .filter(ReadMarker::member_id.eq(member_id) & ReadMarker::channel_id.eq(run.channel_id))
        .first()
        .await?;

    Ok(marker.and_then(|marker| marker.last_read_sequence) < Some(reply.sequence))
}

/// The push of the end of a `Run`, decided again now: the origin must still be an active `Member` of the conversation
/// and must not have read the reply. It ignores the `NotificationLevel` and goes through the `DoNotDisturb` gate.
pub async fn notify_run_end(run_id: i64) -> laravel::Result<()> {
    let Some(run) = Run::find(run_id).await?.filter(ends_for_attention) else {
        return Ok(());
    };
    let Some(user_id) = origin_user_id(&run).await? else {
        return Ok(());
    };
    let conversation = Channel::find_or_fail(run.channel_id).await?;
    let root = Channel::find_or_fail(conversation.root_id()).await?;
    let Some(member) = Member::query()
        .filter(
            Member::workspace_id.eq(conversation.workspace_id)
                & Member::user_id.eq(user_id)
                & Member::removed_at.is_null(),
        )
        .first()
        .await?
    else {
        return Ok(());
    };
    let participates = ChannelParticipant::query()
        .filter(ChannelParticipant::channel_id.eq(root.id) & ChannelParticipant::member_id.eq(member.id))
        .exists()
        .await?;
    if !participates || !is_unread(&run, member.id).await? {
        return Ok(());
    }

    let user = User::find_or_fail(user_id).await?;
    let workspace = Workspace::find_or_fail(conversation.workspace_id).await?;
    let direct = match root.kind {
        ConversationKind::Direct => Some(DirectInfo::of(&root).await?),
        ConversationKind::Channel | ConversationKind::Thread => None,
    };
    let place = format!(
        "{} · {}",
        workspace.name,
        conversation_label(&conversation, &root, member.id, direct.as_ref())
    );
    let reply = Message::find_or_fail(run.message_id).await?;
    let agent = Agent::find_or_fail(run.agent_id).await?;
    let outgoing = Outgoing {
        notice: Notice {
            title: end_title(&run, &agent.name),
            body: if user.hide_preview { String::new() } else { place },
            tag: format!("channel-{}", conversation.id),
            url: crate::actions::message_pushes::message_url(&workspace, &root, &conversation, &reply).await?,
            urgent: true,
            at: laravel::now().timestamp(),
        },
        ttl: TTL,
        topic: Some(format!("run-{}", run.id)),
    };

    notify_user(user_id, &outgoing).await
}

fn end_title(run: &Run, agent: &str) -> String {
    match (run.status, run.cause) {
        (RunStatus::Interrupted, _) => format!("@{agent} foi interrompido"),
        (RunStatus::Stopped, _) => format!("@{agent} parou: Budget esgotado"),
        _ => format!("@{agent} falhou"),
    }
}
