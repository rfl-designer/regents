use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("workspaces", |table| {
            table.id();
            table.string("name").length(80);
            table.big_integer("default_channel_id").nullable();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("channels", |table| {
            table.id();
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
            table.string("name").length(80);
            table.string("visibility");
            table.big_integer("last_sequence").default(0);
            table.timestamps();

            table.unique(["workspace_id", "name"]);
        })
        .await?;

    tx.schema()
        .alter("workspaces", |table| {
            table.foreign(["default_channel_id"]).references("channels", ["id"]);
        })
        .await?;

    tx.schema()
        .create("members", |table| {
            table.id();
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("role");
            table.timestamp("removed_at").nullable();
            table
                .foreign_id("last_channel_id")
                .nullable()
                .references("channels")
                .null_on_delete();
            table.timestamps();

            table.unique(["workspace_id", "user_id"]);
        })
        .await?;

    tx.schema()
        .create("channel_participants", |table| {
            table.id();
            table.foreign_id("channel_id").constrained().cascade_on_delete();
            table.foreign_id("member_id").constrained().cascade_on_delete();
            table.timestamp("created_at");

            table.unique(["channel_id", "member_id"]);
        })
        .await?;

    tx.schema()
        .alter("users", |table| {
            table
                .foreign_id("last_workspace_id")
                .nullable()
                .references("workspaces")
                .null_on_delete();
        })
        .await
}
