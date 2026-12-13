use app::models::{InteractivePlan, InterviewStyle, Message, PlanState, Task};
use laravel::model::update;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use regents_protocol::run::FinishResult;
use serde_json::{Value, json};

use crate::boards::{Line, call, finish, fresh, line, plan_column, post, start_of, url};

async fn plan_of(task: &Task) -> laravel::Result<Option<InteractivePlan>> {
    InteractivePlan::query()
        .filter(InteractivePlan::task_id.eq(task.id))
        .first()
        .await
}

async fn create_in(
    app: &Application,
    line: &Line,
    column_id: i64,
    title: &str,
    style: Option<&str>,
) -> laravel::Result<Task> {
    let mut body = json!({ "column_id": column_id, "title": title, "description": "Planeje o login." });
    if let Some(style) = style {
        body["style"] = json!(style);
    }
    post(app, &line.world, "tasks", body).await.assert_redirect();

    Task::query().filter(Task::title.eq(title)).first_or_fail().await
}

async fn move_with(app: &Application, line: &Line, task: &Task, column_id: i64, style: Option<&str>) -> TestResponse {
    let mut body = json!({ "column_id": column_id });
    if let Some(style) = style {
        body["style"] = json!(style);
    }
    post(app, &line.world, &format!("tasks/{}/moves", task.id), body).await
}

pub(crate) fn plan_url(line: &Line, task: &Task, rest: &str) -> String {
    url(&line.world, &format!("tasks/{}/plan{rest}", task.id))
}

#[laravel::test]
async fn a_task_created_in_the_interactive_plan_gets_a_quadro_in_its_style(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let plan = plan_column().await?;

    let chosen = create_in(&app, &line, plan.id, "Mapa", Some("wayfinder")).await?;
    let quadro = plan_of(&chosen).await?.expect("a Quadro");
    assert_eq!(
        (quadro.style, quadro.state, quadro.round),
        (InterviewStyle::Wayfinder, PlanState::Open, 0)
    );

    let default = create_in(&app, &line, plan.id, "Padrão", None).await?;
    assert_eq!(
        plan_of(&default).await?.expect("a Quadro").style,
        InterviewStyle::GrillWithDocs
    );

    let elsewhere = create_in(&app, &line, line.backlog, "No Backlog", Some("grill_me")).await?;
    assert!(
        plan_of(&elsewhere).await?.is_none(),
        "only the InteractivePlan has a Quadro"
    );

    post(
        &app,
        &line.world,
        "tasks",
        json!({ "column_id": plan.id, "title": "Ruim", "style": "x" }),
    )
    .await
    .assert_status(422);

    Ok(())
}

#[laravel::test]
async fn the_quadro_survives_leaving_and_comes_back_open(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let plan = plan_column().await?;
    let task = create_in(&app, &line, plan.id, "Volta", Some("grill_me")).await?;
    let first = plan_of(&task).await?.expect("a Quadro");
    let mut closing = first.clone();
    update!(closing {
        state: PlanState::Closing
    })
    .await?;

    move_with(&app, &line, &task, line.backlog, None)
        .await
        .assert_redirect();
    assert_eq!(
        plan_of(&task).await?.expect("kept").state,
        PlanState::Closing,
        "leaving changes nothing"
    );
    move_with(&app, &line, &task, plan.id, Some("wayfinder"))
        .await
        .assert_redirect();

    let again = plan_of(&task).await?.expect("kept");
    assert_eq!(
        (again.id, again.state, again.style),
        (first.id, PlanState::Open, InterviewStyle::Wayfinder)
    );
    move_with(&app, &line, &task, line.backlog, None)
        .await
        .assert_redirect();
    move_with(&app, &line, &task, plan.id, None).await.assert_redirect();
    assert_eq!(
        plan_of(&task).await?.expect("kept").style,
        InterviewStyle::Wayfinder,
        "no style keeps the style"
    );

    Ok(())
}

#[laravel::test]
async fn a_rejection_back_to_the_interactive_plan_opens_the_quadro_again(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let plan = plan_column().await?;
    let task = create_in(&app, &line, plan.id, "Rejeitada", None).await?;
    let mut daemon = line.daemon().await;
    move_with(&app, &line, &task, line.build, None).await.assert_redirect();
    let mut closed = plan_of(&task).await?.expect("a Quadro");
    update!(closed {
        state: PlanState::Closed
    })
    .await?;

    let build = start_of(&mut daemon).await;
    let (ok, text) = call(
        &mut daemon,
        build.run_id,
        "reject_task",
        json!({ "reason": "Falta decidir o login." }),
    )
    .await;
    assert!(ok, "{text}");
    finish(&mut daemon, build.run_id, FinishResult::Completed).await;

    assert_eq!(fresh(&task).await?.column_id, plan.id);
    assert_eq!(plan_of(&task).await?.expect("kept").state, PlanState::Open);

    Ok(())
}

#[laravel::test]
async fn a_member_changes_the_style_only_in_the_interactive_plan(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let plan = plan_column().await?;
    let task = create_in(&app, &line, plan.id, "Estilo", None).await?;

    let body: Value = app
        .put(plan_url(&line, &task, ""))
        .acting_as(&line.world.owner)
        .json(json!({ "style": "grill_me" }))
        .await
        .assert_ok()
        .json();
    assert_eq!(body["style"], "grill_me");
    assert_eq!(plan_of(&task).await?.expect("a Quadro").style, InterviewStyle::GrillMe);
    let notice = Message::query()
        .filter(Message::channel_id.eq(task.channel_id))
        .order_by(Message::sequence.desc())
        .first_or_fail()
        .await?;
    assert_eq!(notice.body, "Estilo: grill-me");
    assert!(
        crate::boards::runs_in(&task).await?.is_empty(),
        "the change starts no Run"
    );

    move_with(&app, &line, &task, line.backlog, None)
        .await
        .assert_redirect();
    let refused: Value = app
        .put(plan_url(&line, &task, ""))
        .acting_as(&line.world.owner)
        .json(json!({ "style": "wayfinder" }))
        .await
        .assert_status(409)
        .json();
    assert_eq!(refused["message"], "A Task não está no InteractivePlan.");

    Ok(())
}

#[laravel::test]
async fn the_quadro_answers_in_json_to_who_sees_the_task(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let plan = plan_column().await?;
    let task = create_in(&app, &line, plan.id, "Leitura", None).await?;
    let none = create_in(&app, &line, line.backlog, "Sem Quadro", None).await?;
    let (_, outside) = line.world.other_members().await?;

    let body: Value = app
        .get(plan_url(&line, &task, ""))
        .acting_as(&line.world.owner)
        .await
        .assert_ok()
        .json();
    assert_eq!(
        (
            &body["style"],
            &body["state"],
            &body["round"],
            &body["editable"],
            &body["wiki_page"]
        ),
        (
            &json!("grill_with_docs"),
            &json!("open"),
            &json!(0),
            &json!(true),
            &Value::Null
        )
    );
    assert_eq!(body["nodes"], json!([]));

    app.get(plan_url(&line, &none, ""))
        .acting_as(&line.world.owner)
        .await
        .assert_not_found();
    app.get(plan_url(&line, &task, ""))
        .acting_as(&outside)
        .await
        .assert_not_found();
    app.put(plan_url(&line, &task, ""))
        .acting_as(&outside)
        .json(json!({ "style": "grill_me" }))
        .await
        .assert_not_found();

    Ok(())
}
