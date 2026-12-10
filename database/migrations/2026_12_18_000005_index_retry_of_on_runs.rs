use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("CREATE INDEX runs_retry_of_idx ON runs (retry_of_id) WHERE retry_of_id IS NOT NULL")
        .statement()
        .await?;

    Ok(())
}
