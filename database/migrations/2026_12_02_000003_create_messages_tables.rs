use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("messages", |table| {
            table.id();
            table.foreign_id("channel_id").constrained().cascade_on_delete();
            table.foreign_id("member_id").constrained().cascade_on_delete();
            table.big_integer("sequence");
            table.text("body");
            table.uuid("client_id");
            table.timestamps();

            table.unique(["channel_id", "sequence"]);
            table.unique(["member_id", "client_id"]);
        })
        .await?;

    tx.schema()
        .create("read_markers", |table| {
            table.id();
            table.foreign_id("member_id").constrained().cascade_on_delete();
            table.foreign_id("channel_id").constrained().cascade_on_delete();
            table.big_integer("last_read_sequence").nullable();
            table.timestamp("updated_at");

            table.unique(["member_id", "channel_id"]);
        })
        .await
}
