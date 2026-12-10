use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            // IANA zone of the `DoNotDisturb`; null follows the first `Workspace` of the `User`.
            table.string("timezone").length(64).nullable();
            table.boolean("hide_preview").default(false);
            // The manual period ends at this instant; a far instant stands for "until I turn it off".
            table.timestamp("dnd_until").nullable();
            // The recurring period: minutes after local midnight, null `dnd_from` means off; `dnd_days` marks Monday as bit 0.
            table.integer("dnd_from").nullable();
            table.integer("dnd_to").nullable();
            table.integer("dnd_days").default(0);
        })
        .await
}
