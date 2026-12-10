use laravel::db::{self, Json};
use laravel::model::update;
use regents_protocol::run::Part;
use serde_json::json;

use crate::actions::attachments::{self, discard};
use crate::actions::audit_events::{self, Subject};
use crate::actions::messages::{lock, recipient_user_ids};
use crate::actions::runs::stop_without_trigger;
use crate::events::MessageUpdated;
use crate::models::{
    Agent, Attachment, AuditSubject, Channel, Member, Message, MessageChange, ProjectedPart, Run, User,
};

/// Replaces the text of a `Message` that its author wrote and marks it edited. A mention in the new text is only text:
/// nothing here queues a `Run`, a push or an item of attention. `None` when the `Message` was deleted meanwhile.
pub async fn edit(message_id: i64, body: &str) -> laravel::Result<Option<MessageChange>> {
    db::transaction(async |tx| {
        let Some(mut message) = locked(message_id).await? else {
            return Ok(None);
        };
        if message.deleted_at.is_some() {
            return Ok(None);
        }

        update!(message {
            body: body,
            edited_at: laravel::now()
        })
        .await?;
        let attachments = Attachment::payloads_of(&[message.id])
            .await?
            .remove(&message.id)
            .unwrap_or_default();
        forget_in_runs(message.id, EDITED).await?;
        let change = MessageChange::of(&message, attachments);
        let updated = announcement(&message, &change).await?;
        tx.after_commit(|| async move { updated.dispatch().await }).await?;

        Ok(Some(change))
    })
    .await
}

/// Deletes a `Message` for real: no text, no file names, no `Attachment` row or file, and a `deleted_at` that makes the
/// page show only "Mensagem apagada" with its author and date. The `Thread` anchored in it stays. A `Queued` `Run` that
/// only it triggered stops. Deleting again changes nothing and announces nothing. Deleting another author's `Message` is
/// a moderation, and it writes an `AuditEvent` with the author's name, the `Channel` and the date, and no text.
pub async fn delete(actor: &User, by: &Member, message_id: i64) -> laravel::Result<MessageChange> {
    db::transaction(async |tx| {
        let conversation = Channel::find_or_fail(Message::find_or_fail(message_id).await?.channel_id).await?;
        // The order of the publishers: the root, then the `Thread`, then what they trigger.
        lock(conversation.root_id()).await?;
        if conversation.id != conversation.root_id() {
            lock(conversation.id).await?;
        }
        let mut message = locked(message_id).await?.expect("the Message was just read");
        if message.deleted_at.is_some() {
            return Ok(MessageChange::of(&message, Vec::new()));
        }

        let paths = attachments::detach(message.id).await?;
        let moderated = message.member_id != Some(by.id);
        let author = author_name(&message).await?;
        update!(message {
            body: "",
            file_names: "",
            deleted_at: laravel::now(),
            deleted_by: by.id
        })
        .await?;
        if moderated {
            let root = Channel::find_or_fail(conversation.root_id()).await?;
            // A `DirectMessage` has no name.
            let root_name = Some(&root.name).filter(|name| !name.is_empty());
            audit_events::removed(
                actor,
                Subject::new(
                    Some(conversation.workspace_id),
                    AuditSubject::Message,
                    message.id,
                    &author,
                ),
                json!({ "channel": root_name, "channel_id": root.id, "sent_at": message.created_at }),
            )
            .await?;
        }
        db::query!(tx, "UPDATE messages SET mentions = '{{}}' WHERE id = {message_id}")
            .statement()
            .await?;
        stop_without_trigger(message.id).await?;
        forget_in_runs(message.id, DELETED).await?;
        forget_reply(message.id).await?;
        let change = MessageChange::of(&message, Vec::new());
        let updated = announcement(&message, &change).await?;
        tx.after_commit(|| async move {
            discard(paths).await;
            updated.dispatch().await
        })
        .await?;

        Ok(change)
    })
    .await
}

/// The name of whoever wrote the `Message`: a `Member`'s user, or an `Agent`.
async fn author_name(message: &Message) -> laravel::Result<String> {
    match (message.member_id, message.agent_id) {
        (Some(member_id), _) => {
            let member = Member::find_or_fail(member_id).await?;

            Ok(User::find_or_fail(member.user_id).await?.name)
        }
        (None, Some(agent_id)) => Ok(Agent::find_or_fail(agent_id).await?.name),
        (None, None) => Ok(String::new()),
    }
}

async fn locked(message_id: i64) -> laravel::Result<Option<Message>> {
    Message::query()
        .filter(Message::id.eq(message_id))
        .lock_for_update()
        .first()
        .await
}

async fn announcement(message: &Message, change: &MessageChange) -> laravel::Result<MessageUpdated> {
    let channel = Channel::find_or_fail(message.channel_id).await?;

    Ok(MessageUpdated {
        workspace_id: channel.workspace_id,
        payload: change.clone(),
        recipient_user_ids: recipient_user_ids(channel.id).await?,
    })
}

/// The `Run` that wrote the deleted `Message` keeps none of it: its parts are what the `Agent` said, and its error and
/// `stderr` can quote it. A `Running` one clears them again on each save, see `runs::save`.
// shortcut: the events of a `Running` `Run` still stream to the open pages until it ends; upgrade by stopping it here.
async fn forget_reply(message_id: i64) -> laravel::Result<()> {
    let runs = Run::query()
        .filter(Run::message_id.eq(message_id))
        .lock_for_update()
        .get()
        .await?;
    for mut run in runs {
        update!(run {
            parts: Json(Vec::<ProjectedPart>::new()),
            error: None::<String>,
            stderr: None::<String>,
        })
        .await?;
    }

    Ok(())
}

const DELETED: &str = "(message deleted)";
const EDITED: &str = "(message edited later: read it again for the current text)";

/// The `Run`s that kept the text of the `Message` in a tool output (`read_messages`, `search_messages`) lose it, so its
/// "Detalhes do `Run`" never shows an old version. A `Running` one also forgets it when it saves: see [`forget_deleted`].
async fn forget_in_runs(message_id: i64, note: &str) -> laravel::Result<()> {
    let marker = marker(message_id);
    let ids: Vec<i64> = db::query!("SELECT id FROM runs WHERE strpos(parts::text, {marker}) > 0")
        .select_as::<(i64,)>()
        .await?
        .into_iter()
        .map(|(id,)| id)
        .collect();
    let runs = Run::query().filter(Run::id.is_in(&ids)).lock_for_update().get().await?;
    for mut run in runs {
        let mut parts = run.parts.0.clone();
        if forget(&mut parts, message_id, note) {
            update!(run { parts: Json(parts) }).await?;
        }
    }

    Ok(())
}

/// Forgets in `parts` the lines of every deleted `Message` they quote: the projection of a `Running` `Run` is in
/// memory and would write the text back.
// shortcut: an edit during a `Running` `Run` that already read the old text comes back on its next save; only a delete
// is a secret to remove. Upgrade if the old version of an edit must leave a live `Run` too.
pub(crate) async fn forget_deleted(parts: &mut [ProjectedPart]) -> laravel::Result<()> {
    let quoted: Vec<i64> = parts.iter().filter_map(output).flat_map(quoted_ids).collect();
    if quoted.is_empty() {
        return Ok(());
    }
    let deleted = Message::query()
        .filter(Message::id.is_in(&quoted) & Message::deleted_at.is_not_null())
        .get()
        .await?;
    for message in deleted {
        forget(parts, message.id, DELETED);
    }

    Ok(())
}

fn marker(message_id: i64) -> String {
    format!("[id {message_id} ·")
}

fn output(projected: &ProjectedPart) -> Option<&str> {
    match &projected.part {
        Part::Tool {
            output: Some(output), ..
        } => Some(output),
        _ => None,
    }
}

/// The ids of the `[id N · …]` lines of a tool output.
fn quoted_ids(output: &str) -> Vec<i64> {
    output
        .lines()
        .filter_map(|line| line.strip_prefix("[id ")?.split_once(" ·")?.0.parse().ok())
        .collect()
}

/// Keeps the head `[id N · …]` of each line of the `Message` and puts `note` in place of its author, text and files,
/// up to the next line of another `Message`. `true` when something changed.
fn forget(parts: &mut [ProjectedPart], message_id: i64, note: &str) -> bool {
    let marker = marker(message_id);
    let mut changed = false;
    for projected in parts {
        let Part::Tool {
            output: Some(output), ..
        } = &mut projected.part
        else {
            continue;
        };
        let mut lines = Vec::new();
        let mut skipping = false;
        for line in output.split('\n') {
            if line.starts_with(&marker) {
                let head = line.find("] ").map_or(line, |end| &line[..=end]);
                lines.push(format!("{head} {note}"));
                skipping = true;
                changed = true;
            } else if !skipping || line.starts_with("[id ") || line.starts_with("More results:") {
                // shortcut: a text that itself holds a line starting with "[id " ends the cut there; rare, and only its
                // own author wrote that tail.
                skipping = false;
                lines.push(line.to_owned());
            }
        }
        *output = lines.join("\n");
    }

    changed
}
