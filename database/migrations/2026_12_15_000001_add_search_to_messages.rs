use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // The names of the `Attachment`s of the `Message`, kept by `attachments::link`, so the index finds a file by name.
    tx.query("ALTER TABLE messages ADD COLUMN file_names text NOT NULL DEFAULT ''")
        .statement()
        .await?;
    tx.query(
        "UPDATE messages SET file_names = names.joined
         FROM (SELECT message_id, string_agg(name, ' ' ORDER BY id) AS joined
               FROM attachments WHERE message_id IS NOT NULL GROUP BY message_id) names
         WHERE messages.id = names.message_id",
    )
    .statement()
    .await?;
    // A name such as `print-do-erro.png` is one token for the parser; the second part also splits it at symbols.
    tx.query(
        "ALTER TABLE messages ADD COLUMN search tsvector GENERATED ALWAYS AS (
             setweight(to_tsvector('simple', regents_unaccent(body)), 'A')
             || setweight(to_tsvector('simple', regents_unaccent(file_names)), 'B')
             || setweight(to_tsvector('simple', regexp_replace(regents_unaccent(file_names), '[^[:alnum:]]+', ' ', 'g')), 'B')
         ) STORED",
    )
    .statement()
    .await?;
    tx.query("CREATE INDEX messages_search_index ON messages USING gin (search)")
        .statement()
        .await?;

    Ok(())
}
