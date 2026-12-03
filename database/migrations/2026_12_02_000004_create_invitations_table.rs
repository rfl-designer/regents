use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("invitations", |table| {
            table.id();
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
            table.string("role");
            table
                .foreign_id("created_by_member_id")
                .references("members")
                .cascade_on_delete();
            table.string("token_hash").length(64).unique();
            table.timestamp("expires_at");
            table.timestamp("accepted_at").nullable();
            table
                .foreign_id("accepted_by_user_id")
                .nullable()
                .references("users")
                .null_on_delete();
            table.timestamp("revoked_at").nullable();
            table.timestamps();
        })
        .await
}
