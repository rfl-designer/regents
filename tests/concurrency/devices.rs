use app::actions::devices::{PairingError, approve_pairing, start_pairing};
use app::models::{Device, PairingRequest, User};
use laravel::event;
use laravel::testing::prelude::*;
use regents_protocol::channel::Platform;
use regents_protocol::pairing::StartPairing;

/// No `refresh_database`: each test runs in one transaction there, and the two approvals need
/// their own pool connections. This uses the migrated database of `DATABASE_URL`.
fn shared_database() -> Application {
    app::configure().for_testing(env!("CARGO_MANIFEST_DIR")).create()
}

#[laravel::test(app = shared_database)]
async fn two_approvals_at_once_create_one_device(_app: Application) -> laravel::Result<()> {
    let _events = event::fake();
    let user = User::factory().create().await?;
    let started = start_pairing(&StartPairing {
        hostname: "mac-da-bia".to_owned(),
        platform: Platform::Macos,
        daemon_version: "0.1.0".to_owned(),
    })
    .await?;

    let (user_id, user_code) = (user.id, started.user_code.clone());
    let checked = laravel::task::spawn({
        let user = user.clone();
        async move {
            // Two parked connections, so neither approval waits to open one while the other commits.
            let (warm_a, warm_b) = tokio::join!(Device::query().count(), Device::query().count());
            warm_a?;
            warm_b?;
            let (first, second) = tokio::join!(approve_pairing(&user, &user_code), approve_pairing(&user, &user_code));
            let devices = Device::query().filter(Device::user_id.eq(user_id)).count().await?;
            assert_eq!(devices, 1);
            assert!(
                matches!(
                    (&first, &second),
                    (Ok(_), Err(PairingError::Expired)) | (Err(PairingError::Expired), Ok(_))
                ),
                "one approval should succeed and the other refuse: {first:?}, {second:?}"
            );

            laravel::Result::Ok(())
        }
    })
    .await;

    // A spawned task turns a failed assertion into an error, so the rows are deleted before it panics again.
    PairingRequest::query()
        .filter(PairingRequest::user_code.eq(started.user_code.replace('-', "")))
        .delete()
        .await?;
    user.delete().await?;

    checked.unwrap_or_else(|failure| std::panic::resume_unwind(failure.into_panic()))
}
