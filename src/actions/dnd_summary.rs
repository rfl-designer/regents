//! What arrived while the `DoNotDisturb` held. Nothing here is stored: the period that ended comes from the settings of
//! the `User`, and each count is a question over the rows that already exist.

use std::collections::{BTreeMap, HashMap, HashSet};

use laravel::db;
use laravel::time::{Timestamp, ToSpan};
use serde::Serialize;

use crate::actions::budget_alerts::exhausted_between;
use crate::actions::mentions::handle_of;
use crate::actions::notification_levels::{effective_level, level_wants};
use crate::actions::push_notifications::approval_recipients;
use crate::actions::run_alerts::unread_ends_between;
use crate::models::{
    ApprovalContext, ApprovalRequest, ApprovalState, Channel, ChannelParticipant, ConversationKind, Member, Run, User,
};

/// A manual period keeps no start, so the summary reads this far back from its end.
const MANUAL_LOOKBACK_HOURS: i64 = 24;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub approvals: i64,
    pub approvals_pending: i64,
    pub approvals_expired: i64,
    pub approvals_decided: i64,
    pub mentions: i64,
    pub direct_messages: i64,
    pub run_failures: i64,
    pub budgets: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WorkspaceCounts {
    pub workspace_id: i64,
    pub name: String,
    #[serde(flatten)]
    pub counts: Counts,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DndSummary {
    pub from: Option<Timestamp>,
    pub to: Timestamp,
    pub timezone: String,
    pub totals: Counts,
    pub workspaces: Vec<WorkspaceCounts>,
}

impl Counts {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn add(&mut self, other: &Self) {
        self.approvals += other.approvals;
        self.approvals_pending += other.approvals_pending;
        self.approvals_expired += other.approvals_expired;
        self.approvals_decided += other.approvals_decided;
        self.mentions += other.mentions;
        self.direct_messages += other.direct_messages;
        self.run_failures += other.run_failures;
        self.budgets += other.budgets;
    }
}

/// What the `User` missed in the last `DoNotDisturb` period that ended, in every `Workspace` they are in now. It
/// counts only what a push would have reached them with: the access of now, the `NotificationLevel` of now, and for a
/// `Message` or a `Run` what they have not read. It is null when no period ended in 24 hours, when one holds now, and
/// when nothing arrived.
pub async fn of(user: &User, timezone: String) -> laravel::Result<Option<DndSummary>> {
    let now = laravel::now().timestamp();
    let Some(period) = user.do_not_disturb(timezone.clone()).last_ended(now) else {
        return Ok(None);
    };
    let since = period.from.unwrap_or(period.to - MANUAL_LOOKBACK_HOURS.hours());
    let members = Member::query()
        .with(Member::workspace)
        .filter(Member::user_id.eq(user.id) & Member::removed_at.is_null())
        .order_by(Member::workspace_id)
        .get()
        .await?;
    let mut counts: BTreeMap<i64, Counts> = members
        .iter()
        .map(|member| (member.workspace_id, Counts::default()))
        .collect();

    count_approvals(user, &members, (since, period.to), &mut counts).await?;
    count_messages(user, &members, (since, period.to), &mut counts).await?;
    for member in &members {
        let ends = unread_ends_between(member, since, period.to).await?;
        counts.entry(member.workspace_id).or_default().run_failures = i64::try_from(ends.len()).unwrap_or(i64::MAX);
    }
    for (workspace_id, budgets) in exhausted_between(user.id, since, period.to).await? {
        if let Some(entry) = counts.get_mut(&workspace_id) {
            entry.budgets = budgets;
        }
    }

    let mut totals = Counts::default();
    let mut workspaces = Vec::new();
    for member in &members {
        let counts = counts.remove(&member.workspace_id).unwrap_or_default();
        if !counts.is_empty() {
            totals.add(&counts);
            workspaces.push(WorkspaceCounts {
                workspace_id: member.workspace_id,
                name: member.workspace.name.clone(),
                counts,
            });
        }
    }

    Ok((!workspaces.is_empty()).then_some(DndSummary {
        from: period.from,
        to: period.to,
        timezone,
        totals,
        workspaces,
    }))
}

/// The requests created in the period that a push would have gone to the `User` for: the same recipients as the push
/// and the same right to decide.
async fn count_approvals(
    user: &User,
    members: &[Member],
    (since, until): (Timestamp, Timestamp),
    counts: &mut BTreeMap<i64, Counts>,
) -> laravel::Result<()> {
    let approvals = ApprovalRequest::query()
        .with(ApprovalRequest::run)
        .filter(ApprovalRequest::created_at.ge(since) & ApprovalRequest::created_at.le(until))
        .order_by(ApprovalRequest::id)
        .get()
        .await?;
    if approvals.is_empty() {
        return Ok(());
    }
    let runs: Vec<&Run> = approvals.iter().map(|approval| &*approval.run).collect();
    let contexts = ApprovalContext::of_runs(&runs).await?;
    let participations: HashSet<(i64, i64)> = ChannelParticipant::query()
        .filter(ChannelParticipant::member_id.is_in(members.iter().map(|member| member.id).collect::<Vec<_>>()))
        .get()
        .await?
        .into_iter()
        .map(|participant| (participant.member_id, participant.channel_id))
        .collect();
    let now = laravel::now().timestamp();

    for approval in &approvals {
        let context = &contexts[&approval.run_id];
        let Some(member) = members
            .iter()
            .find(|member| member.workspace_id == context.channel.workspace_id)
        else {
            continue;
        };
        let participates = participations.contains(&(member.id, context.channel.id));
        if !approval_recipients(&approval.run, context).await?.contains(&user.id)
            || !context.decides(user.id, participates)
        {
            continue;
        }
        let entry = counts.entry(member.workspace_id).or_default();
        entry.approvals += 1;
        match approval.state {
            ApprovalState::Pending if approval.expires_at > now => entry.approvals_pending += 1,
            ApprovalState::Pending | ApprovalState::Expired => entry.approvals_expired += 1,
            ApprovalState::Approved | ApprovalState::Rejected => entry.approvals_decided += 1,
            ApprovalState::Cancelled => {}
        }
    }

    Ok(())
}

/// The unread `Message`s of the period in the conversations the `User` is in, through the rule of "Atenção imediata": a
/// mention counts at `All` and `Mentions`, a `DirectMessage` at `All`, and `Nothing` silences both.
async fn count_messages(
    user: &User,
    members: &[Member],
    (since, until): (Timestamp, Timestamp),
    counts: &mut BTreeMap<i64, Counts>,
) -> laravel::Result<()> {
    let user_id = user.id;
    let rows = db::query!(
        "SELECT messages.channel_id, members.id, array_to_string(messages.mentions, ' ') FROM messages
         JOIN channels ON channels.id = messages.channel_id
         JOIN members ON members.workspace_id = channels.workspace_id
             AND members.user_id = {user_id} AND members.removed_at IS NULL
         JOIN channel_participants ON channel_participants.channel_id = coalesce(channels.root_channel_id, channels.id)
             AND channel_participants.member_id = members.id
         LEFT JOIN read_markers ON read_markers.channel_id = messages.channel_id
             AND read_markers.member_id = members.id
         WHERE messages.created_at >= {since} AND messages.created_at <= {until}
           AND messages.member_id IS DISTINCT FROM members.id
           AND (messages.member_id IS NOT NULL OR messages.agent_id IS NOT NULL OR messages.routine_id IS NOT NULL)
           AND btrim(messages.body) <> ''
           AND messages.sequence > coalesce(read_markers.last_read_sequence, 0)"
    )
    .select_as::<(i64, i64, String)>()
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let channels: HashMap<i64, Channel> = Channel::query()
        .filter(
            Channel::id.is_in(
                rows.iter()
                    .map(|row| row.0)
                    .collect::<HashSet<_>>()
                    .into_iter()
                    .collect::<Vec<_>>(),
            ),
        )
        .get()
        .await?
        .into_iter()
        .map(|channel| (channel.id, channel))
        .collect();
    let mut levels = HashMap::new();

    for (channel_id, member_id, body) in rows {
        let (conversation, Some(member)) = (
            &channels[&channel_id],
            members.iter().find(|member| member.id == member_id),
        ) else {
            continue;
        };
        let level = match levels.get(&(member_id, channel_id)) {
            Some(level) => *level,
            None => {
                let level = effective_level(member, conversation).await?.level;
                levels.insert((member_id, channel_id), level);
                level
            }
        };
        let entry = counts.entry(member.workspace_id).or_default();
        if conversation.kind == ConversationKind::Direct && level_wants(level, false) {
            entry.direct_messages += 1;
        } else if body
            .split(' ')
            .any(|name| name == handle_of(&user.name, &user.email, member_id))
            && level_wants(level, true)
        {
            entry.mentions += 1;
        }
    }

    Ok(())
}
