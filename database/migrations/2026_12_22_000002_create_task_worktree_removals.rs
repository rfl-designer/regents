use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("task_worktree_removals", |table| {
            table.id();
            table.foreign_id("task_id").constrained().cascade_on_delete();
            table.foreign_id("device_id").constrained().cascade_on_delete();
            table.integer("generation").default(1);
            table.timestamp("created_at");
            table.timestamp("updated_at");

            table.unique(["task_id", "device_id"]);
        })
        .await?;

    Ok(())
}
