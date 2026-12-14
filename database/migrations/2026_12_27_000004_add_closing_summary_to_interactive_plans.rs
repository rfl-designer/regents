use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // What the `Agent` says when it proposes the end: the `Member` reads it before the confirmation.
    tx.query("ALTER TABLE interactive_plans ADD COLUMN closing_summary TEXT NULL")
        .statement()
        .await?;

    Ok(())
}
