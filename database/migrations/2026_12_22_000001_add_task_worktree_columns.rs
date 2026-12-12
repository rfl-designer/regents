use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("devices", |table| {
            table.integer("protocol_minor").default(0);
        })
        .await?;
    tx.query("ALTER TABLE runs ADD COLUMN device_id BIGINT REFERENCES devices (id) ON DELETE SET NULL")
        .statement()
        .await?;
    tx.schema()
        .alter("runs", |table| {
            table.text("workdir").nullable();
        })
        .await?;
    tx.schema()
        .alter("agent_sessions", |table| {
            table.text("native_root").nullable();
        })
        .await?;

    Ok(())
}
