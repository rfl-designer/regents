use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("device_grants", |table| {
            table.id();
            table.foreign_id("device_id").constrained().cascade_on_delete();
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
            table.json("folders");
            table.timestamp("revoked_at").nullable();
            table.timestamps();
            table.index(["workspace_id"]);
            table.index(["device_id"]);
        })
        .await
}
