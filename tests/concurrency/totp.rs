use app::actions::totp::{self, ConfirmedTotp};
use app::models::{TotpResetToken, User, UserTotp};
use app::support::totp::{code_at, from_base32, step_of};
use laravel::testing::prelude::*;

/// No `refresh_database`: the two enrollments need their own pool connections. This uses the migrated database of
/// `DATABASE_URL`.
fn shared_database() -> Application {
    app::configure().for_testing(env!("CARGO_MANIFEST_DIR")).create()
}

#[laravel::test(app = shared_database)]
async fn two_first_enrollments_at_once_leave_one_pending_row(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let enrolling = user.clone();
    let checked = laravel::task::spawn(async move {
        // Two parked connections, so neither enrollment waits to open one while the other commits.
        let (warm_a, warm_b) = tokio::join!(UserTotp::query().count(), UserTotp::query().count());
        warm_a?;
        warm_b?;
        let (first, second) = tokio::join!(totp::generate(&enrolling), totp::generate(&enrolling));
        assert!(
            first.is_ok() && second.is_ok(),
            "both enrollments hold: {:?} {:?}",
            first.err(),
            second.err()
        );
        let rows = UserTotp::query()
            .filter(UserTotp::user_id.eq(enrolling.id))
            .count()
            .await?;
        assert_eq!(rows, 1);

        laravel::Result::Ok(())
    })
    .await;

    UserTotp::query().filter(UserTotp::user_id.eq(user.id)).delete().await?;
    user.delete().await?;

    checked.unwrap_or_else(|failure| std::panic::resume_unwind(failure.into_panic()))
}

/// Enough rounds for a missing lock to show: without them the old link wins the race almost every time.
const ROUNDS: usize = 20;

/// Runs `check` on a new `User` per round, on two parked connections. It deletes the `User` before a failed round
/// panics again.
async fn in_rounds<F>(check: fn(User) -> F) -> laravel::Result<()>
where
    F: Future<Output = laravel::Result<()>> + Send + 'static,
{
    for _ in 0..ROUNDS {
        let user = User::factory().create().await?;
        let in_round = user.clone();
        let checked = laravel::task::spawn(async move {
            let (warm_a, warm_b) = tokio::join!(UserTotp::query().count(), UserTotp::query().count());
            warm_a?;
            warm_b?;
            check(in_round).await
        })
        .await;
        user.delete().await?;
        checked.unwrap_or_else(|failure| std::panic::resume_unwind(failure.into_panic()))?;
    }

    Ok(())
}

async fn new_link(user: &User) -> laravel::Result<TotpResetToken> {
    totp::reset(user).await?;
    TotpResetToken::query()
        .filter(TotpResetToken::user_id.eq(user.id) & TotpResetToken::superseded_at.is_null())
        .first_or_fail()
        .await
}

fn confirmed() -> ConfirmedTotp {
    ConfirmedTotp {
        secret: b"12345678901234567890".to_vec(),
        step: 1,
    }
}

async fn totps(user: &User) -> laravel::Result<u64> {
    UserTotp::query().filter(UserTotp::user_id.eq(user.id)).count().await
}

#[laravel::test(app = shared_database)]
async fn two_resets_at_once_leave_one_live_link(_app: Application) -> laravel::Result<()> {
    in_rounds(|user| async move {
        let (first, second) = tokio::join!(totp::reset(&user), totp::reset(&user));
        first?;
        second?;
        let live = TotpResetToken::query()
            .filter(TotpResetToken::user_id.eq(user.id) & TotpResetToken::superseded_at.is_null())
            .count()
            .await?;
        assert_eq!(live, 1, "live links");

        Ok(())
    })
    .await
}

#[laravel::test(app = shared_database)]
async fn two_codes_at_once_spend_the_link_once(_app: Application) -> laravel::Result<()> {
    in_rounds(|user| async move {
        let link = new_link(&user).await?;
        let (one, two) = (confirmed(), confirmed());
        let (first, second) = tokio::join!(
            totp::redeem_reset(&link, &user, &one),
            totp::redeem_reset(&link, &user, &two)
        );
        assert!(first? != second?, "exactly one code spends the link");
        assert_eq!(totps(&user).await?, 1);

        Ok(())
    })
    .await
}

#[laravel::test(app = shared_database)]
async fn a_reset_during_the_code_leaves_no_totp(_app: Application) -> laravel::Result<()> {
    in_rounds(|user| async move {
        let link = new_link(&user).await?;
        let code = confirmed();
        let (redeemed, reset) = tokio::join!(totp::redeem_reset(&link, &user, &code), totp::reset(&user));
        redeemed?;
        reset?;
        assert_eq!(totps(&user).await?, 0, "the TOTP of the old link outlived the reset");

        Ok(())
    })
    .await
}

#[laravel::test(app = shared_database)]
async fn the_link_and_the_preferences_page_never_both_enroll(_app: Application) -> laravel::Result<()> {
    in_rounds(|user| async move {
        let link = new_link(&user).await?;
        let enrollment = totp::generate(&user).await.expect("a pending TOTP");
        let secret = from_base32(&enrollment.secret).expect("a Base32 secret");
        let code = code_at(&secret, step_of(laravel::now().timestamp().as_second()));
        let spent = confirmed();
        let (redeemed, typed) = tokio::join!(totp::redeem_reset(&link, &user, &spent), totp::confirm(&user, &code));
        assert!(redeemed? != typed.is_ok(), "exactly one enrollment holds");
        assert_eq!(totps(&user).await?, 1);

        Ok(())
    })
    .await
}
