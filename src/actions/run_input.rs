use laravel::model::Relation as _;

use crate::actions::runs::joined_text;
use crate::models::{AgentSession, Channel, Member, Message, Run, RunTrigger};

const DELTA_LIMIT: u64 = 50;

/// The text that `run.start` carries and the highest `sequence` it includes. It holds the `Message`s of the `Channel`
/// after `session.last_sequence`, then the `Message`s that mention the `Agent`.
pub async fn build(run: &Run, session: &AgentSession) -> laravel::Result<(String, i64)> {
    let channel = Channel::find_or_fail(run.channel_id).await?;
    let trigger_ids: Vec<i64> = RunTrigger::query()
        .filter(RunTrigger::run_id.eq(run.id))
        .get()
        .await?
        .into_iter()
        .map(|trigger| trigger.message_id)
        .collect();
    let triggers = Message::query()
        .with((Message::member.with(Member::user), Message::agent, Message::run))
        .filter(Message::id.is_in(&trigger_ids))
        .order_by(Message::sequence)
        .get()
        .await?;

    let unread = Message::query().filter(
        Message::channel_id.eq(run.channel_id)
            & Message::sequence.gt(session.last_sequence)
            & Message::id.is_not_in(&trigger_ids)
            & (Message::agent_id.is_null() | Message::agent_id.ne(run.agent_id)),
    );
    let total = unread.clone().count().await?;
    let mut delta = unread
        .with((Message::member.with(Member::user), Message::agent, Message::run))
        .order_by(Message::sequence.desc())
        .limit(DELTA_LIMIT)
        .get()
        .await?;
    delta.reverse();

    let mut text = format!(
        "You are @{agent} in the Regents channel #{name}. Members and other agents talk there.\n\
         Answer the messages that mention you. Your final text is posted in the channel as your reply.\n\n",
        agent = run.agent_name,
        name = channel.name,
    );
    if !delta.is_empty() {
        text.push_str(&format!("## Earlier messages in #{}\n", channel.name));
        if total > DELTA_LIMIT {
            text.push_str(&format!("({} older messages were omitted.)\n", total - DELTA_LIMIT));
        }
        let entries: Vec<String> = delta.iter().map(entry).collect();
        text.push_str(&format!("\n{}\n\n", entries.join("\n\n")));
    }
    let sections: Vec<String> = triggers.iter().map(entry).collect();
    text.push_str(&format!("## Messages that mention you\n\n{}", sections.join("\n\n")));

    let sequence = triggers
        .iter()
        .chain(&delta)
        .map(|message| message.sequence)
        .max()
        .unwrap_or(0);

    Ok((text, sequence))
}

/// A `Message` with its author. An `Agent` author shows the text of its projection, and a mark while its `Run` is active.
fn entry(message: &Message) -> String {
    let (name, kind) = match (message.member.as_ref(), message.agent.as_ref()) {
        (Some(member), _) => (member.user.name.as_str(), "member"),
        (None, Some(agent)) => (agent.name.as_str(), "agent"),
        (None, None) => unreachable!("messages_one_author gives every message an author"),
    };
    let run = message.run.as_ref();
    let mark = if run.is_some_and(|run| !run.status.is_terminal()) {
        " [em execução]"
    } else {
        ""
    };
    let body = match run {
        Some(run) => joined_text(&run.parts.0),
        None => message.body.clone(),
    };
    let header = format!("### {name}{mark} ({kind}) at {}", message.created_at);

    if body.is_empty() {
        header
    } else {
        format!("{header}\n{body}")
    }
}
