use laravel::db::AnyTransaction;

pub async fn migrate(_tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    crate::actions::interactive_plans::rename_old_styles().await
}
