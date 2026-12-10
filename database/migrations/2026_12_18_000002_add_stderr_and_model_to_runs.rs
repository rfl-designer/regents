use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("runs", |table| {
            table.text("stderr").nullable();
            // The `Agent` may change its model while the `Run` runs or after it ends: the `Run` keeps the one it started with.
            table.string("model").length(100).nullable();
        })
        .await
}
