use laravel::db::{self, AnyTransaction};

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agent_sessions", |table| {
            table.boolean("reseed").default(false);
            table.integer("version").default(0);
            table.boolean("has_started").default(false);
        })
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table.integer("session_version").nullable();
            table.string("resumed_session_id").length(100).nullable();
            table.string("session_start").nullable();
            table.boolean("first_in_session").default(false);
        })
        .await?;

    db::query!(tx, "UPDATE agent_sessions SET has_started = true WHERE native_session_id IS NOT NULL")
        .update()
        .await?;

    Ok(())
}
