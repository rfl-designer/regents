use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("agents", |table| {
            table.id();
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
            table.foreign_id("device_grant_id").constrained().cascade_on_delete();
            table.string("name").length(80);
            table.string("cli");
            table.string("model").length(100).nullable();
            table.text("root");
            table.string("kit_shape");
            table.string("kit_color");
            table.string("kit_eyes");
            table.timestamp("paused_at").nullable();
            table.timestamps();

            table.unique(["workspace_id", "name"]);
            table.unique(["workspace_id", "kit_shape", "kit_color", "kit_eyes"]);
            table.index(["device_grant_id"]);
        })
        .await?;

    tx.schema()
        .create("agent_channel_participants", |table| {
            table.id();
            table.foreign_id("channel_id").constrained().cascade_on_delete();
            table.foreign_id("agent_id").constrained().cascade_on_delete();
            table.timestamp("created_at");

            table.unique(["channel_id", "agent_id"]);
        })
        .await
}
