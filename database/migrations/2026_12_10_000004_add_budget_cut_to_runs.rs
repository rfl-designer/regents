use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("runs", |table| {
            // The `Budget` that cut the `Run` and its numbers at that moment: the count changes after the cut.
            table.json("budget_cut").nullable();
        })
        .await
}
