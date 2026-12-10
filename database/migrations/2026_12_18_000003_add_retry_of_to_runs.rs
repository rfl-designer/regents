use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE runs ADD COLUMN retry_of_id BIGINT REFERENCES runs (id) ON DELETE SET NULL")
        .statement()
        .await?;

    Ok(())
}
