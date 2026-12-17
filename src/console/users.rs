use laravel::console::{Console, command};

use crate::actions::{accounts, totp};
use crate::models::User;

/// Set a new password for a User and end their sessions. A disabled User can sign in again.
#[command("user:reset-password")]
async fn reset_password(console: &mut Console, email: String) -> laravel::Result<()> {
    let user = find(&email).await?;
    let password = console
        .password("New password")
        .required(true)
        .validate(|password: &String| password_length(password))
        .await?;
    accounts::reset_password(&user, &password).await?;

    console.success(format!("New password for {}. Every session ended.", user.email));

    Ok(())
}

fn password_length(password: &str) -> Result<(), &'static str> {
    match password.chars().count() {
        12..=128 => Ok(()),
        _ => Err("The password has 12 to 128 characters."),
    }
}

/// Remove the authenticator app of a User, end their sessions and print a link to set up a new one.
#[command("user:reset-totp")]
async fn reset_totp(console: &mut Console, email: String) -> laravel::Result<()> {
    let user = find(&email).await?;
    let token = totp::reset(&user).await?;

    console.line(laravel::url::to(&format!("/totp-reset/{token}")));
    console.success(format!(
        "Every session of {} ended. Send this single-use link (24 h) to them.",
        user.email
    ));

    Ok(())
}

/// Disable a User: end their sessions, remove their Tailscale link and revoke their Devices.
#[command("user:disable")]
async fn disable(
    console: &mut Console,
    email: String,
    /// Do not ask for confirmation
    #[arg(long)]
    force: bool,
) -> laravel::Result<()> {
    let user = find(&email).await?;
    if !force
        && !console
            .confirm(format!("Disable {} and revoke their Devices?", user.email))
            .default(false)
            .await?
    {
        return Ok(());
    }
    accounts::disable_user(&user).await?;

    console.success(format!(
        "{} is disabled. `regents user:reset-password` lets them in again.",
        user.email
    ));

    Ok(())
}

async fn find(email: &str) -> laravel::Result<User> {
    let email = email.trim().to_lowercase();

    User::query()
        .filter(User::email.eq(&email))
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg(format!("No User has the e-mail {email}.")))
}

#[cfg(test)]
mod tests {
    use super::password_length;

    #[test]
    fn a_new_password_has_12_to_128_characters() {
        let refused = Err("The password has 12 to 128 characters.");

        assert_eq!(password_length(&"a".repeat(11)), refused);
        assert_eq!(password_length(&"a".repeat(12)), Ok(()));
        assert_eq!(password_length(&"ç".repeat(128)), Ok(()));
        assert_eq!(password_length(&"a".repeat(129)), refused);
    }
}
