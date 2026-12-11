use laravel::db::{self, AnyTransaction};

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agent_sessions", |table| {
            table.boolean("resume_lost").default(false);
        })
        .await?;

    // These sessions already count as new: without the mark their next `Run` would not get the `Wiki`.
    db::query!(
        tx,
        "UPDATE agent_sessions SET resume_lost = true WHERE native_session_id IS NOT NULL AND memory_revision IS NULL"
    )
    .update()
    .await?;

    Ok(())
}
