use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // A `Dúvida` and its answer belong to a node of a `Quadro`; the node may go, the `Message` stays in the thread.
    tx.query(
        "ALTER TABLE messages ADD COLUMN decision_node_id BIGINT REFERENCES decision_nodes (id) ON DELETE SET NULL",
    )
    .statement()
    .await?;
    tx.query("ALTER TABLE messages ADD COLUMN doubt_answered_at TIMESTAMP(6) NULL")
        .statement()
        .await?;

    Ok(())
}
