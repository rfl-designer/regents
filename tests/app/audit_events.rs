use app::models::{AuditAction, AuditEvent, AuditSubject, User};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

async fn an_event(user: &User) -> laravel::Result<AuditEvent> {
    create!(AuditEvent {
        workspace_id: None::<i64>,
        user_id: user.id,
        user_name: user.name.as_str(),
        subject_type: AuditSubject::Agent,
        subject_id: 7,
        subject_name: "Ana Agente",
        action: AuditAction::Created,
        before: None::<db::Json<serde_json::Value>>,
        after: None::<db::Json<serde_json::Value>>,
        created_at: laravel::now(),
    })
    .await
}

#[laravel::test]
async fn the_database_refuses_to_change_or_delete_an_audit_event(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let event = an_event(&user).await?;
    let id = event.id;

    let updated = db::transaction(async |_| {
        db::query!("UPDATE audit_events SET subject_name = 'Outro' WHERE id = {id}")
            .update()
            .await
    })
    .await;
    let deleted =
        db::transaction(async |_| db::query!("DELETE FROM audit_events WHERE id = {id}").delete().await).await;

    assert!(updated.is_err(), "an UPDATE must be refused");
    assert!(deleted.is_err(), "a DELETE must be refused");
    app.assert_database_has(
        "audit_events",
        json!({ "id": id, "subject_name": "Ana Agente", "action": "created" }),
    )
    .await;

    Ok(())
}
