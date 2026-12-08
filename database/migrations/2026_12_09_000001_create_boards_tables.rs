use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("channels", |table| {
            // Who may configure the Board besides the Owner and the Admins. Older Channels have none.
            table
                .foreign_id("creator_member_id")
                .nullable()
                .references("members")
                .null_on_delete();
        })
        .await?;

    tx.schema()
        .create("boards", |table| {
            table.id();
            table.foreign_id("channel_id").constrained().cascade_on_delete();
            table.unique(["channel_id"]);
            table.integer("handoff_limit").default(10);
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("board_columns", |table| {
            table.id();
            table.foreign_id("board_id").constrained().cascade_on_delete();
            table.string("name").length(40);
            table.string("kind");
            table.integer("position");
            table.foreign_id("agent_id").nullable().constrained().null_on_delete();
            table.text("instruction").nullable();
            table
                .foreign_id("next_column_id")
                .nullable()
                .references("board_columns")
                .null_on_delete();
            table.timestamps();

            table.index(["board_id"]);
        })
        .await?;

    tx.schema()
        .create("tasks", |table| {
            table.id();
            table.foreign_id("board_id").constrained().cascade_on_delete();
            table.foreign_id("column_id").references("board_columns");
            table.foreign_id("channel_id").constrained().cascade_on_delete();
            table.unique(["channel_id"]);
            table.string("title").length(200);
            table.text("description");
            table.integer("entry").default(1);
            table.integer("handoffs").default(0);
            table.timestamp("paused_at").nullable();
            table.timestamps();

            table.index(["board_id"]);
        })
        .await?;

    tx.schema()
        .create("task_moves", |table| {
            table.id();
            table.foreign_id("task_id").constrained().cascade_on_delete();
            table
                .foreign_id("from_column_id")
                .nullable()
                .references("board_columns")
                .null_on_delete();
            table
                .foreign_id("to_column_id")
                .nullable()
                .references("board_columns")
                .null_on_delete();
            table.timestamp("created_at");

            table.index(["task_id"]);
        })
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table.integer("task_entry").nullable();
            table.string("signal").nullable();
            table.text("signal_note").nullable();
        })
        .await
}
