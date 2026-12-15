use app::models::{Invitation, Member, MemberRole, User, Workspace};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;

const FUNNEL: &str = "tailscale-funnel-request";
const RFC_SECRET_BASE32: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";

fn link(output: &str, label: &str) -> String {
    output
        .lines()
        .find_map(|line| line.trim().strip_prefix(label))
        .map(|url| url.trim().to_owned())
        .unwrap_or_else(|| panic!("the command prints the {label} link"))
}

fn path_of(app: &Application, url: &str) -> String {
    url.strip_prefix(app.config().app.url.trim_end_matches('/'))
        .expect("the link is on APP_URL")
        .to_owned()
}

#[laravel::test(app = app::testing::with_public_access)]
async fn funnel_links_open_a_pending_invitation_and_the_setup_through_funnel(app: Application) -> laravel::Result<()> {
    let command = app.command("dev:funnel-links").await;
    command.assert_successful();

    let output = command.output();
    let invitation = path_of(&app, &link(output, "Invitation:"));
    let setup = path_of(&app, &link(output, "Setup:"));
    app.get(&invitation)
        .header(FUNNEL, "?1")
        .await
        .assert_inertia()
        .component("invitations/Accept");
    app.get(&setup)
        .header(FUNNEL, "?1")
        .await
        .assert_inertia()
        .component("setup/Show");
    app.assert_database_count("invitations", 1).await;
    app.assert_database_count("setup_tokens", 1).await;

    Ok(())
}

#[laravel::test]
async fn funnel_links_make_an_owner_only_when_none_exists(app: Application) -> laravel::Result<()> {
    app.command("dev:funnel-links").await.assert_successful();
    app.assert_database_count("users", 1).await;
    app.assert_database_count("workspaces", 1).await;
    let owner = Member::query()
        .filter(Member::role.eq(MemberRole::Owner))
        .first_or_fail()
        .await?;

    app.command("dev:funnel-links").await.assert_successful();

    app.assert_database_count("users", 1).await;
    app.assert_database_count("workspaces", 1).await;
    let senders: Vec<i64> = Invitation::query()
        .get()
        .await?
        .iter()
        .map(|invitation| invitation.created_by_member_id)
        .collect();
    assert_eq!(senders, [owner.id, owner.id]);
    let workspace = Workspace::find_or_fail(owner.workspace_id).await?;
    assert_eq!(workspace.name, "Funnel");
    assert!(
        User::find_or_fail(owner.user_id)
            .await?
            .email
            .ends_with("@regents.test")
    );

    Ok(())
}

#[laravel::test]
async fn totp_prints_the_code_of_now_and_the_seconds_it_holds(app: Application) {
    app.travel_to(Timestamp::from_second(59).unwrap());

    let command = app
        .command(&format!("dev:totp {}", RFC_SECRET_BASE32.to_lowercase()))
        .await;

    command.assert_successful();
    assert_eq!(command.output().trim(), "287082 (1 s)");
}

#[laravel::test]
async fn totp_refuses_a_secret_that_is_not_base32(app: Application) {
    app.command("dev:totp not-base32!").await.assert_failed();
}
