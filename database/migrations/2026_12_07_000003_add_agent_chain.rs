use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("channels", |table| {
            table.integer("agent_chain").default(0);
        })
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table.json("blocked_mentions").default("[]");
        })
        .await
}
