use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("user_totps", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.text("secret");
            table.timestamp("confirmed_at").nullable();
            table.big_integer("last_used_step").nullable();
            table.timestamp("created_at");
            table.timestamp("updated_at");

            table.unique(["user_id"]);
        })
        .await?;

    Ok(())
}
