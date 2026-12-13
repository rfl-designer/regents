use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("channel_roots", |table| {
            table.id();
            table.foreign_id("channel_id").constrained().cascade_on_delete();
            table.foreign_id("device_id").constrained().cascade_on_delete();
            table.text("folder");
            table.timestamp("created_at");
            table.timestamp("updated_at");

            table.unique(["channel_id", "device_id"]);
        })
        .await?;

    Ok(())
}
