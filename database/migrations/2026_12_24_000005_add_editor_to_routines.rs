use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // The `Member` who last saved the instruction: the origin of its `Firing`s, so that an `Owner` or `Admin` who edits
    // another `Member`'s `Routine` does not fire it with that `Member`'s reach. Null until someone edits it.
    tx.query("ALTER TABLE routines ADD COLUMN editor_member_id BIGINT REFERENCES members (id) ON DELETE SET NULL")
        .statement()
        .await?;

    Ok(())
}
