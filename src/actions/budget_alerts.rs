//! A `Budget` close to its ceiling or at it. At 80% the people who set the ceiling see an item in "Atenção imediata", with
//! no push; at 100% they see the same item and get one push per window. The item is derived from the usage of the window;
//! the only thing kept is the row that says the push of a window left.

use std::collections::HashMap;

use laravel::db;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::budgets::{of_agent, of_grant};
use crate::actions::push_notifications::{Notice, Outgoing, notify_user};
use crate::jobs::PushBudget;
use crate::models::{
    self, Agent, BudgetScope, BudgetUsage, BudgetWindow, DeviceGrant, Exhaustion, Locale, Member, MemberRole, User,
    Workspace,
};

const WARN_PERCENT: i64 = 80;
const TTL: u32 = 24 * 60 * 60;

/// A `Budget` of the `Workspace` at 80% or more of its ceiling, for someone who sets that ceiling.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BudgetWarning {
    pub scope: BudgetScope,
    /// The `Agent`, or the `Device` of the `DeviceGrant`.
    pub name: String,
    pub used: i64,
    pub limit: i64,
    pub percent: i64,
    pub exhausted: bool,
    pub window: BudgetWindow,
    pub resets_when: String,
    pub url: String,
}

fn percent(usage: &BudgetUsage) -> i64 {
    match usage.limit > 0 {
        true => usage.used * 100 / usage.limit,
        false => 100,
    }
}

/// The warnings `member` sees: the `Budget`s of the `Agent`s for an `Owner` or `Admin`, and those of the `DeviceGrant`s of
/// the `Devices` the `User` owns.
pub async fn warnings_for(member: &Member, user: &User) -> laravel::Result<Vec<BudgetWarning>> {
    let workspace = Workspace::find_or_fail(member.workspace_id).await?;
    let base = format!("/workspaces/{}", workspace.id);
    let mut warnings = Vec::new();

    if member.can_manage_agents() {
        let agents = Agent::query()
            .filter(Agent::workspace_id.eq(workspace.id) & Agent::active())
            .order_by(Agent::name)
            .get()
            .await?;
        for agent in agents {
            if let Some(usage) = of_agent(&agent, &workspace.timezone).await? {
                warnings.extend(warning(
                    BudgetScope::Agent,
                    format!("@{}", agent.name),
                    &usage,
                    format!("{base}/agents/{}", agent.id),
                    (&workspace.timezone, user.language()),
                ));
            }
        }
    }
    let grants = DeviceGrant::query()
        .with(DeviceGrant::device)
        .filter(DeviceGrant::workspace_id.eq(workspace.id) & DeviceGrant::revoked_at.is_null())
        .order_by(DeviceGrant::id)
        .get()
        .await?;
    for grant in grants.iter().filter(|grant| grant.device.user_id == user.id) {
        if let Some(usage) = of_grant(grant, &workspace.timezone).await? {
            warnings.extend(warning(
                BudgetScope::DeviceGrant,
                grant.device.name.clone(),
                &usage,
                format!("{base}/devices"),
                (&workspace.timezone, user.language()),
            ));
        }
    }

    Ok(warnings)
}

fn warning(
    scope: BudgetScope,
    name: String,
    usage: &BudgetUsage,
    url: String,
    (timezone, locale): (&str, Locale),
) -> Option<BudgetWarning> {
    let percent = percent(usage);

    (percent >= WARN_PERCENT).then(|| BudgetWarning {
        scope,
        name,
        used: usage.used,
        limit: usage.limit,
        percent,
        exhausted: usage.used >= usage.limit,
        window: usage.window,
        resets_when: models::resets_when(usage.window, usage.resets_at, timezone, locale),
        url,
    })
}

/// The `Budget` of `exhaustion` is at its ceiling. The first call of a window takes its row and queues the push; every
/// other call, even at once, finds the row and does nothing.
pub async fn announce_exhausted(agent_id: i64, exhaustion: &Exhaustion) -> laravel::Result<()> {
    let agent = Agent::find_or_fail(agent_id).await?;
    let (scope, subject_id) = match (exhaustion.scope, agent.device_grant_id) {
        (BudgetScope::Agent, _) => ("agent", agent.id),
        (BudgetScope::DeviceGrant, Some(grant_id)) => ("device_grant", grant_id),
        // The `Agent` lost its binding after the cut: nobody sets a ceiling on a grant it no longer has.
        (BudgetScope::DeviceGrant, None) => return Ok(()),
    };
    let (ends_at, now): (Timestamp, Timestamp) = (exhaustion.resets_at, laravel::now().into());
    let taken = db::query!(
        "INSERT INTO budget_alerts (scope, subject_id, window_ends_at, created_at, updated_at)
         VALUES ({scope}, {subject_id}, {ends_at}, {now}, {now})
         ON CONFLICT (scope, subject_id, window_ends_at) DO NOTHING
         RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    if taken.is_some() {
        PushBudget {
            agent_id,
            exhaustion: exhaustion.clone(),
        }
        .dispatch()
        .await?;
    }

    Ok(())
}

/// Who sets the ceiling of an `Agent` of the `Workspace`: its `Owner`s and `Admin`s.
async fn agent_setters(workspace_id: i64) -> laravel::Result<Vec<i64>> {
    let setters = Member::query()
        .filter(
            Member::workspace_id.eq(workspace_id)
                & Member::removed_at.is_null()
                & Member::role.is_in([MemberRole::Owner, MemberRole::Admin]),
        )
        .get()
        .await?;

    Ok(setters.into_iter().map(|member| member.user_id).collect())
}

/// Who sets the ceiling of a `DeviceGrant`: the owner of its `Device`, while they are still in the `Workspace`. The
/// `Device` must be loaded.
async fn grant_setter(grant: &DeviceGrant) -> laravel::Result<Vec<i64>> {
    let owner = Member::query()
        .filter(
            Member::workspace_id.eq(grant.workspace_id)
                & Member::user_id.eq(grant.device.user_id)
                & Member::removed_at.is_null(),
        )
        .exists()
        .await?;

    Ok(owner.then_some(grant.device.user_id).into_iter().collect())
}

/// How many `Budget`s reached 100% from `since` to `until` for `user_id`, by `Workspace`: the windows that took their
/// push row then, counted for who sets that ceiling.
pub async fn exhausted_between(user_id: i64, since: Timestamp, until: Timestamp) -> laravel::Result<HashMap<i64, i64>> {
    let rows =
        db::query!("SELECT scope, subject_id FROM budget_alerts WHERE created_at >= {since} AND created_at <= {until}")
            .select_as::<(String, i64)>()
            .await?;
    let mut counts = HashMap::new();
    for (scope, subject_id) in rows {
        let (workspace_id, setters) = match scope.as_str() {
            "agent" => match Agent::find(subject_id).await? {
                Some(agent) => (agent.workspace_id, agent_setters(agent.workspace_id).await?),
                None => continue,
            },
            _ => {
                let grant = DeviceGrant::query()
                    .with(DeviceGrant::device)
                    .filter(DeviceGrant::id.eq(subject_id))
                    .first()
                    .await?;
                match grant {
                    Some(grant) => (grant.workspace_id, grant_setter(&grant).await?),
                    None => continue,
                }
            }
        };
        if setters.contains(&user_id) {
            *counts.entry(workspace_id).or_insert(0) += 1;
        }
    }

    Ok(counts)
}

/// The push of the job: it goes to who sets the ceiling, through the `DoNotDisturb` gate, and ignores the
/// `NotificationLevel`.
pub async fn notify_exhausted(agent_id: i64, exhaustion: &Exhaustion) -> laravel::Result<()> {
    let agent = Agent::find_or_fail(agent_id).await?;
    let workspace = Workspace::find_or_fail(agent.workspace_id).await?;
    let (who, url, user_ids) = match exhaustion.scope {
        BudgetScope::Agent => (
            format!("@{}", agent.name),
            format!("/workspaces/{}/agents/{}", workspace.id, agent.id),
            agent_setters(workspace.id).await?,
        ),
        BudgetScope::DeviceGrant => {
            let Some(grant_id) = agent.device_grant_id else {
                return Ok(());
            };
            let grant = DeviceGrant::query()
                .with(DeviceGrant::device)
                .filter(DeviceGrant::id.eq(grant_id))
                .first_or_fail()
                .await?;
            (
                grant.device.name.clone(),
                format!("/workspaces/{}/devices", workspace.id),
                grant_setter(&grant).await?,
            )
        }
    };
    for user_id in user_ids {
        let user = User::find_or_fail(user_id).await?;
        let locale = user.language();
        let back = models::resets_when(exhaustion.window, exhaustion.resets_at, &exhaustion.timezone, locale);
        let counted = format!(
            "{} / {}",
            models::thousands(exhaustion.used, locale),
            models::thousands(exhaustion.limit, locale)
        );
        let (title, body) = match (user.hide_preview, exhaustion.scope, locale) {
            (true, _, Locale::PtBr) => ("Budget esgotado".to_owned(), String::new()),
            (true, _, Locale::En) => ("Budget exhausted".to_owned(), String::new()),
            (false, BudgetScope::Agent, Locale::PtBr) => (
                format!("{who} atingiu o Budget"),
                format!("{} · {counted} · volta {back}", workspace.name),
            ),
            (false, BudgetScope::Agent, Locale::En) => (
                format!("{who} reached the Budget"),
                format!("{} · {counted} · back {back}", workspace.name),
            ),
            (false, BudgetScope::DeviceGrant, Locale::PtBr) => (
                format!("{who} atingiu o Budget do Device"),
                format!("{} · {counted} · volta {back}", workspace.name),
            ),
            (false, BudgetScope::DeviceGrant, Locale::En) => (
                format!("{who} reached the Device Budget"),
                format!("{} · {counted} · back {back}", workspace.name),
            ),
        };
        let outgoing = Outgoing {
            notice: Notice {
                title,
                body,
                tag: format!("budget-{}", agent.id),
                url: url.clone(),
                urgent: true,
                at: laravel::now().timestamp(),
                actions: Vec::new(),
                decision_url: None,
            },
            ttl: TTL,
            topic: Some(format!("budget-{}", agent.id)),
        };
        notify_user(user_id, &outgoing).await?;
    }

    Ok(())
}
