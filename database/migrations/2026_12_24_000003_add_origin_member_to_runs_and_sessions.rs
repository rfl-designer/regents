use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // The `Member` the `Maestro` acts for in this `Run` (Spec 4.2). Every `Run` records it; only the `Maestro` uses it.
    tx.query("ALTER TABLE runs ADD COLUMN origin_member_id BIGINT REFERENCES members (id) ON DELETE SET NULL")
        .statement()
        .await?;
    // One `Session` of the `Maestro` per origin `Member` in a scope; 0 is "no origin", the only key of other `Agent`s.
    tx.query("ALTER TABLE agent_sessions ADD COLUMN origin_member_id BIGINT NOT NULL DEFAULT 0")
        .statement()
        .await?;
    tx.query("ALTER TABLE agent_sessions DROP CONSTRAINT agent_sessions_agent_id_channel_id_unique")
        .statement()
        .await?;
    tx.query(
        "ALTER TABLE agent_sessions ADD CONSTRAINT agent_sessions_agent_id_channel_id_origin_member_id_unique
         UNIQUE (agent_id, channel_id, origin_member_id)",
    )
    .statement()
    .await?;

    Ok(())
}
