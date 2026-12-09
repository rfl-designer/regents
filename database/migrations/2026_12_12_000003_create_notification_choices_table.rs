use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // Only the choice of the `Member`: the default of a conversation is calculated, never stored.
    tx.schema()
        .create("notification_choices", |table| {
            table.id();
            table.foreign_id("member_id").constrained().cascade_on_delete();
            table.foreign_id("channel_id").constrained().cascade_on_delete();
            table.string("level").length(16);
            table.timestamps();

            table.unique(["member_id", "channel_id"]);
        })
        .await
}
