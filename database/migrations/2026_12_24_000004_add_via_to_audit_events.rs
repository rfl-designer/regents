use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // "Por meio de" (Spec 4.4): the `Maestro`, and in a chain the `Agent` that mentioned it. Null for a change of the
    // screen. Adding a column fires no trigger, so the table stays append-only.
    tx.query("ALTER TABLE audit_events ADD COLUMN via JSONB").statement().await?;

    Ok(())
}
