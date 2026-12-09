use laravel::queue::{Queueable, job};

use crate::actions::message_pushes::push_message;
use crate::actions::push_notifications::notify_approval;
use crate::actions::run_alerts::notify_run_end;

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
