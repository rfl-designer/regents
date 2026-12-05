use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("agent_sessions", |table| {
            table.id();
            table.foreign_id("agent_id").constrained().cascade_on_delete();
            table.foreign_id("channel_id").constrained().cascade_on_delete();
            table.string("native_session_id").length(100).nullable();
            table.big_integer("last_sequence").default(0);
            table.timestamps();

            table.unique(["agent_id", "channel_id"]);
        })
        .await
}
