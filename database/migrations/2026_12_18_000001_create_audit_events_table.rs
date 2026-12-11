use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("audit_events", |table| {
            table.id();
            // No foreign keys: a row outlives its `Workspace` and its `User`, and a cascade would be an `UPDATE` or `DELETE`
            // on this table, which the trigger refuses.
            table.big_integer("workspace_id").nullable();
            table.big_integer("user_id");
            table.text("user_name");
            table.string("subject_type").length(32);
            table.big_integer("subject_id");
            table.text("subject_name");
            table.string("action").length(32);
            table.jsonb("before").nullable();
            table.jsonb("after").nullable();
            table.timestamp("created_at");

            table.index(["workspace_id", "created_at"]);
            table.index(["subject_type", "subject_id"]);
            table.index(["user_id"]);
        })
        .await?;
    // Statement-level, so an `UPDATE` or `DELETE` is refused even when it matches no row. No `TRUNCATE` trigger: the
    // test databases clear their tables with `TRUNCATE ... CASCADE`.
    tx.query(
        "CREATE FUNCTION audit_events_are_append_only() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             RAISE EXCEPTION 'audit_events só aceita INSERT';
         END;
         $$",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TRIGGER audit_events_append_only
         BEFORE UPDATE OR DELETE ON audit_events
         FOR EACH STATEMENT EXECUTE FUNCTION audit_events_are_append_only()",
    )
    .statement()
    .await?;

    Ok(())
}
