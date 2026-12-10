use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("attachments", |table| {
            table.id();
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
            // Null until the sender publishes the `Message`.
            table.foreign_id("message_id").nullable().constrained().cascade_on_delete();
            table.foreign_id("member_id").nullable().constrained().cascade_on_delete();
            table.foreign_id("agent_id").nullable().constrained().cascade_on_delete();
            table.string("name").length(255);
            table.big_integer("size");
            table.string("content_type").length(127);
            table.integer("width").nullable();
            table.integer("height").nullable();
            // Relative to `ATTACHMENTS_PATH`: `<workspace>/<random id>`.
            table.string("path").length(80);
            table.timestamp("created_at");

            table.index(["message_id"]);
            table.index(["created_at"]);
        })
        .await?;
    tx.query("ALTER TABLE attachments ADD CONSTRAINT attachments_one_sender CHECK ((member_id IS NULL) <> (agent_id IS NULL))")
        .statement()
        .await?;

    Ok(())
}
