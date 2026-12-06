use laravel::model::Relation as _;

use crate::models::{Channel, Member, Message, Run, RunTrigger};

/// The text that `run.start` carries and the highest `sequence` it includes.
pub async fn build(run: &Run) -> laravel::Result<(String, i64)> {
    let channel = Channel::find_or_fail(run.channel_id).await?;
    let trigger_ids: Vec<i64> = RunTrigger::query()
        .filter(RunTrigger::run_id.eq(run.id))
        .get()
        .await?
        .into_iter()
        .map(|trigger| trigger.message_id)
        .collect();
    let messages = Message::query()
        .with((Message::member.with(Member::user), Message::agent))
        .filter(Message::id.is_in(&trigger_ids))
        .order_by(Message::sequence)
        .get()
        .await?;

    let sections: Vec<String> = messages.iter().map(section).collect();
    let text = format!(
        "You are @{agent} in the Regents channel #{channel}. Members and other agents talk there.\n\
         Answer the messages that mention you. Your final text is posted in the channel as your reply.\n\n\
         ## Messages that mention you\n\n{sections}",
        agent = run.agent_name,
        channel = channel.name,
        sections = sections.join("\n\n"),
    );
    let sequence = messages.iter().map(|message| message.sequence).max().unwrap_or(0);

    Ok((text, sequence))
}

fn section(message: &Message) -> String {
    let (name, kind) = match (message.member.as_ref(), message.agent.as_ref()) {
        (Some(member), _) => (member.user.name.as_str(), "member"),
        (None, Some(agent)) => (agent.name.as_str(), "agent"),
        (None, None) => unreachable!("messages_one_author gives every message an author"),
    };

    format!("### {name} ({kind}) at {}\n{}", message.created_at, message.body)
}
