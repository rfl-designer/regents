use laravel::db::{self, AnyTransaction};

use crate::actions::mentions::mentioned_names;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // Who the `Message` mentioned when it was published. An edit does not touch it: it is the record of who was told.
    tx.query("ALTER TABLE messages ADD COLUMN mentions text[] NOT NULL DEFAULT '{}'")
        .statement()
        .await?;
    let rows = db::query!(tx, "SELECT id, body FROM messages WHERE body LIKE '%@%'")
        .select_as::<(i64, String)>()
        .await?;
    for (id, body) in rows {
        let joined = mentioned_names(&body).join(" ");
        db::query!(tx, "UPDATE messages SET mentions = string_to_array({joined}, ' ') WHERE id = {id}")
            .statement()
            .await?;
    }

    Ok(())
}
