use app::actions::totp;
use app::models::{User, UserTotp};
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
