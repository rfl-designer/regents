use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("setup_tokens", |table| {
            table.id();
            table.string("token_hash").length(64).unique();
            table.timestamp("expires_at");
            table.timestamp("used_at").nullable();
            table.timestamp("superseded_at").nullable();
            table.timestamps();
        })
        .await
}
