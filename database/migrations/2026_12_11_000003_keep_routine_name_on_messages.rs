use laravel::db::AnyTransaction;

/// The root of a `Firing` keeps the name of its `Routine`, so it still reads "Routine apagada · <name>" after the delete.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("messages", |table| {
            table.text("routine_name").nullable();
        })
        .await?;
    tx.query(
        "UPDATE messages SET routine_name = routines.name FROM routines WHERE routines.id = messages.routine_id",
    )
    .statement()
    .await?;

    Ok(())
}
