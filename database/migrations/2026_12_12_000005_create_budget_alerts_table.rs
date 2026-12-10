use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // The only trace of the push at 100%: one row per `Budget` and window, taken before the push leaves.
    tx.schema()
        .create("budget_alerts", |table| {
            table.id();
            table.string("scope").length(16);
            table.big_integer("subject_id");
            table.timestamp("window_ends_at");
            table.timestamps();

            table.unique(["scope", "subject_id", "window_ends_at"]);
        })
        .await
}
