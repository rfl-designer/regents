use laravel::db::{AnyTransaction, col};

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("messages", |table| {
            table.drop_check("messages_one_author");
            // A system notice has no author.
            table.check(
                "messages_at_most_one_author",
                col("member_id").is_null() | col("agent_id").is_null(),
            );
        })
        .await
}
