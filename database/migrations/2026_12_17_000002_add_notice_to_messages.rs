use laravel::db::{self, AnyTransaction};
use laravel::time::Timestamp;

use crate::models::Notice;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // What Regents says in a `Message`, as a kind and its values; `body` keeps the Portuguese text.
    tx.query("ALTER TABLE messages ADD COLUMN notice jsonb").statement().await?;
    // The same for the reason of a `Firing` that a `Budget` dropped.
    tx.query("ALTER TABLE routine_firings ADD COLUMN notice jsonb")
        .statement()
        .await?;

    let rows = db::query!(
        tx,
        "SELECT messages.id, messages.body, messages.created_at, workspaces.timezone
         FROM messages
         JOIN channels ON channels.id = messages.channel_id
         JOIN workspaces ON workspaces.id = channels.workspace_id
         WHERE messages.deleted_at IS NULL AND messages.body <> ''
           AND (messages.body LIKE '@% não rodou: %'
                OR messages.body LIKE 'Moveu para **%' OR messages.body LIKE 'Criou a Task em **%' OR messages.body LIKE 'Aprovou. Passou para **%'
                OR messages.body LIKE 'Devolveu para **%' OR messages.body LIKE 'Concluiu a etapa. Passou para **%'
                OR messages.body IN ('Pausou a Task.', 'Retomou a Task.', 'Pediu mais uma rodada.'))"
    )
    .select_as::<(i64, String, Timestamp, String)>()
    .await?;
    for (id, body, created_at, timezone) in rows {
        let Some(notice) = Notice::recognize(&body, created_at, &timezone) else {
            continue;
        };
        let notice = serde_json::to_string(&notice).map_err(|error| laravel::Error::msg(error.to_string()))?;
        db::query!(tx, "UPDATE messages SET notice = {notice}::jsonb WHERE id = {id}")
            .statement()
            .await?;
    }

    Ok(())
}
