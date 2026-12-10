use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("messages", |table| {
            table.timestamp("edited_at").nullable();
            // A deleted `Message` stays as a marker: no text, no file names, no `Attachment`s.
            table.timestamp("deleted_at").nullable();
            table.foreign_id("deleted_by").nullable().references("members").null_on_delete();
        })
        .await
}
