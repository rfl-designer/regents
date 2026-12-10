use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("notification_choices", |table| {
            // A choice with `until` in the past does not count: the level is read, never cleaned up. Null is permanent.
            table.timestamp("until").nullable();
        })
        .await
}
