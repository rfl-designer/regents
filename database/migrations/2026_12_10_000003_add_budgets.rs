use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for table_name in ["agents", "device_grants"] {
        tx.schema()
            .alter(table_name, |table| {
                // The ceiling in tokens (`input + cache_write + output`) and the calendar window it counts in.
                table.big_integer("budget_tokens").nullable();
                table.string("budget_window").nullable();
            })
            .await?;
    }

    tx.schema()
        .alter("workspaces", |table| {
            table.text("timezone").default("America/Sao_Paulo");
        })
        .await
}
