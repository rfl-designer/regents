use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for statement in [
        "ALTER TABLE users ADD COLUMN tailscale_login varchar(255) UNIQUE, ADD COLUMN disabled_at timestamp",
        "ALTER TABLE workspaces ADD COLUMN onboarding_deferred jsonb NOT NULL DEFAULT '[]',
                                ADD COLUMN onboarding_hidden_at timestamp",
        // Encrypted, and only while the `Invitation` may still be used: whoever invites copies the link again.
        "ALTER TABLE invitations ADD COLUMN token text",
        // The host CLI writes events with no `User`.
        "ALTER TABLE audit_events ALTER COLUMN user_id DROP NOT NULL",
        // A `Workspace` that already ran an `Agent` does not need the guide.
        "UPDATE workspaces SET onboarding_hidden_at = now() AT TIME ZONE 'UTC'
         WHERE id IN (SELECT channels.workspace_id FROM runs JOIN channels ON channels.id = runs.channel_id
                      WHERE runs.status = 'completed')",
    ] {
        tx.query(statement).statement().await?;
    }

    Ok(())
}
