use laravel::queue::{Queueable, job};

use crate::actions::budget_alerts::notify_exhausted;
use crate::actions::message_pushes::push_message;
use crate::actions::push_notifications::{confirm_subscription, notify_approval};
use crate::actions::run_alerts::notify_run_end;
use crate::models::Exhaustion;

/// A new `ApprovalRequest` goes to the browsers of the people who decide it.
#[derive(Queueable)]
pub struct PushApproval {
    pub approval_id: i64,
}

#[job]
impl PushApproval {
    async fn handle(self) -> laravel::Result<()> {
        notify_approval(self.approval_id).await
    }
}

/// A new browser gets one push that says the notifications are on.
#[derive(Queueable)]
pub struct PushConfirmation {
    pub subscription_id: i64,
}

#[job]
impl PushConfirmation {
    async fn handle(self) -> laravel::Result<()> {
        confirm_subscription(self.subscription_id).await
    }
}

/// The push of one `Message` for one `Member`, decided again when the delay ends.
#[derive(Queueable)]
pub struct PushMessage {
    pub message_id: i64,
    pub member_id: i64,
}

#[job]
impl PushMessage {
    async fn handle(self) -> laravel::Result<()> {
        push_message(self.message_id, self.member_id).await
    }
}

/// A `Run` ended badly: its origin hears of it, unless they already read the reply.
#[derive(Queueable)]
pub struct PushRunEnd {
    pub run_id: i64,
}

#[job]
impl PushRunEnd {
    async fn handle(self) -> laravel::Result<()> {
        notify_run_end(self.run_id).await
    }
}

/// A `Budget` reached its ceiling: who sets it gets the push of the window.
#[derive(Queueable)]
pub struct PushBudget {
    pub agent_id: i64,
    pub exhaustion: Exhaustion,
}

#[job]
impl PushBudget {
    async fn handle(self) -> laravel::Result<()> {
        notify_exhausted(self.agent_id, &self.exhaustion).await
    }
}
