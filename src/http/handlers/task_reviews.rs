use laravel::prelude::*;
use serde::{Deserialize, Serialize};

use crate::actions::tasks::{Review, review_task};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::tasks::{respond, task_of};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Approve,
    Reject,
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreReview {
    pub decision: Decision,
    pub column_id: Option<i64>,
    #[validate(max_length(8_000).message("A instrução tem até 8000 caracteres."))]
    pub instruction: Option<String>,
}

pub async fn store(
    current: CurrentMember,
    Params((_, channel_id, id)): Params<(i64, i64, i64)>,
    Valid(form): Valid<StoreReview>,
) -> laravel::Result<Redirect> {
    let (_, task) = task_of(&current, channel_id, id).await?;
    let review = match form.decision {
        Decision::Approve => Review::Approve,
        Decision::Reject => Review::Reject {
            column_id: form.column_id.unwrap_or_default(),
            instruction: form.instruction.unwrap_or_default().replace('\0', ""),
        },
    };

    respond(review_task(&current.member, &task, review).await, "instruction")
}
