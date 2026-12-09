use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("tasks", |table| {
            // The person who last moved the `Task` or, before any move, who created it: who hears of a failed `Run`.
            table
                .foreign_id("moved_by_member_id")
                .nullable()
                .references("members")
                .null_on_delete();
        })
        .await
}
