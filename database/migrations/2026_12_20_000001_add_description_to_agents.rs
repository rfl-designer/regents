use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agents", |table| {
            table.string("description").length(256).nullable();
        })
        .await?;

    Ok(())
}
