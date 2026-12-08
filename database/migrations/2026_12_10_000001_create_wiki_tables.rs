use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("CREATE EXTENSION IF NOT EXISTS unaccent").statement().await?;
    // `unaccent` is only STABLE, and a generated column needs an IMMUTABLE expression: the dictionary is fixed here.
    tx.query(
        "CREATE OR REPLACE FUNCTION regents_unaccent(text) RETURNS text
         LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT
         AS $$ SELECT public.unaccent('public.unaccent'::regdictionary, $1) $$",
    )
    .statement()
    .await?;

    tx.schema()
        .create("wiki_pages", |table| {
            table.id();
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
            // Null for a page of the `Workspace`.
            table.foreign_id("channel_id").nullable().constrained().cascade_on_delete();
            table.string("title").length(120);
            table.string("summary").length(200);
            table.text("content");
            table.integer("revision").default(1);
            table.timestamps();

            table.index(["workspace_id", "channel_id"]);
        })
        .await?;
    tx.query(
        "CREATE UNIQUE INDEX wiki_pages_scope_title_unique
         ON wiki_pages (workspace_id, coalesce(channel_id, 0), lower(title))",
    )
    .statement()
    .await?;
    tx.query(
        "ALTER TABLE wiki_pages ADD COLUMN search tsvector GENERATED ALWAYS AS (
             setweight(to_tsvector('simple', regents_unaccent(title)), 'A')
             || setweight(to_tsvector('simple', regents_unaccent(summary)), 'B')
             || setweight(to_tsvector('simple', regents_unaccent(content)), 'C')
         ) STORED",
    )
    .statement()
    .await?;
    tx.query("CREATE INDEX wiki_pages_search_index ON wiki_pages USING gin (search)")
        .statement()
        .await?;

    tx.schema()
        .create("wiki_page_revisions", |table| {
            table.id();
            table.foreign_id("wiki_page_id").constrained().cascade_on_delete();
            table.integer("revision");
            table.string("title").length(120);
            table.string("summary").length(200);
            table.text("content");
            table.foreign_id("member_id").nullable().constrained().null_on_delete();
            table.foreign_id("agent_id").nullable().constrained().null_on_delete();
            table.timestamp("created_at");

            table.unique(["wiki_page_id", "revision"]);
        })
        .await?;

    tx.schema()
        .create("agent_memories", |table| {
            table.id();
            table.foreign_id("agent_id").constrained().cascade_on_delete();
            table.unique(["agent_id"]);
            table.text("content");
            table.integer("revision").default(1);
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("agent_memory_revisions", |table| {
            table.id();
            table.foreign_id("agent_memory_id").constrained().cascade_on_delete();
            table.integer("revision");
            table.text("content");
            table.foreign_id("member_id").nullable().constrained().null_on_delete();
            table.foreign_id("agent_id").nullable().constrained().null_on_delete();
            table.timestamp("created_at");

            table.unique(["agent_memory_id", "revision"]);
        })
        .await?;

    tx.schema()
        .alter("agent_sessions", |table| {
            // The `AgentMemory` revision the last `Run` of this `Session` took.
            table.integer("memory_revision").nullable();
        })
        .await
}
