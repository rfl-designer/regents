use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // Null means the `User` has not chosen yet: the `Accept-Language` of the browser decides until one is saved.
    tx.query("ALTER TABLE users ADD COLUMN locale text CHECK (locale IN ('pt-BR', 'en'))")
        .statement()
        .await?;

    Ok(())
}
