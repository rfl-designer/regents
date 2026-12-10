use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE agents ADD COLUMN archived_at TIMESTAMP(6) NULL")
        .statement()
        .await?;

    Ok(())
}
