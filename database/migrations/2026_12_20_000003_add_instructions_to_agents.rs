use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agents", |table| {
            table.text("instructions").nullable();
            table.integer("instructions_revision").default(0);
        })
        .await?;

    Ok(())
}
