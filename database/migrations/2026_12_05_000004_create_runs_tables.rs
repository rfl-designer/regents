use laravel::db::{AnyTransaction, col};

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("messages", |table| {
            table.foreign_id("member_id").nullable().change();
            table.uuid("client_id").nullable().change();
            table.foreign_id("agent_id").nullable().constrained().cascade_on_delete();
            table.check(
                "messages_one_author",
                (col("member_id").is_null() & col("agent_id").is_not_null())
                    | (col("member_id").is_not_null() & col("agent_id").is_null()),
            );
        })
        .await?;

    tx.schema()
        .create("runs", |table| {
            table.id();
            table.foreign_id("agent_id").constrained().cascade_on_delete();
            table.foreign_id("channel_id").constrained().cascade_on_delete();
            table.foreign_id("message_id").constrained().cascade_on_delete();
            table.string("status");
            table.string("wait_reason").nullable();
            table.string("cause").nullable();
            table.boolean("stopping").default(false);
            table.boolean("held").default(false);
            table.string("error").length(500).nullable();
            table.string("agent_name").length(80);
            table.string("device_name").length(80);
            table.string("cli");
            table.text("root").nullable();
            table.timestamp("triggered_at");
            table.timestamp("started_at").nullable();
            table.timestamp("finished_at").nullable();
            table.big_integer("input_sequence").nullable();
            table.json("parts").default("[]");
            table.big_integer("last_event_sequence").default(0);
            table.big_integer("input_tokens").default(0);
            table.big_integer("cache_write_tokens").default(0);
            table.big_integer("cache_read_tokens").default(0);
            table.big_integer("output_tokens").default(0);
            table.integer("exit_code").nullable();
            table.timestamps();

            table.unique(["message_id"]);
            table.index(["agent_id", "status"]);
            table.index(["status"]);
        })
        .await?;

    tx.schema()
        .create("run_triggers", |table| {
            table.id();
            table.foreign_id("run_id").constrained().cascade_on_delete();
            table.foreign_id("message_id").constrained().cascade_on_delete();
            table.timestamp("created_at");

            table.unique(["run_id", "message_id"]);
        })
        .await
}
