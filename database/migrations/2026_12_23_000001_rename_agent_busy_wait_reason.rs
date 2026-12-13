use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("UPDATE runs SET wait_reason = 'session_busy' WHERE wait_reason = 'agent_busy'")
        .statement()
        .await?;

    Ok(())
}
