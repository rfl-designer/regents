use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("channels", |table| {
            table
                .foreign_id("root_channel_id")
                .nullable()
                .references("channels")
                .cascade_on_delete();
            table
                .foreign_id("parent_message_id")
                .nullable()
                .references("messages")
                .cascade_on_delete();
            table.index(["root_channel_id"]);
            table.unique(["parent_message_id"]);
        })
        .await
}
