use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("devices", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name").length(80);
            table.string("platform");
            table.string("state").default("offline");
            table.boolean("outdated").default(false);
            table.string("daemon_version").length(40).nullable();
            table.string("token_hash").length(64).nullable().unique();
            table.json("roots").default("[]");
            table.json("inventory").nullable();
            table.timestamp("last_connected_at").nullable();
            table.timestamp("offline_since").nullable();
            table.timestamp("revoked_at").nullable();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("pairing_requests", |table| {
            table.id();
            table.string("device_code_hash").length(64).unique();
            table.string("user_code").length(8).unique();
            table.string("hostname").length(80);
            table.string("platform");
            table.string("daemon_version").length(40);
            table.timestamp("approved_at").nullable();
            table
                .foreign_id("approved_by_user_id")
                .nullable()
                .references("users")
                .null_on_delete();
            table
                .foreign_id("device_id")
                .nullable()
                .references("devices")
                .cascade_on_delete();
            table.timestamp("consumed_at").nullable();
            table.timestamps();
        })
        .await
}
