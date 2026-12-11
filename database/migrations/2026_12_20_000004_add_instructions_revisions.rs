use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("runs", |table| {
            table.integer("instructions_revision").nullable();
        })
        .await?;
    tx.schema()
        .alter("agent_sessions", |table| {
            table.integer("instructions_revision").default(0);
        })
        .await?;

    Ok(())
}
