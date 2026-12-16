use laravel::console::{Console, command};
use laravel::db;
use laravel::model::{create, update};
use laravel::time::ToSpan;

use crate::features::Features;
use crate::models::SetupToken;
use crate::support::tokens::token_hash;

/// Print a single-use setup URL, valid for 24 h. Older unused setup tokens stop working.
#[command("setup:link")]
async fn setup_link(console: &mut Console) -> laravel::Result<()> {
    console.line(new_setup_link().await?);

    Ok(())
}

/// A new setup token in place of the unused ones, as the URL that redeems it.
pub async fn new_setup_link() -> laravel::Result<String> {
    // With the flag off the /setup route does not exist, so the link would only 404.
    if !laravel::config().section::<Features>().workspace {
        return Err(laravel::Error::msg("setup:link needs FEATURE_WORKSPACE=true."));
    }
    let token = laravel::str::random(43);

    db::transaction(async |_| {
        update!(SetupToken::query().filter(SetupToken::used_at.is_null() & SetupToken::superseded_at.is_null()) {
            superseded_at: laravel::now()
        })
        .await?;
        create!(SetupToken {
            token_hash: token_hash(&token),
            expires_at: laravel::now() + SetupToken::LIFETIME_HOURS.hours(),
        })
        .await
    })
    .await?;

    Ok(laravel::url::to(&format!("/setup/{token}")))
}
