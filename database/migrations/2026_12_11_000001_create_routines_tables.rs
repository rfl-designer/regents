use laravel::db::{AnyTransaction, col};

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("routines", |table| {
            table.id();
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
            table.string("name").length(80);
            table.text("instruction");
            table.foreign_id("agent_id").constrained().cascade_on_delete();
            // The root conversation of the `Firing`s: a `Channel` or a `DirectMessage`.
            table.foreign_id("channel_id").constrained().cascade_on_delete();
            table.string("cron").length(100);
            table.foreign_id("creator_member_id").references("members").cascade_on_delete();
            table.timestamp("paused_at").nullable();
            table.string("pause_reason").length(200).nullable();
            table.timestamp("next_at");
            table.timestamps();

            table.index(["workspace_id"]);
            table.index(["next_at"]);
        })
        .await?;

    tx.schema()
        .create("routine_firings", |table| {
            table.id();
            table.foreign_id("routine_id").constrained().cascade_on_delete();
            // Null for a `Firing` that was skipped or dropped.
            table.foreign_id("run_id").nullable().constrained().cascade_on_delete();
            table.timestamp("scheduled_at");
            table.boolean("manual").default(false);
            table.string("outcome").nullable();
            table.string("reason").length(300).nullable();
            table.timestamp("created_at");

            table.unique(["run_id"]);
            table.index(["routine_id", "scheduled_at"]);
            table.check(
                "routine_firings_run_or_outcome",
                (col("run_id").is_not_null() & col("outcome").is_null())
                    | (col("run_id").is_null() & col("outcome").is_not_null()),
            );
        })
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table.foreign_id("routine_id").nullable().constrained().cascade_on_delete();
        })
        .await?;
    // The `Firing` that opened the `Run` is open while the `Run` is: one open `Run` per `Routine`, whatever the code does.
    tx.query(
        "CREATE UNIQUE INDEX runs_one_open_per_routine ON runs (routine_id)
         WHERE routine_id IS NOT NULL AND status IN ('queued', 'running')",
    )
    .statement()
    .await?;

    tx.schema()
        .alter("messages", |table| {
            table
                .foreign_id("routine_id")
                .nullable()
                .constrained()
                .null_on_delete();
            table.drop_check("messages_at_most_one_author");
            table.check(
                "messages_at_most_one_author",
                (col("member_id").is_null() & col("agent_id").is_null())
                    | (col("member_id").is_null() & col("routine_id").is_null())
                    | (col("agent_id").is_null() & col("routine_id").is_null()),
            );
        })
        .await
}
