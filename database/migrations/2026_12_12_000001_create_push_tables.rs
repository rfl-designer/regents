use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // One row: the key the server signs its Web Push with, made on the first send.
    tx.schema()
        .create("vapid_secrets", |table| {
            table.id();
            // Always true and unique: a second row cannot exist.
            table.boolean("singleton").default(true);
            table.text("pkcs8");
            table.timestamps();

            table.unique(["singleton"]);
        })
        .await?;

    tx.schema()
        .create("push_subscriptions", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.text("endpoint").unique();
            table.string("p256dh").length(200);
            table.string("auth").length(100);
            table.string("browser").length(120);
            table.timestamp("last_success_at").nullable();
            table.timestamps();

            table.index(["user_id", "created_at"]);
        })
        .await?;

    tx.schema()
        .alter("approval_requests", |table| {
            // Set once, by the claim that sends the reminder of the last minutes.
            table.timestamp("reminded_at").nullable();
        })
        .await
}
