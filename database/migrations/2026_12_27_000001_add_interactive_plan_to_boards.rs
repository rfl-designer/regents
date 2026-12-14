use laravel::db::AnyTransaction;

pub async fn migrate(_tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    crate::actions::boards::add_interactive_plan_to_every_board().await
}
