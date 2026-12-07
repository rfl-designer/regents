use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("approval_requests", |table| {
            table.id();
            table.foreign_id("run_id").constrained().cascade_on_delete();
            table.foreign_id("message_id").constrained().cascade_on_delete();
            table.string("key").length(100);
            table.integer("part_index").nullable();
            table.string("kind");
            table.json("action");
            table.text("cli_reason").nullable();
            table.json("session_rules").default("[]");
            table.string("state").default("pending");
            table.string("scope").nullable();
            table
                .foreign_id("decided_by_member_id")
                .nullable()
                .references("members")
                .null_on_delete();
            table.string("decided_by_name").length(255).nullable();
            table.timestamp("decided_at").nullable();
            table.string("rejection_reason").length(1000).nullable();
            table.timestamp("expires_at");
            table.string("device_name").length(80);
            table.text("root");
            table.timestamps();

            table.unique(["run_id", "key"]);
            table.index(["state", "expires_at"]);
            table.index(["message_id"]);
        })
        .await
}
