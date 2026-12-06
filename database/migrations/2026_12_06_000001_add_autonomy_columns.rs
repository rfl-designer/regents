use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agents", |table| {
            table.string("autonomy").default("edits_allowed");
        })
        .await?;

    tx.schema()
        .alter("device_grants", |table| {
            table.string("autonomy_cap").default("edits_allowed");
            table.boolean("approvals_locked").default(true);
        })
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table.string("autonomy").nullable();
        })
        .await
}
