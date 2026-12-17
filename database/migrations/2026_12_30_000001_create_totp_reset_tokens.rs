use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("totp_reset_tokens", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("token_hash").length(64).unique();
            table.timestamp("expires_at");
            table.timestamp("used_at").nullable();
            table.timestamp("superseded_at").nullable();
            table.timestamps();

            table.index(["user_id"]);
        })
        .await
}
