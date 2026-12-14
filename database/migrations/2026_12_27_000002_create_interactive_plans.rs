use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("interactive_plans", |table| {
            table.id();
            table.foreign_id("task_id").constrained().cascade_on_delete();
            table.unique(["task_id"]);
            table.string("style");
            table.string("state").default("open");
            table.integer("round").default(0);
            table.text("destination").nullable();
            table
                .foreign_id("wiki_page_id")
                .nullable()
                .references("wiki_pages")
                .null_on_delete();
            table.timestamp("confirmed_at").nullable();
            table.timestamp("document_at").nullable();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("decision_nodes", |table| {
            table.id();
            table.foreign_id("interactive_plan_id").constrained().cascade_on_delete();
            table
                .foreign_id("parent_id")
                .nullable()
                .references("decision_nodes")
                .cascade_on_delete();
            table.string("kind");
            table.string("situation");
            table.string("title").length(120);
            table.text("question");
            table.json("options").default("[]");
            table.string("recommended").length(1).nullable();
            table.text("reason").nullable();
            table.text("resolution").nullable();
            table.string("answer_option").length(1).nullable();
            table.text("answer_text").nullable();
            table
                .foreign_id("answered_by_member_id")
                .nullable()
                .references("members")
                .null_on_delete();
            table.integer("answered_round").nullable();
            table.foreign_id("resolved_run_id").nullable().references("runs").null_on_delete();
            table.string("draft_option").length(1).nullable();
            table.text("draft_text").nullable();
            table
                .foreign_id("draft_member_id")
                .nullable()
                .references("members")
                .null_on_delete();
            table.timestamps();

            table.index(["interactive_plan_id"]);
        })
        .await?;

    tx.schema()
        .create("decision_node_dependencies", |table| {
            table.id();
            table.foreign_id("decision_node_id").constrained().cascade_on_delete();
            table
                .foreign_id("depends_on_id")
                .references("decision_nodes")
                .cascade_on_delete();
            table
                .unique(["decision_node_id", "depends_on_id"])
                .name("decision_node_dependencies_pair_unique");
        })
        .await
}
