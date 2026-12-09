//! "Atenção imediata": what a `Member` must look at now. Nothing here is stored: each item is a question over the
//! `ApprovalRequest`s, `Message`s, `ReadMarker`s, `Run`s and `Budget`s, so it disappears when its cause does.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::actions::approvals;
use crate::actions::budget_alerts::{BudgetWarning, warnings_for};
use crate::actions::mentions::handle_of;
use crate::actions::message_pushes::message_url;
use crate::actions::notification_levels::{effective_level, level_wants};
use crate::actions::read_markers::{unread_counts, unread_mentions};
use crate::actions::run_alerts::unread_ends;
use crate::actions::tasks::{WaitingTask, waiting_in};
use crate::models::{
    Agent, ApprovalPayload, Channel, ChannelParticipant, ConversationKind, DirectInfo, Member, Message, RunCause,
    RunStatus, User, Workspace, conversation_label,
};

/// An item of the list that is not an `ApprovalRequest` or a waiting `Task`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AttentionItem {
    /// Unread `Message`s that mention the `Member`, in one conversation.
    Mention {
        channel_id: i64,
        label: String,
        count: i64,
        url: String,
    },
    /// Unread `Message`s of a `DirectMessage` whose level alerts.
    Direct {
        channel_id: i64,
        label: String,
        count: i64,
        url: String,
    },
    /// A `Run` that failed, lost its process or was cut by the `Budget`, and the `Member` started.
    RunEnd {
        run_id: i64,
        channel_id: i64,
        agent: String,
        status: RunStatus,
        cause: Option<RunCause>,
        label: String,
        url: String,
    },
    Budget(BudgetWarning),
}

/// Everything "Atenção imediata" lists for one `Member` of one `Workspace`.
#[derive(Default)]
pub struct Attention {
    pub approvals: Vec<ApprovalPayload>,
    pub waiting_tasks: Vec<WaitingTask>,
    pub items: Vec<AttentionItem>,
}

impl Attention {
    /// How many entries the list has: the number of the title, of the badge and of the `Workspace` dot.
    pub fn count(&self) -> i64 {
        i64::try_from(self.approvals.len() + self.waiting_tasks.len() + self.items.len()).unwrap_or(i64::MAX)
    }

    pub async fn of(member: &Member, user: &User) -> laravel::Result<Self> {
        let participating = Channel::query()
            .has_where(Channel::participants, ChannelParticipant::member_id.eq(member.id))
            .get()
            .await?;
        let channel_ids: Vec<i64> = participating.iter().map(|channel| channel.id).collect();
        let agent_ids: Vec<i64> = Agent::query()
            .filter(Agent::workspace_id.eq(member.workspace_id))
            .get()
            .await?
            .into_iter()
            .map(|agent| agent.id)
            .collect();
        let channels: Vec<Channel> = participating
            .into_iter()
            .filter(|channel| channel.kind == ConversationKind::Channel)
            .collect();

        let workspace = Workspace::find_or_fail(member.workspace_id).await?;
        let mut items = run_ends(member, &workspace).await?;
        items.extend(warnings_for(member, user).await?.into_iter().map(AttentionItem::Budget));
        items.extend(conversations(member, user, &workspace).await?);

        Ok(Self {
            approvals: approvals::attention(&agent_ids, member, &channel_ids).await?,
            waiting_tasks: waiting_in(&channels).await?,
            items,
        })
    }
}

/// The number of the app badge: what "Atenção imediata" lists for `user`, summed over every `Workspace`.
pub async fn total_of(user: &User) -> laravel::Result<i64> {
    let memberships = Member::query()
        .filter(Member::user_id.eq(user.id) & Member::removed_at.is_null())
        .get()
        .await?;
    let mut total = 0;
    for member in &memberships {
        total += Attention::of(member, user).await?.count();
    }

    Ok(total)
}

async fn run_ends(member: &Member, workspace: &Workspace) -> laravel::Result<Vec<AttentionItem>> {
    let mut items = Vec::new();
    for run in unread_ends(member).await? {
        let conversation = Channel::find_or_fail(run.channel_id).await?;
        let root = Channel::find_or_fail(conversation.root_id()).await?;
        let reply = Message::find_or_fail(run.message_id).await?;
        items.push(AttentionItem::RunEnd {
            run_id: run.id,
            channel_id: conversation.id,
            agent: run.agent_name.clone(),
            status: run.status,
            cause: run.cause,
            label: label_of(&conversation, &root, member).await?,
            url: message_url(workspace, &root, &conversation, &reply).await?,
        });
    }

    Ok(items)
}

/// The unread mentions and `DirectMessage`s that the level of each conversation lets through: a mention alerts at
/// `All` and `Mentions`, a `DirectMessage` at `All` only, and `Nothing` silences both.
async fn conversations(member: &Member, user: &User, workspace: &Workspace) -> laravel::Result<Vec<AttentionItem>> {
    let mentions = unread_mentions(member.id, &handle_of(&user.name, &user.email, member.id)).await?;
    let unread = unread_counts(member.id).await?;
    let ids: BTreeSet<i64> = mentions.keys().chain(unread.keys()).copied().collect();
    let found = Channel::query()
        .filter(Channel::id.is_in(ids.into_iter().collect::<Vec<_>>()))
        .order_by(Channel::id)
        .get()
        .await?;
    let (mut mention_items, mut direct_items) = (Vec::new(), Vec::new());

    for conversation in found {
        let level = effective_level(member, &conversation).await?.level;
        let root = Channel::find_or_fail(conversation.root_id()).await?;
        let direct = conversation.kind == ConversationKind::Direct;
        let unread_count = unread.get(&conversation.id).copied().unwrap_or(0);
        if direct && unread_count > 0 && level_wants(level, false) {
            direct_items.push(AttentionItem::Direct {
                channel_id: conversation.id,
                label: label_of(&conversation, &root, member).await?,
                count: unread_count,
                url: format!("/workspaces/{}/channels/{}", workspace.id, root.id),
            });
        } else if let Some(messages) = mentions.get(&conversation.id)
            && level_wants(level, true)
        {
            let first = Message::find_or_fail(messages[0]).await?;
            mention_items.push(AttentionItem::Mention {
                channel_id: conversation.id,
                label: label_of(&conversation, &root, member).await?,
                count: i64::try_from(messages.len()).unwrap_or(i64::MAX),
                url: message_url(workspace, &root, &conversation, &first).await?,
            });
        }
    }
    mention_items.extend(direct_items);

    Ok(mention_items)
}

async fn label_of(conversation: &Channel, root: &Channel, member: &Member) -> laravel::Result<String> {
    let direct = match root.kind {
        ConversationKind::Direct => Some(DirectInfo::of(root).await?),
        ConversationKind::Channel | ConversationKind::Thread => None,
    };

    Ok(conversation_label(conversation, root, member.id, direct.as_ref()))
}
