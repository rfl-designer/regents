use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE agents ADD COLUMN is_maestro BOOLEAN NOT NULL DEFAULT false")
        .statement()
        .await?;
    // Only the `Maestro` can be unbound: it has no `DeviceGrant` until an `Owner` or `Admin` binds it.
    tx.query("ALTER TABLE agents ALTER COLUMN device_grant_id DROP NOT NULL")
        .statement()
        .await?;
    tx.query(
        "ALTER TABLE agents ADD CONSTRAINT agents_unbound_only_maestro CHECK (device_grant_id IS NOT NULL OR is_maestro)",
    )
    .statement()
    .await?;
    tx.query("CREATE UNIQUE INDEX agents_one_maestro_per_workspace ON agents (workspace_id) WHERE is_maestro")
        .statement()
        .await?;
    // A `Run` keeps the `DeviceGrant` it started on, so it ends there even after the binding of its `Agent` changes.
    tx.query("ALTER TABLE runs ADD COLUMN device_grant_id BIGINT REFERENCES device_grants (id) ON DELETE SET NULL")
        .statement()
        .await?;
    tx.query(
        "UPDATE runs SET device_grant_id = agents.device_grant_id
         FROM agents
         WHERE agents.id = runs.agent_id AND runs.started_at IS NOT NULL",
    )
    .statement()
    .await?;

    Ok(())
}
