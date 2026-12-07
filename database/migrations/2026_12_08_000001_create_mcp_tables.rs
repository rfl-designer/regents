use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("mcp_servers", |table| {
            table.id();
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
            table.string("name").length(32);
            table.text("url");
            table.text("credential").nullable();
            table.json("tools").default("[]");
            table.text("last_error").nullable();
            table.timestamp("checked_at").nullable();
            table.timestamp("listed_at").nullable();
            table.timestamps();

            table.unique(["workspace_id", "name"]);
        })
        .await?;

    tx.schema()
        .create("agent_mcp_servers", |table| {
            table.id();
            table.foreign_id("agent_id").constrained().cascade_on_delete();
            table.foreign_id("mcp_server_id").constrained().cascade_on_delete();
            table.json("restrictions").default("{}");
            table.timestamp("created_at");

            table.unique(["agent_id", "mcp_server_id"]);
        })
        .await?;

    tx.schema()
        .create("agent_secrets", |table| {
            table.id();
            table.foreign_id("agent_id").constrained().cascade_on_delete();
            table.string("name").length(64);
            table.text("value");
            table.timestamps();

            table.unique(["agent_id", "name"]);
        })
        .await?;

    tx.schema()
        .alter("agents", |table| {
            table.json("device_mcp").default("[]");
        })
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table.json("warnings").default("[]");
            table.big_integer("cascade_id").nullable();
            table.index(["cascade_id"]);
        })
        .await
}
