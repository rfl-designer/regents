use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("runs", |table| {
            // The `AgentMemory` revision this `Run` carried; `started` copies it to the `Session`.
            table.integer("memory_revision").nullable();
        })
        .await
}
