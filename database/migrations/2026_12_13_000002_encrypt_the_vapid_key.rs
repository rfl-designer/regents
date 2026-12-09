use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // The old key sits in clear text and the model now reads a ciphertext: the next push makes a new key. A browser
    // subscribed to the old key cannot take pushes signed by the new one, so it must subscribe again.
    tx.query("DELETE FROM push_subscriptions").statement().await?;
    tx.query("DELETE FROM vapid_secrets").statement().await?;

    Ok(())
}
