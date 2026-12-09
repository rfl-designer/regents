use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // `until` is now only the silence; `level` is the choice, and null means the default of the conversation. A timed
    // mute made before this had already replaced the choice, so its row keeps no level.
    tx.query("ALTER TABLE notification_choices ALTER COLUMN level DROP NOT NULL")
        .statement()
        .await?;
    tx.query("UPDATE notification_choices SET level = NULL WHERE until IS NOT NULL")
        .statement()
        .await?;

    Ok(())
}
