use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use futures_util::future::join_all;
use laravel::db;
use laravel::model::update;
use laravel::time::{Timestamp, ToSpan};
use regents_protocol::run::ApprovalAction;
use serde::Serialize;

use crate::actions::attention;
use crate::actions::messages::recipient_user_ids;
use crate::actions::run_alerts::origin_user_id;
use crate::features::Features;
use crate::jobs::PushApproval;
use crate::models::{
    ApprovalContext, ApprovalPayload, ApprovalRequest, ApprovalState, Locale, Member, PushSubscription, Run, User,
    VapidSecret, Workspace,
};
use crate::services::web_push::{Delivery, Push, Receiver, VapidKey, send};

const MAX_SUBSCRIPTIONS: i64 = 20;
const APPROVAL_TTL: u32 = 30 * 60;
const CONFIRMATION_TTL: u32 = 5 * 60;
const REMINDER_MINUTES: i64 = 10;
const PREVIEW_LETTERS: usize = 100;
const WHERE_LETTERS: usize = 80;
const SUBJECT_FALLBACK: &str = "mailto:regents@localhost";

/// What the service worker of the browser reads (`public/sw.js`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Notice {
    pub title: String,
    pub body: String,
    pub tag: String,
    pub url: String,
    pub urgent: bool,
    pub at: Timestamp,
    /// The buttons of the notification, only where the system shows them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<NoticeAction>,
    /// Where the service worker posts the decision of a button. The session cookie authorizes it; no token travels here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NoticeAction {
    pub action: &'static str,
    pub title: &'static str,
}

/// A `Notice` and how the push service keeps it while the browser is away.
pub struct Outgoing {
    pub notice: Notice,
    pub ttl: u32,
    pub topic: Option<String>,
}

/// The one gate of every push: a `User` inside the `DoNotDisturb` gets no request to any push service, and what falls
/// inside the period is not kept to send later.
pub async fn may_push(user: &User) -> laravel::Result<bool> {
    let timezone = user.effective_timezone().await?;

    Ok(!user.do_not_disturb(timezone).holds(laravel::now().timestamp()))
}

fn failure(error: impl ToString) -> laravel::Error {
    laravel::Error::msg(error.to_string())
}

/// The key the server signs its pushes with. The first call makes and keeps it; the unique row makes two first calls
/// at once agree on one key.
pub async fn vapid_key() -> laravel::Result<VapidKey> {
    let secret = match VapidSecret::query().first().await? {
        Some(secret) => secret,
        None => {
            let pkcs8 = laravel::crypt::encrypt_string(&STANDARD.encode(VapidKey::generate_pkcs8().map_err(failure)?))?;
            let now: Timestamp = laravel::now().into();
            db::query!(
                "INSERT INTO vapid_secrets (singleton, pkcs8, created_at, updated_at)
                 VALUES (true, {pkcs8}, {now}, {now})
                 ON CONFLICT (singleton) DO NOTHING"
            )
            .statement()
            .await?;

            VapidSecret::query().first_or_fail().await?
        }
    };

    VapidKey::from_pkcs8(&STANDARD.decode(secret.pkcs8.as_str()).map_err(failure)?).map_err(failure)
}

fn subject() -> String {
    let url = &laravel::config().app.url;

    match url.starts_with("https://") {
        true => url.clone(),
        false => SUBJECT_FALLBACK.to_owned(),
    }
}

/// The browser subscribes for `user`. The same endpoint twice leaves one row, now the `user`'s; the 21st browser of a
/// `User` pushes the oldest out.
pub async fn subscribe(
    user: &User,
    endpoint: &str,
    p256dh: &str,
    auth: &str,
    browser: &str,
) -> laravel::Result<PushSubscription> {
    let user_id = user.id;
    let limit = MAX_SUBSCRIPTIONS;
    let now: Timestamp = laravel::now().into();
    let id = db::transaction(async |tx| {
        let id = db::query!(
            tx,
            "INSERT INTO push_subscriptions (user_id, endpoint, p256dh, auth, browser, created_at, updated_at)
             VALUES ({user_id}, {endpoint}, {p256dh}, {auth}, {browser}, {now}, {now})
             ON CONFLICT (endpoint) DO UPDATE SET
                created_at = CASE WHEN push_subscriptions.user_id = EXCLUDED.user_id
                                  THEN push_subscriptions.created_at ELSE EXCLUDED.created_at END,
                last_success_at = CASE WHEN push_subscriptions.user_id = EXCLUDED.user_id
                                       THEN push_subscriptions.last_success_at ELSE NULL END,
                user_id = EXCLUDED.user_id, p256dh = EXCLUDED.p256dh, auth = EXCLUDED.auth,
                browser = EXCLUDED.browser, updated_at = EXCLUDED.updated_at
             RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| failure("the subscription was not saved"))?;
        db::query!(
            tx,
            "DELETE FROM push_subscriptions
             WHERE user_id = {user_id} AND id NOT IN (
                SELECT id FROM push_subscriptions WHERE user_id = {user_id}
                ORDER BY created_at DESC, id DESC LIMIT {limit})"
        )
        .statement()
        .await?;

        Ok(id)
    })
    .await?;

    PushSubscription::find_or_fail(id).await
}

/// The browsers of `user_id`, the oldest first.
pub async fn subscriptions_of(user_id: i64) -> laravel::Result<Vec<PushSubscription>> {
    PushSubscription::query()
        .filter(PushSubscription::user_id.eq(user_id))
        .order_by(PushSubscription::created_at)
        .order_by(PushSubscription::id)
        .get()
        .await
}

/// Sends `outgoing` to the browsers of `user_id` at the same time, so a dead one costs 10 s once, not 10 s each. A subscription that is gone leaves the list; a push service that
/// fails, or does not answer in 10 s, only leaves a log: the attention inside the app stays.
pub async fn notify_user(user_id: i64, outgoing: &Outgoing) -> laravel::Result<()> {
    let Some(user) = User::find(user_id).await? else {
        return Ok(());
    };
    let subscriptions = subscriptions_of(user_id).await?;

    send_to(&user, subscriptions, outgoing).await
}

/// The first push of a new browser, so the person sees that it works. It goes to that browser only and says nothing of
/// any conversation.
pub async fn confirm_subscription(subscription_id: i64) -> laravel::Result<()> {
    let Some(subscription) = PushSubscription::find(subscription_id).await? else {
        return Ok(());
    };
    let user = User::find_or_fail(subscription.user_id).await?;
    let outgoing = Outgoing {
        notice: Notice {
            title: "Regents".to_owned(),
            body: match user.language() {
                Locale::PtBr => "As notificações estão ligadas neste navegador.",
                Locale::En => "Notifications are on in this browser.",
            }
            .to_owned(),
            tag: "push-enabled".to_owned(),
            url: "/".to_owned(),
            urgent: false,
            at: laravel::now().timestamp(),
            actions: Vec::new(),
            decision_url: None,
        },
        ttl: CONFIRMATION_TTL,
        topic: None,
    };

    send_to(&user, vec![subscription], &outgoing).await
}

async fn send_to(user: &User, subscriptions: Vec<PushSubscription>, outgoing: &Outgoing) -> laravel::Result<()> {
    if !may_push(user).await? || subscriptions.is_empty() {
        return Ok(());
    }
    let key = vapid_key().await?;
    let subject = subject();
    let mut payload = serde_json::to_value(&outgoing.notice).map_err(failure)?;
    payload["attention_total"] = attention::total_of(user).await?.into();
    let payload = serde_json::to_vec(&payload).map_err(failure)?;

    let sends = subscriptions.into_iter().map(async |subscription| {
        let delivery = deliver(&subscription, &payload, outgoing, &key, &subject).await;
        (subscription, delivery)
    });
    for (subscription, delivery) in join_all(sends).await {
        match delivery {
            Err(error) => tracing::warn!(subscription = subscription.id, %error, "a push could not be sent"),
            Ok(Delivery::Accepted) => {
                let mut subscription = subscription;
                update!(subscription {
                    last_success_at: laravel::now()
                })
                .await?;
            }
            Ok(Delivery::Gone) => {
                PushSubscription::query()
                    .filter(PushSubscription::id.eq(subscription.id))
                    .delete()
                    .await?;
            }
            Ok(Delivery::Failed(_)) => {}
        }
    }

    Ok(())
}

async fn deliver(
    subscription: &PushSubscription,
    payload: &[u8],
    outgoing: &Outgoing,
    key: &VapidKey,
    subject: &str,
) -> laravel::Result<Delivery> {
    let decode = |text: &str| URL_SAFE_NO_PAD.decode(text).map_err(failure);
    let (p256dh, auth) = (decode(&subscription.p256dh)?, decode(&subscription.auth)?);
    let push = Push {
        endpoint: &subscription.endpoint,
        receiver: Receiver {
            p256dh: &p256dh,
            auth: &auth,
        },
        payload,
        ttl: outgoing.ttl,
        urgent: outgoing.notice.urgent,
        topic: outgoing.topic.as_deref(),
    };

    send(&push, key, subject).await
}

/// Who a request of `run` goes to: the owner of the `Device` and, with the lock of the `DeviceGrant` off, the person
/// who started the `Run`.
pub async fn approval_recipients(run: &Run, context: &ApprovalContext) -> laravel::Result<Vec<i64>> {
    let mut users = vec![context.owner_user_id];
    if !context.grant.approvals_locked
        && let Some(origin) = origin_user_id(run).await?
        && origin != context.owner_user_id
    {
        users.push(origin);
    }

    Ok(users)
}

/// The `Pending` request goes to the people who decide it: the owner of the `Device` and, with the lock of the
/// `DeviceGrant` off, the person who started the `Run`. Access is read now: a `Member` who left, or who no longer
/// decides, gets nothing. The reminder of the last minutes is the same push: its body counts the minutes left.
pub async fn notify_approval(approval_id: i64) -> laravel::Result<()> {
    let Some(approval) = ApprovalRequest::find(approval_id).await? else {
        return Ok(());
    };
    let now = laravel::now().timestamp();
    if approval.state != ApprovalState::Pending || approval.expires_at <= now {
        return Ok(());
    }
    let run = Run::find_or_fail(approval.run_id).await?;
    let context = ApprovalContext::of_run(&run).await?;
    let workspace = Workspace::find_or_fail(context.channel.workspace_id).await?;

    let users = approval_recipients(&run, &context).await?;
    let participants = recipient_user_ids(context.channel.id).await?;
    for user_id in users {
        let member = Member::query()
            .filter(Member::workspace_id.eq(workspace.id) & Member::user_id.eq(user_id) & Member::removed_at.is_null())
            .first()
            .await?;
        let Some(member) = member else {
            continue;
        };
        let participates = participants.contains(&user_id);
        let payload = ApprovalPayload::for_viewer(&approval, &context, user_id, member.id, participates);
        if payload.can_decide {
            let user = User::find_or_fail(user_id).await?;
            let outgoing = approval_outgoing(&payload, &workspace, participates, user.hide_preview, user.language());
            notify_user(user_id, &outgoing).await?;
        }
    }

    Ok(())
}

/// The push of one `ApprovalRequest` for one viewer. A viewer outside the `Channel` opens the request in the drawer
/// of the `Workspace`; a viewer inside opens the conversation at the card. With `hide_preview` the text names only the
/// `Agent`: no command, `Workspace` or conversation. The buttons come only when the text shows the whole action: a
/// command of one line, not cut, with the preview on; a tap must never approve what the `User` did not read.
fn approval_outgoing(
    payload: &ApprovalPayload,
    workspace: &Workspace,
    participates: bool,
    hide_preview: bool,
    locale: Locale,
) -> Outgoing {
    let minutes = ((payload.expires_at.as_second() - laravel::now().timestamp().as_second() + 59) / 60).max(1);
    let pt = locale == Locale::PtBr;
    let doing = match &payload.action {
        ApprovalAction::Command { command } if pt => format!("rodar {}", first_line(command)),
        ApprovalAction::Command { command } => format!("run {}", first_line(command)),
        ApprovalAction::Edit { path, .. } if pt => format!("editar {path}"),
        ApprovalAction::Edit { path, .. } => format!("edit {path}"),
        ApprovalAction::Tool { name, .. } if pt => format!("rodar {name}"),
        ApprovalAction::Tool { name, .. } => format!("run {name}"),
        ApprovalAction::Unknown if pt => "usar uma ferramenta".to_owned(),
        ApprovalAction::Unknown => "use a tool".to_owned(),
    };
    let place = ellipsize(
        &format!("{} · {}", workspace.name, payload.conversation_label),
        WHERE_LETTERS,
    );
    let base = format!("/workspaces/{}", workspace.id);
    let url = match (&payload.channel, participates) {
        (Some(channel), true) => {
            let channel_url = format!("{base}/channels/{}", channel.id);
            let view = match (payload.task_id, payload.thread_parent_message_id) {
                (Some(task), _) => format!("{channel_url}?task={task}"),
                (None, Some(thread)) => format!("{channel_url}?thread={thread}"),
                (None, None) => channel_url,
            };
            format!("{view}#approval-{}", payload.id)
        }
        _ => format!("{base}#approval-{}", payload.id),
    };

    let (title, body) = match (hide_preview, pt) {
        (true, true) => (
            format!("Pedido de aprovação de @{}", payload.agent.name),
            format!("Expira em {minutes} min"),
        ),
        (true, false) => (
            format!("Approval request from @{}", payload.agent.name),
            format!("Expires in {minutes} min"),
        ),
        (false, true) => (
            format!("@{} quer {}", payload.agent.name, ellipsize(&doing, PREVIEW_LETTERS)),
            format!("{place} · expira em {minutes} min"),
        ),
        (false, false) => (
            format!(
                "@{} wants to {}",
                payload.agent.name,
                ellipsize(&doing, PREVIEW_LETTERS)
            ),
            format!("{place} · expires in {minutes} min"),
        ),
    };

    let shows_whole_action = !hide_preview
        && matches!(&payload.action, ApprovalAction::Command { command }
            if command.lines().filter(|line| !line.trim().is_empty()).count() == 1
                && doing.chars().count() <= PREVIEW_LETTERS);
    let (actions, decision_url) = match laravel::config().section::<Features>().push_actions && shows_whole_action {
        true => (
            vec![
                NoticeAction {
                    action: "approve",
                    title: if pt { "Aprovar" } else { "Approve" },
                },
                NoticeAction {
                    action: "reject",
                    title: if pt { "Rejeitar" } else { "Reject" },
                },
            ],
            Some(format!("{base}/approvals/{}/decision", payload.id)),
        ),
        false => (Vec::new(), None),
    };

    Outgoing {
        notice: Notice {
            title,
            body,
            tag: format!("approval-{}", payload.id),
            url,
            urgent: true,
            at: laravel::now().timestamp(),
            actions,
            decision_url,
        },
        ttl: APPROVAL_TTL,
        topic: Some(format!("approval-{}", payload.id)),
    }
}

/// The title and body of a push about a `Message` for a reader of `conversation`: who wrote it, where and its first
/// letters. With `hide_preview` it only says that a message came.
pub fn message_preview(
    hide_preview: bool,
    locale: Locale,
    workspace: &str,
    conversation: &str,
    author: &str,
    text: &str,
) -> (String, String) {
    let (hidden_title, in_word) = match locale {
        Locale::PtBr => ("Nova mensagem em", "em"),
        Locale::En => ("New message in", "in"),
    };
    match hide_preview {
        true => (format!("{hidden_title} {conversation}"), String::new()),
        false => (
            ellipsize(&format!("{author} {in_word} {conversation}"), WHERE_LETTERS),
            format!("{workspace}: {}", ellipsize(first_line(text), PREVIEW_LETTERS)),
        ),
    }
}

fn first_line(text: &str) -> &str {
    text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("")
}

fn ellipsize(text: &str, letters: usize) -> String {
    match text.chars().count() > letters {
        true => format!("{}…", text.chars().take(letters.saturating_sub(1)).collect::<String>()),
        false => text.to_owned(),
    }
}

/// Pushes, once each, the `Pending` requests that have 10 minutes or less to expire. The claim writes `reminded_at`
/// before it queues one `PushApproval` per request, so a second run, or a second server, finds nothing, and a push that
/// fails does not take the others with it.
pub async fn remind_due() -> laravel::Result<()> {
    let now: Timestamp = laravel::now().into();
    let soon = now + REMINDER_MINUTES.minutes();
    let claimed: Vec<i64> = db::query!(
        "UPDATE approval_requests SET reminded_at = {now}
         WHERE state = 'pending' AND reminded_at IS NULL AND expires_at > {now} AND expires_at <= {soon}
         RETURNING id"
    )
    .select_as::<(i64,)>()
    .await?
    .into_iter()
    .map(|(id,)| id)
    .collect();

    for approval_id in claimed {
        PushApproval { approval_id }.dispatch().await?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{ellipsize, message_preview};
    use crate::models::Locale;

    #[test]
    fn a_long_preview_is_cut_in_letters_not_in_bytes() {
        assert_eq!(ellipsize("açaí com tapioca", 6), "açaí …");
        assert_eq!(ellipsize("curto", 6), "curto");
    }

    #[test]
    fn a_message_shows_where_who_and_the_first_letters_unless_the_preview_is_hidden() {
        let text = "primeira linha\nsegunda linha";

        assert_eq!(
            message_preview(false, Locale::PtBr, "Orquestra", "#geral", "Ana", text),
            ("Ana em #geral".to_owned(), "Orquestra: primeira linha".to_owned())
        );
        assert_eq!(
            message_preview(true, Locale::PtBr, "Orquestra", "#geral", "Ana", text),
            ("Nova mensagem em #geral".to_owned(), String::new())
        );
    }

    #[test]
    fn the_text_of_a_message_stops_at_100_letters() {
        let (_, body) = message_preview(false, Locale::PtBr, "O", "#g", "Ana", &"a".repeat(300));

        assert_eq!(body.chars().count(), "O: ".len() + 100);
    }
}
