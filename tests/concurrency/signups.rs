use app::actions::invitations::{Acceptor, InvitationError, accept_invitation};
use app::actions::setup::{NewSetup, SetupError, redeem_setup_token};
use app::actions::workspaces::create_workspace;
use app::models::{Invitation, Member, SetupToken, User, Workspace};
use app::support::tokens::token_hash;
use laravel::db;
use laravel::hash::PasswordHash;
use laravel::testing::prelude::*;

/// No `refresh_database`: each test runs in one transaction there, and the two sign-ups need
/// their own pool connections. This uses the migrated database of `DATABASE_URL`.
fn shared_database() -> Application {
    app::configure().for_testing(env!("CARGO_MANIFEST_DIR")).create()
}

const ROUNDS: usize = 20;

#[derive(Clone, Copy)]
enum Race {
    SetupAndInvitation,
    TwoInvitations,
}

/// TLC counterexample of `EveryRefusalHasAReason` (verify/tla/PendingSignup.tla): a setup and an invitation with the
/// same new email, at once. Both pass the email check before either inserts; the unique index refuses the second
/// one, and it must answer "email taken", not a database error.
#[laravel::test(app = shared_database)]
async fn a_setup_and_an_invitation_with_the_same_new_email_at_once_answer_email_taken(
    _app: Application,
) -> laravel::Result<()> {
    race(Race::SetupAndInvitation).await
}

/// The same race between two invitations, so the invitation is always the one the unique index refuses.
#[laravel::test(app = shared_database)]
async fn two_invitations_with_the_same_new_email_at_once_answer_email_taken(_app: Application) -> laravel::Result<()> {
    race(Race::TwoInvitations).await
}

fn acceptor(email: &str) -> Acceptor {
    Acceptor::New {
        name: "Bia".into(),
        email: email.into(),
        password: PasswordHash::from("$2y$12$corrida"),
        totp: None,
    }
}

/// `ROUNDS` sign-ups in pairs with one new email per pair: each pair must give one account and one "email taken".
async fn race(race: Race) -> laravel::Result<()> {
    let inviter = User::factory().create().await?;
    let workspace = db::transaction(async |tx| create_workspace(tx, &inviter, "Corrida").await).await?;
    let owner = Member::query()
        .filter(Member::workspace_id.eq(workspace.id))
        .first_or_fail()
        .await?;
    let run = laravel::str::uuid();
    let emails: Vec<String> = (0..ROUNDS)
        .map(|round| format!("corrida-{run}-{round}@example.com"))
        .collect();

    let (workspace_id, round_emails) = (workspace.id, emails.clone());
    let checked = laravel::task::spawn(async move {
        let workspace = Workspace::find_or_fail(workspace_id).await?;
        let mut wrong = Vec::new();
        for (round, email) in round_emails.iter().enumerate() {
            let (setup_token, first_invitation, second_invitation) = (
                format!("setup-{run}-{round}"),
                format!("invite-{run}-{round}"),
                format!("other-{run}-{round}"),
            );
            for token in [&first_invitation, &second_invitation] {
                Invitation::factory()
                    .for_(Invitation::workspace, &workspace)
                    .for_(Invitation::created_by, &owner)
                    .token(token)
                    .create()
                    .await?;
            }
            if let Race::SetupAndInvitation = race {
                SetupToken::factory().token(&setup_token).create().await?;
            }
            // Two parked connections, so neither sign-up waits to open one while the other commits.
            let (warm_a, warm_b) = tokio::join!(User::query().count(), User::query().count());
            warm_a?;
            warm_b?;
            let answer = match race {
                Race::SetupAndInvitation => {
                    let setup = NewSetup {
                        name: "Rafa".into(),
                        email: email.clone(),
                        password: PasswordHash::from("$2y$12$corrida"),
                        workspace_name: "Da corrida".into(),
                    };
                    match tokio::join!(
                        redeem_setup_token(&setup_token, setup, None),
                        accept_invitation(&first_invitation, acceptor(email))
                    ) {
                        (Ok(_), Err(InvitationError::EmailTaken)) | (Err(SetupError::EmailTaken), Ok(_)) => None,
                        (setup, invitation) => {
                            Some(format!("setup {:?} / invitation {:?}", setup.err(), invitation.err()))
                        }
                    }
                }
                Race::TwoInvitations => match tokio::join!(
                    accept_invitation(&first_invitation, acceptor(email)),
                    accept_invitation(&second_invitation, acceptor(email))
                ) {
                    (Ok(_), Err(InvitationError::EmailTaken)) | (Err(InvitationError::EmailTaken), Ok(_)) => None,
                    (first, second) => Some(format!("first {:?} / second {:?}", first.err(), second.err())),
                },
            };
            wrong.extend(answer);
        }
        assert!(wrong.is_empty(), "{} of {ROUNDS} rounds: {wrong:?}", wrong.len());

        laravel::Result::Ok(())
    })
    .await;

    let users = User::query().filter(User::email.is_in(emails)).get().await?;
    for user in &users {
        for member in Member::query().filter(Member::user_id.eq(user.id)).get().await? {
            if member.workspace_id != workspace.id {
                Workspace::query()
                    .filter(Workspace::id.eq(member.workspace_id))
                    .delete()
                    .await?;
            }
        }
    }
    workspace.delete().await?;
    for user in users {
        user.delete().await?;
    }
    inviter.delete().await?;
    let setup_tokens: Vec<String> = (0..ROUNDS)
        .map(|round| token_hash(&format!("setup-{run}-{round}")))
        .collect();
    SetupToken::query()
        .filter(SetupToken::token_hash.is_in(setup_tokens))
        .delete()
        .await?;

    checked.unwrap_or_else(|failure| std::panic::resume_unwind(failure.into_panic()))
}
