use laravel::queue::{Queueable, job};

use crate::actions::message_pushes::push_message;
use crate::actions::push_notifications::notify_approval;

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
