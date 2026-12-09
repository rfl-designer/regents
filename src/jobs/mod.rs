use laravel::queue::{Queueable, job};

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
