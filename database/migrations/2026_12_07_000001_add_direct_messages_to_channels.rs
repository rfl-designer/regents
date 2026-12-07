use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("channels", |table| {
            table.string("kind").default("channel");
            table.string("direct_key").length(60).nullable().unique();
            table
                .foreign_id("direct_agent_id")
                .nullable()
                .references("agents")
                .cascade_on_delete();
        })
        .await
}
