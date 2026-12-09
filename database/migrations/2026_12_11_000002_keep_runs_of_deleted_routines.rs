use laravel::db::AnyTransaction;

/// A deleted `Routine` takes its `Firing`s with it, but the `Run`s stay: their tokens count in the `Budget` of the window.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE runs DROP CONSTRAINT runs_routine_id_foreign,
         ADD CONSTRAINT runs_routine_id_foreign FOREIGN KEY (routine_id) REFERENCES routines (id) ON DELETE SET NULL",
    )
    .statement()
    .await?;

    Ok(())
}
