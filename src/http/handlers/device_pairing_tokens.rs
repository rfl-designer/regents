use laravel::prelude::*;
use regents_protocol::pairing::TokenStatus;

use crate::actions::devices::poll_pairing;

#[laravel::input]
#[validate(anyone)]
pub struct Poll {
    #[validate(required)]
    pub device_code: String,
}

pub async fn store(Valid(form): Valid<Poll>) -> laravel::Result<Json<TokenStatus>> {
    Ok(Json(poll_pairing(&form.device_code).await?.or_abort(404)?))
}
