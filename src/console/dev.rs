//! Shortcuts that let an agent walk the Funnel flows in a browser. They run only in `local` and `testing`.

use laravel::config::app::Environment;
use laravel::console::{Console, command};
use laravel::db;
use laravel::model::create;
use laravel::time::ToSpan;

use crate::actions::invitations::create_invitation;
use crate::actions::workspaces::create_workspace;
use crate::console::setup_link::new_setup_link;
use crate::models::{Invitation, InvitationRole, Member, MemberRole, User};
use crate::support::totp;

const OWNER_EMAIL: &str = "funnel-owner@regents.test";

/// Print a pending Invitation link and a setup link. Without an Owner yet, it makes one with a Workspace.
#[command("dev:funnel-links")]
async fn funnel_links(console: &mut Console) -> laravel::Result<()> {
    only_on_a_dev_machine(&laravel::config().app.env)?;
    let (user, owner) = owner().await?;
    let token = laravel::str::random(43);
    let expires_at = (laravel::now() + Invitation::LIFETIME_DAYS.days()).timestamp();
    create_invitation(&user, &owner, InvitationRole::Member, &token, expires_at).await?;

    console.line(format!(
        "Invitation: {}",
        laravel::url::to(&format!("/invitations/{token}"))
    ));
    console.line(format!("Setup: {}", new_setup_link().await?));

    Ok(())
}

/// Print the TOTP code of now for the secret that the enrollment screen shows, and the seconds it still holds.
#[command("dev:totp")]
async fn totp_code(console: &mut Console, secret: String) -> laravel::Result<()> {
    let bytes = totp::from_base32(&secret).ok_or_else(|| laravel::Error::msg("The secret is not Base32."))?;
    let now = laravel::now().timestamp().as_second();
    let step = totp::step_of(now);

    console.line(format!(
        "{} ({} s)",
        totp::code_at(&bytes, step),
        (step + 1) * totp::STEP_SECONDS - now
    ));

    Ok(())
}

/// A copy of production on `staging` has real Users too, and an unset `APP_ENV` is `production`.
fn only_on_a_dev_machine(env: &Environment) -> laravel::Result<()> {
    match env {
        Environment::Local | Environment::Testing => Ok(()),
        other => Err(laravel::Error::msg(format!(
            "dev:funnel-links runs only with APP_ENV=local, not {}.",
            other.as_str()
        ))),
    }
}

async fn owner() -> laravel::Result<(User, Member)> {
    if let Some(member) = Member::query()
        .filter(Member::role.eq(MemberRole::Owner) & Member::removed_at.is_null())
        .first()
        .await?
    {
        return Ok((User::find_or_fail(member.user_id).await?, member));
    }

    db::transaction(async |tx| {
        let user = create!(User {
            name: "Funnel Owner",
            email: OWNER_EMAIL,
            password: laravel::str::random(32),
        })
        .await?;
        let workspace = create_workspace(tx, &user, "Funnel").await?;
        let owner = Member::query()
            .filter(Member::workspace_id.eq(workspace.id) & Member::user_id.eq(user.id))
            .first()
            .await?
            .ok_or_else(|| laravel::Error::msg("create_workspace made no Owner"))?;

        Ok((user, owner))
    })
    .await
}

#[cfg(test)]
mod tests {
    use laravel::config::app::Environment;

    use super::only_on_a_dev_machine;

    #[test]
    fn the_links_are_made_only_on_a_dev_machine() {
        assert!(only_on_a_dev_machine(&Environment::Local).is_ok());
        assert!(only_on_a_dev_machine(&Environment::Testing).is_ok());
        for env in [
            Environment::Production,
            Environment::Staging,
            Environment::Other("preview".into()),
        ] {
            assert!(only_on_a_dev_machine(&env).is_err(), "{env:?}");
        }
    }
}
