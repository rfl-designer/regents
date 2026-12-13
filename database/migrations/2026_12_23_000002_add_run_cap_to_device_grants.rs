use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("device_grants", |table| {
            table.integer("run_cap").nullable();
        })
        .await?;

    Ok(())
}
