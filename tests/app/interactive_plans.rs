use app::actions::interactive_plans::{rename_old_kinds, rename_old_styles};
use app::actions::wiki::{self, Writer};
use app::models::{
    DecisionNode, DecisionNodeDependency, InteractivePlan, InterviewStyle, Member, Message, NodeKind, NodeSituation,
    PlanState, Run, Task, User, WikiPage,
};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use regents_protocol::run::FinishResult;
use serde_json::{Value, json};

use crate::boards::{Line, call, finish, fresh, line, names, plan_column, post, runs_in, start_of, thread, tool, url};
use crate::support::fake_daemon::FakeDaemon;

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

    let chosen = create_in(&app, &line, plan.id, "Mapa", Some("desbravar")).await?;
    let quadro = plan_of(&chosen).await?.expect("a Quadro");
    assert_eq!(
        (quadro.style, quadro.state, quadro.round),
        (InterviewStyle::Desbravar, PlanState::Open, 0)
    );

    let default = create_in(&app, &line, plan.id, "Padrão", None).await?;
    assert_eq!(
        plan_of(&default).await?.expect("a Quadro").style,
        InterviewStyle::Alinhar
    );

    let elsewhere = create_in(&app, &line, line.backlog, "No Backlog", Some("alinhar")).await?;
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
    let task = create_in(&app, &line, plan.id, "Volta", Some("alinhar")).await?;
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
    move_with(&app, &line, &task, plan.id, Some("desbravar"))
        .await
        .assert_redirect();

    let again = plan_of(&task).await?.expect("kept");
    assert_eq!(
        (again.id, again.state, again.style),
        (first.id, PlanState::Open, InterviewStyle::Desbravar)
    );
    move_with(&app, &line, &task, line.backlog, None)
        .await
        .assert_redirect();
    move_with(&app, &line, &task, plan.id, None).await.assert_redirect();
    assert_eq!(
        plan_of(&task).await?.expect("kept").style,
        InterviewStyle::Desbravar,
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
        .json(json!({ "style": "desbravar" }))
        .await
        .assert_ok()
        .json();
    assert_eq!(body["style"], "desbravar");
    assert_eq!(
        plan_of(&task).await?.expect("a Quadro").style,
        InterviewStyle::Desbravar
    );
    let notice = Message::query()
        .filter(Message::channel_id.eq(task.channel_id))
        .order_by(Message::sequence.desc())
        .first_or_fail()
        .await?;
    assert_eq!(notice.body, "Estilo: desbravar");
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
        .json(json!({ "style": "alinhar" }))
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
        (&json!("alinhar"), &json!("open"), &json!(0), &json!(true), &Value::Null)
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
        .json(json!({ "style": "desbravar" }))
        .await
        .assert_not_found();

    Ok(())
}

/// A `Task` in the InteractivePlan of `qa`, with the first `Run` of the interview started.
struct Interview {
    line: Line,
    task: Task,
    daemon: FakeDaemon,
    run_id: i64,
}

async fn interview(app: &Application, style: &str) -> laravel::Result<Interview> {
    let line = line(app).await?;
    let plan = plan_column().await?;
    app.put(url(&line.world, &format!("columns/{}", plan.id)))
        .acting_as(&line.world.owner)
        .json(json!({ "name": "InteractivePlan", "kind": "interactive_plan", "agent_id": line.qa.id, "instruction": "Entreviste o Member.", "next_column_id": line.backlog }))
        .await
        .assert_redirect();
    let mut daemon = line.daemon().await;
    let task = create_in(app, &line, plan.id, "Login", Some(style)).await?;
    let run_id = start_of(&mut daemon).await.run_id;

    Ok(Interview {
        line,
        task,
        daemon,
        run_id,
    })
}

impl Interview {
    async fn write(&mut self, nodes: Value) -> (bool, String) {
        call(
            &mut self.daemon,
            self.run_id,
            "plan_write_nodes",
            json!({ "nodes": nodes }),
        )
        .await
    }

    async fn refused(&mut self, nodes: Value, part: &str) {
        let (ok, text) = self.write(nodes).await;
        assert!(!ok, "expected a refusal with {part:?}, got {text}");
        assert!(text.contains(part), "expected {part:?} in {text}");
    }

    async fn change_style(&self, app: &Application, style: &str) {
        app.put(plan_url(&self.line, &self.task, ""))
            .acting_as(&self.line.world.owner)
            .json(json!({ "style": style }))
            .await
            .assert_ok();
    }

    async fn plan(&self) -> laravel::Result<InteractivePlan> {
        Ok(plan_of(&self.task).await?.expect("a Quadro"))
    }

    async fn nodes(&self) -> laravel::Result<Vec<DecisionNode>> {
        DecisionNode::query()
            .filter(DecisionNode::interactive_plan_id.eq(self.plan().await?.id))
            .order_by(DecisionNode::id)
            .get()
            .await
    }

    async fn node(&self, title: &str) -> laravel::Result<DecisionNode> {
        DecisionNode::query()
            .filter(DecisionNode::title.eq(title))
            .first_or_fail()
            .await
    }
}

fn question(reference: &str, depends_on: Value) -> Value {
    json!({
        "ref": reference,
        "kind": "question",
        "title": format!("Pergunta {reference}"),
        "question": "Como entra o Member?",
        "options": [
            { "key": "A", "label": "Senha", "consequence": "Mais um formulário." },
            { "key": "B", "label": "Link", "consequence": "Depende do e-mail." },
        ],
        "recommended": "B",
        "depends_on": depends_on,
    })
}

fn ticket(reference: &str, kind: &str) -> Value {
    json!({ "ref": reference, "kind": kind, "title": format!("Ticket {reference}"), "question": "O que falta saber?" })
}

#[laravel::test]
async fn only_the_run_of_the_interactive_plan_has_the_tools_of_the_quadro(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "alinhar").await?;
    let tools = names(&mut interview.daemon, interview.run_id).await;
    assert!(tools.contains(&"plan_read".to_owned()), "{tools:?}");
    assert!(tools.contains(&"plan_write_nodes".to_owned()), "{tools:?}");

    let line = &interview.line;
    let elsewhere = line.create(&app, line.build, "Implementar").await?;
    let build = start_of(&mut interview.daemon).await;
    assert_eq!(runs_in(&elsewhere).await?.len(), 1);
    let tools = names(&mut interview.daemon, build.run_id).await;
    assert!(!tools.iter().any(|name| name.starts_with("plan_")), "{tools:?}");
    let (ok, text) = call(&mut interview.daemon, build.run_id, "plan_read", json!({})).await;
    assert!(!ok, "{text}");

    finish(&mut interview.daemon, build.run_id, FinishResult::Completed).await;
    line.say(&app, &interview.task, "@dev o que acha?").await;
    let other = start_of(&mut interview.daemon).await;
    assert_eq!(Run::find_or_fail(other.run_id).await?.agent_id, line.dev.id);
    let tools = names(&mut interview.daemon, other.run_id).await;
    assert!(!tools.iter().any(|name| name.starts_with("plan_")), "{tools:?}");

    Ok(())
}

#[laravel::test]
async fn the_agent_writes_nodes_that_cite_each_other_and_the_quadro_shows_them(
    app: Application,
) -> laravel::Result<()> {
    let mut interview = interview(&app, "alinhar").await?;

    let (ok, text) = interview
        .write(json!([
            question("c", json!(["b"])),
            question("a", json!([])),
            question("b", json!(["a"])),
        ]))
        .await;
    assert!(ok, "{text}");
    let (a, b, c) = (
        interview.node("Pergunta a").await?,
        interview.node("Pergunta b").await?,
        interview.node("Pergunta c").await?,
    );
    assert!(text.contains(&format!("ref a is node {}", a.id)), "{text}");

    let body: Value = app
        .get(plan_url(&interview.line, &interview.task, ""))
        .acting_as(&interview.line.world.owner)
        .await
        .assert_ok()
        .json();
    let nodes = body["nodes"].as_array().expect("nodes");
    assert_eq!(nodes.len(), 3);
    let shown = |id: i64| nodes.iter().find(|node| node["id"] == json!(id)).expect("the node");
    assert_eq!(shown(c.id)["depends_on"], json!([b.id]));
    assert_eq!(shown(b.id)["depends_on"], json!([a.id]));
    assert_eq!(shown(a.id)["recommended"], json!("B"));
    assert_eq!(shown(a.id)["situation"], json!("open"));

    let (ok, read) = call(&mut interview.daemon, interview.run_id, "plan_read", json!({})).await;
    assert!(ok, "{read}");
    let read: Value = serde_json::from_str(&read).expect("json");
    assert_eq!(read["nodes"].as_array().map(Vec::len), Some(3));
    assert_eq!(read["doubts"], json!([]));
    assert!(read["nodes"][0].get("draft").is_none());

    Ok(())
}

#[laravel::test]
async fn a_refused_write_saves_no_part_of_the_call(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "alinhar").await?;
    let (ok, text) = interview
        .write(json!([
            question("a", json!([])),
            question("b", json!(["a"])),
            question("c", json!(["b"])),
            question("d", json!([])),
        ]))
        .await;
    assert!(ok, "{text}");
    let (a, c, d) = (
        interview.node("Pergunta a").await?,
        interview.node("Pergunta c").await?,
        interview.node("Pergunta d").await?,
    );
    let (ok, text) = interview
        .write(json!([{ "id": d.id, "situation": "discarded", "reason": "Ficou sem uso." }]))
        .await;
    assert!(ok, "{text}");
    let mut settled = interview.node("Pergunta b").await?;
    let foreign = {
        let other = create_in(&app, &interview.line, interview.line.backlog, "Outra", None).await?;
        let plan = create!(InteractivePlan {
            task_id: other.id,
            style: InterviewStyle::Alinhar,
        })
        .await?;
        create!(DecisionNode {
            interactive_plan_id: plan.id,
            kind: NodeKind::Question,
            situation: NodeSituation::Open,
            title: "De outro Quadro".to_owned(),
            question: "?".to_owned(),
        })
        .await?
    };
    let before = interview.nodes().await?.len();

    interview
        .refused(
            json!([question("novo", json!([])), { "id": a.id, "depends_on": [c.id] }]),
            "cycle",
        )
        .await;
    interview
        .refused(json!([question("novo", json!([d.id]))]), "discarded")
        .await;
    interview
        .refused(json!([question("novo", json!([foreign.id]))]), "not on this Quadro")
        .await;
    interview
        .refused(json!([{ "id": foreign.id, "title": "Meu" }]), "not on this Quadro")
        .await;
    update!(settled {
        situation: NodeSituation::Settled
    })
    .await?;
    interview
        .refused(json!([{ "id": settled.id, "title": "Outra" }]), "settled")
        .await;
    interview
        .refused(json!([{ "id": a.id, "kind": "task" }]), "the kind of node")
        .await;
    interview
        .refused(json!([{ "id": a.id, "situation": "fog" }]), "from open to fog")
        .await;
    interview
        .refused(
            json!([question("novo", json!([])), { "id": a.id, "recommended": "E" }]),
            "Node 2: `recommended` E",
        )
        .await;
    interview
        .refused(json!([ticket("pesquisa", "research")]), "has no node of kind research")
        .await;
    let many: Vec<Value> = (0..31).map(|at| question(&format!("n{at}"), json!([]))).collect();
    interview.refused(json!(many), "1 to 30 nodes").await;

    assert_eq!(interview.nodes().await?.len(), before, "no refusal saves a node");
    assert_eq!(interview.node("Pergunta a").await?.recommended.as_deref(), Some("B"));
    assert!(dependencies(a.id).await?.is_empty());

    Ok(())
}

async fn dependencies(node_id: i64) -> laravel::Result<Vec<i64>> {
    Ok(DecisionNodeDependency::query()
        .filter(DecisionNodeDependency::decision_node_id.eq(node_id))
        .get()
        .await?
        .into_iter()
        .map(|edge| edge.depends_on_id)
        .collect())
}

#[laravel::test]
async fn a_parent_is_an_interview_ticket(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "desbravar").await?;
    let mut child = question("filha", json!([]));
    child["parent"] = json!("pesquisa");

    interview
        .refused(
            json!([ticket("pesquisa", "research"), child]),
            "the parent is not an interview ticket.",
        )
        .await;
    assert!(interview.nodes().await?.is_empty());

    child["parent"] = json!("conversa");
    let (ok, text) = interview.write(json!([ticket("conversa", "interview"), child])).await;
    assert!(ok, "{text}");
    let parent = interview.node("Ticket conversa").await?;
    assert_eq!(interview.node("Pergunta filha").await?.parent_id, Some(parent.id));

    Ok(())
}

#[laravel::test]
async fn a_run_of_the_desbravar_resolves_one_ticket_besides_research(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "desbravar").await?;
    let mut child = question("filha", json!([]));
    child["parent"] = json!("conversa");
    let (ok, text) = call(
        &mut interview.daemon,
        interview.run_id,
        "plan_write_nodes",
        json!({ "destination": "Uma Spec do login.", "nodes": [
            ticket("r1", "research"),
            ticket("r2", "research"),
            ticket("t", "task"),
            ticket("p", "task"),
            ticket("sem", "task"),
            ticket("conversa", "interview"),
            child,
        ] }),
    )
    .await;
    assert!(ok, "{text}");
    assert_eq!(
        interview.plan().await?.destination.as_deref(),
        Some("Uma Spec do login.")
    );
    let id = |node: DecisionNode| node.id;
    let (r1, r2, t, p, sem, conversa) = (
        id(interview.node("Ticket r1").await?),
        id(interview.node("Ticket r2").await?),
        id(interview.node("Ticket t").await?),
        id(interview.node("Ticket p").await?),
        id(interview.node("Ticket sem").await?),
        id(interview.node("Ticket conversa").await?),
    );
    for title in ["Ticket t", "Ticket p"] {
        let mut answered = interview.node(title).await?;
        update!(answered {
            answer_text: Some("Feito.".to_owned()),
            answered_by_member_id: Some(interview.line.world.member.id),
            answered_round: Some(1),
        })
        .await?;
    }

    let (ok, text) = interview
        .write(json!([
            { "id": r1, "resolution": "A API aceita OAuth." },
            { "id": r2, "resolution": "O limite é 100 por minuto." },
        ]))
        .await;
    assert!(ok, "{text}");
    interview
        .refused(
            json!([{ "id": sem, "resolution": "Pronto." }]),
            "after a person answers",
        )
        .await;
    interview
        .refused(
            json!([{ "id": conversa, "resolution": "Decidido." }]),
            "this interview ticket resolves only when its questions are settled",
        )
        .await;
    let (ok, text) = interview
        .write(json!([{ "id": t, "resolution": "Conta criada." }]))
        .await;
    assert!(ok, "{text}");
    interview
        .refused(
            json!([{ "id": p, "resolution": "Gostaram." }]),
            "one ticket besides research",
        )
        .await;

    let resolved = interview.node("Ticket t").await?;
    assert_eq!(
        (resolved.situation, resolved.resolved_run_id),
        (NodeSituation::Settled, Some(interview.run_id))
    );
    assert_eq!(interview.node("Ticket p").await?.situation, NodeSituation::Open);

    Ok(())
}

#[laravel::test]
async fn after_a_change_to_alinhar_the_tickets_that_exist_still_resolve(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "desbravar").await?;
    let (ok, text) = interview
        .write(json!([ticket("r", "research"), ticket("t", "task")]))
        .await;
    assert!(ok, "{text}");
    app.put(plan_url(&interview.line, &interview.task, ""))
        .acting_as(&interview.line.world.owner)
        .json(json!({ "style": "alinhar" }))
        .await
        .assert_ok();
    let (research, task) = (
        interview.node("Ticket r").await?.id,
        interview.node("Ticket t").await?.id,
    );

    let (ok, text) = interview
        .write(json!([
            { "id": research, "resolution": "Achado." },
            { "id": task, "situation": "discarded", "reason": "O estilo mudou." },
        ]))
        .await;
    assert!(ok, "{text}");
    assert_eq!(interview.node("Ticket r").await?.situation, NodeSituation::Settled);
    assert_eq!(interview.node("Ticket t").await?.situation, NodeSituation::Discarded);
    interview
        .refused(json!([ticket("novo", "task")]), "has no node of kind task")
        .await;

    Ok(())
}

#[laravel::test]
async fn after_a_change_to_alinhar_two_tickets_resolve_in_one_run(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "desbravar").await?;
    let owner = interview.line.world.owner.clone();
    let (ok, text) = interview.write(json!([ticket("a", "task"), ticket("b", "task")])).await;
    assert!(ok, "{text}");
    finish(&mut interview.daemon, interview.run_id, FinishResult::Completed).await;
    let (a, b) = (
        interview.node("Ticket a").await?.id,
        interview.node("Ticket b").await?.id,
    );
    for id in [a, b] {
        interview
            .draft(&app, &owner, id, json!({ "text": "Feito." }))
            .await
            .assert_ok();
    }
    interview.send(&app).await.assert_ok();
    app.put(interview.at(""))
        .acting_as(&owner)
        .json(json!({ "style": "alinhar" }))
        .await
        .assert_ok();
    interview.run_id = start_of(&mut interview.daemon).await.run_id;

    let (ok, text) = interview
        .write(json!([
            { "id": a, "resolution": "Conta criada." },
            { "id": b, "resolution": "Senha definida." },
        ]))
        .await;
    assert!(ok, "{text}");
    assert_eq!(
        (
            interview.node("Ticket a").await?.situation,
            interview.node("Ticket b").await?.situation
        ),
        (NodeSituation::Settled, NodeSituation::Settled)
    );

    Ok(())
}

#[laravel::test]
async fn an_old_style_is_refused(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let plan = plan_column().await?;
    for old in ["grill_me", "grill_with_docs", "wayfinder"] {
        post(
            &app,
            &line.world,
            "tasks",
            json!({ "column_id": plan.id, "title": "Antiga", "style": old }),
        )
        .await
        .assert_status(422);
    }
    assert!(Task::query().filter(Task::title.eq("Antiga")).first().await?.is_none());

    let task = create_in(&app, &line, plan.id, "Quadro", None).await?;
    app.put(plan_url(&line, &task, ""))
        .acting_as(&line.world.owner)
        .json(json!({ "style": "wayfinder" }))
        .await
        .assert_status(422);
    assert_eq!(plan_of(&task).await?.expect("a Quadro").style, InterviewStyle::Alinhar);

    Ok(())
}

#[laravel::test]
async fn only_a_map_of_the_desbravar_takes_a_destination(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "alinhar").await?;
    let (ok, text) = call(
        &mut interview.daemon,
        interview.run_id,
        "plan_write_nodes",
        json!({ "destination": "Uma Spec do login.", "nodes": [question("a", json!([]))] }),
    )
    .await;

    assert!(!ok, "expected a refusal, got {text}");
    assert!(
        text.contains("Only a map of the style desbravar has a `destination`."),
        "{text}"
    );
    assert_eq!(interview.plan().await?.destination, None);
    assert!(interview.nodes().await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn the_migration_renames_the_old_styles(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let plan = plan_column().await?;
    let mut ids = Vec::new();
    for (title, old) in [("Um", "grill_me"), ("Dois", "grill_with_docs"), ("Tres", "wayfinder")] {
        let task = create_in(&app, &line, plan.id, title, None).await?;
        let task_id = task.id;
        db::query!("UPDATE interactive_plans SET style = {old} WHERE task_id = {task_id}")
            .update()
            .await?;
        ids.push(task);
    }

    rename_old_styles().await?;
    rename_old_styles().await?;

    let mut styles = Vec::new();
    for task in &ids {
        styles.push(plan_of(task).await?.expect("a Quadro").style);
    }
    assert_eq!(
        styles,
        [
            InterviewStyle::Alinhar,
            InterviewStyle::Alinhar,
            InterviewStyle::Desbravar
        ]
    );

    Ok(())
}

#[laravel::test]
async fn the_kinds_prototype_and_grilling_are_refused(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "desbravar").await?;
    for style in ["desbravar", "alinhar"] {
        interview.change_style(&app, style).await;
        for old in ["prototype", "grilling"] {
            interview
                .refused(json!([ticket("antigo", old)]), &format!("unknown variant `{old}`"))
                .await;
        }
    }
    assert!(interview.nodes().await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_question_takes_an_interview_parent_in_both_styles(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "desbravar").await?;
    let (ok, text) = interview
        .write(json!([
            ticket("conversa", "interview"),
            ticket("t", "task"),
            ticket("r", "research")
        ]))
        .await;
    assert!(ok, "{text}");
    let parent = interview.node("Ticket conversa").await?.id;
    let others = [
        interview.node("Ticket t").await?.id,
        interview.node("Ticket r").await?.id,
    ];

    for style in ["desbravar", "alinhar"] {
        interview.change_style(&app, style).await;
        let mut child = question(style, json!([]));
        for other in others {
            child["parent"] = json!(other);
            interview
                .refused(json!([child]), "the parent is not an interview ticket.")
                .await;
        }
        child["parent"] = json!(parent);
        let (ok, text) = interview.write(json!([child])).await;
        assert!(ok, "{text}");
        assert_eq!(
            interview.node(&format!("Pergunta {style}")).await?.parent_id,
            Some(parent)
        );
    }

    Ok(())
}

#[laravel::test]
async fn an_interview_ticket_resolves_once_its_questions_are_settled_or_discarded(
    app: Application,
) -> laravel::Result<()> {
    let mut interview = interview(&app, "desbravar").await?;
    let (mut a, mut b) = (question("a", json!([])), question("b", json!([])));
    a["parent"] = json!("conversa");
    b["parent"] = json!("conversa");
    let (ok, text) = interview.write(json!([ticket("conversa", "interview"), a, b])).await;
    assert!(ok, "{text}");
    let (a, b, conversa) = (
        interview.node("Pergunta a").await?.id,
        interview.node("Pergunta b").await?.id,
        interview.node("Ticket conversa").await?.id,
    );
    let resolution = json!([{ "id": conversa, "resolution": "Decidido." }]);

    let mut settled = DecisionNode::find_or_fail(a).await?;
    update!(settled {
        situation: NodeSituation::Settled,
    })
    .await?;
    interview
        .refused(resolution.clone(), "only when its questions are settled")
        .await;
    let (ok, text) = interview
        .write(json!([{ "id": b, "situation": "discarded", "reason": "A resposta de a basta." }]))
        .await;
    assert!(ok, "{text}");
    let (ok, text) = interview.write(resolution).await;
    assert!(ok, "{text}");
    assert_eq!(
        DecisionNode::find_or_fail(conversa).await?.situation,
        NodeSituation::Settled
    );

    Ok(())
}

#[laravel::test]
async fn fog_and_out_of_scope_work_in_both_styles(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "desbravar").await?;
    for style in ["desbravar", "alinhar"] {
        interview.change_style(&app, style).await;
        let (vague, precise) = (format!("vaga-{style}"), format!("precisa-{style}"));
        let mut fog = question(&vague, json!([]));
        fog["situation"] = json!("fog");
        let (ok, text) = interview.write(json!([fog, question(&precise, json!([]))])).await;
        assert!(ok, "{text}");
        let open = interview.node(&format!("Pergunta {precise}")).await?;
        assert_eq!(open.situation, NodeSituation::Open);

        let (ok, text) = interview
            .write(json!([{ "id": open.id, "situation": "out_of_scope" }]))
            .await;
        assert!(ok, "{text}");
        assert_eq!(
            (
                interview.node(&format!("Pergunta {vague}")).await?.situation,
                interview.node(&format!("Pergunta {precise}")).await?.situation
            ),
            (NodeSituation::Fog, NodeSituation::OutOfScope)
        );
    }

    Ok(())
}

#[laravel::test]
async fn the_schema_of_plan_write_nodes_lists_the_four_kinds(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "alinhar").await?;
    let listed = tool(&mut interview.daemon, interview.run_id, "tools/list", json!({})).await;
    let write = listed["tools"]
        .as_array()
        .expect("a tool list")
        .iter()
        .find(|tool| tool["name"] == "plan_write_nodes")
        .expect("plan_write_nodes");
    let node = &write["inputSchema"]["properties"]["nodes"]["items"]["properties"];

    assert_eq!(
        node["kind"]["enum"],
        json!(["question", "research", "interview", "task"])
    );
    assert_eq!(
        node["parent"]["description"],
        json!("The interview ticket this question belongs to: an id or a ref.")
    );

    Ok(())
}

#[laravel::test]
async fn the_migration_renames_the_old_kinds(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "desbravar").await?;
    let (ok, text) = interview
        .write(json!([
            ticket("conversa", "task"),
            ticket("prova", "research"),
            ticket("r", "research"),
            question("q", json!([]))
        ]))
        .await;
    assert!(ok, "{text}");
    for (title, old) in [("Ticket conversa", "grilling"), ("Ticket prova", "prototype")] {
        db::query!("UPDATE decision_nodes SET kind = {old} WHERE title = {title}")
            .update()
            .await?;
    }

    rename_old_kinds().await?;
    rename_old_kinds().await?;

    let kinds: Vec<NodeKind> = interview.nodes().await?.into_iter().map(|node| node.kind).collect();
    assert_eq!(
        kinds,
        [
            NodeKind::Interview,
            NodeKind::Task,
            NodeKind::Research,
            NodeKind::Question
        ]
    );

    Ok(())
}

#[laravel::test]
async fn new_options_delete_the_draft_of_the_node(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "alinhar").await?;
    let (ok, text) = interview
        .write(json!([question("a", json!([])), question("b", json!([]))]))
        .await;
    assert!(ok, "{text}");
    for title in ["Pergunta a", "Pergunta b"] {
        let mut node = interview.node(title).await?;
        update!(node {
            draft_option: Some("A".to_owned()),
            draft_member_id: Some(interview.line.world.member.id),
        })
        .await?;
    }
    let (a, b) = (
        interview.node("Pergunta a").await?.id,
        interview.node("Pergunta b").await?.id,
    );

    let (ok, text) = interview
        .write(json!([
            { "id": a, "options": [{ "key": "A", "label": "Senha forte", "consequence": "Regra nova." }], "recommended": "A" },
            { "id": b, "title": "Só o título" },
        ]))
        .await;
    assert!(ok, "{text}");

    let changed = interview.node("Senha forte").await;
    assert!(changed.is_err(), "the label is not the title");
    let a = DecisionNode::find_or_fail(a).await?;
    assert_eq!((a.draft_option, a.draft_member_id), (None, None));
    let b = DecisionNode::find_or_fail(b).await?;
    assert_eq!(b.draft_option.as_deref(), Some("A"), "a new title keeps the draft");

    Ok(())
}

#[laravel::test]
async fn a_new_open_node_reopens_a_closing_quadro_and_a_confirmed_one_refuses(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "alinhar").await?;
    let mut plan = interview.plan().await?;
    update!(plan {
        state: PlanState::Closing
    })
    .await?;

    let (ok, text) = interview.write(json!([question("a", json!([]))])).await;
    assert!(ok, "{text}");
    assert_eq!(interview.plan().await?.state, PlanState::Open);

    let mut plan = interview.plan().await?;
    update!(plan {
        state: PlanState::Confirmed
    })
    .await?;
    interview
        .refused(
            json!([question("b", json!([]))]),
            "The plan is confirmed: plan_write_nodes is not available.",
        )
        .await;
    let (ok, _) = call(&mut interview.daemon, interview.run_id, "plan_read", json!({})).await;
    assert!(ok, "plan_read works in every state");

    Ok(())
}

impl Interview {
    fn at(&self, rest: &str) -> String {
        plan_url(&self.line, &self.task, rest)
    }

    async fn draft(&self, app: &Application, as_user: &User, node_id: i64, body: Value) -> TestResponse {
        app.put(self.at(&format!("/nodes/{node_id}/draft")))
            .acting_as(as_user)
            .json(body)
            .await
    }

    async fn send(&self, app: &Application) -> TestResponse {
        app.post(self.at("/rounds"))
            .acting_as(&self.line.world.owner)
            .json(json!({}))
            .await
    }

    async fn doubt(&self, app: &Application, node_id: i64, text: &str) -> TestResponse {
        app.post(self.at(&format!("/nodes/{node_id}/doubts")))
            .acting_as(&self.line.world.owner)
            .json(json!({ "text": text }))
            .await
    }
}

#[laravel::test]
async fn a_draft_goes_only_on_a_node_of_the_frontier(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "alinhar").await?;
    let (ok, text) = interview
        .write(json!([question("a", json!([])), question("b", json!(["a"]))]))
        .await;
    assert!(ok, "{text}");
    let (a, b) = (
        interview.node("Pergunta a").await?.id,
        interview.node("Pergunta b").await?.id,
    );
    let owner = interview.line.world.owner.clone();

    let body: Value = interview
        .draft(&app, &owner, a, json!({ "option": "B", "text": "Com link mágico." }))
        .await
        .assert_ok()
        .json();
    let shown = &body["nodes"][0]["draft"];
    assert_eq!(
        (&shown["option"], &shown["text"]),
        (&json!("B"), &json!("Com link mágico."))
    );

    interview
        .draft(&app, &owner, b, json!({ "option": "A" }))
        .await
        .assert_status(409);
    interview
        .draft(&app, &owner, a, json!({ "option": "E" }))
        .await
        .assert_status(422);
    interview.draft(&app, &owner, a, json!({})).await.assert_status(422);

    let other = create_in(&app, &interview.line, interview.line.backlog, "Outra", None).await?;
    let plan = create!(InteractivePlan {
        task_id: other.id,
        style: InterviewStyle::Alinhar,
    })
    .await?;
    let foreign = create!(DecisionNode {
        interactive_plan_id: plan.id,
        kind: NodeKind::Question,
        situation: NodeSituation::Open,
        title: "De outra Task".to_owned(),
        question: "?".to_owned(),
    })
    .await?;
    interview
        .draft(&app, &owner, foreign.id, json!({ "text": "Oi" }))
        .await
        .assert_not_found();

    app.delete(interview.at(&format!("/nodes/{a}/draft")))
        .acting_as(&owner)
        .await
        .assert_ok();
    assert_eq!(DecisionNode::find_or_fail(a).await?.draft_member_id, None);

    move_with(&app, &interview.line, &interview.task, interview.line.backlog, None)
        .await
        .assert_redirect();
    interview
        .draft(&app, &owner, a, json!({ "text": "Fora" }))
        .await
        .assert_status(409);

    Ok(())
}

#[laravel::test]
async fn research_and_interview_take_no_draft_and_the_last_member_wins(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "desbravar").await?;
    let (ok, text) = interview
        .write(json!([
            ticket("r", "research"),
            ticket("i", "interview"),
            ticket("t", "task")
        ]))
        .await;
    assert!(ok, "{text}");
    let owner = interview.line.world.owner.clone();
    let (inside, _) = interview.line.world.other_members().await?;
    for title in ["Ticket r", "Ticket i"] {
        let id = interview.node(title).await?.id;
        interview
            .draft(&app, &owner, id, json!({ "text": "Eu faço." }))
            .await
            .assert_status(409);
    }

    let task = interview.node("Ticket t").await?.id;
    interview
        .draft(&app, &owner, task, json!({ "text": "Primeiro." }))
        .await
        .assert_ok();
    interview
        .draft(&app, &inside, task, json!({ "text": "Segundo." }))
        .await
        .assert_ok();

    let node = DecisionNode::find_or_fail(task).await?;
    let member = Member::query()
        .filter(Member::user_id.eq(inside.id))
        .first_or_fail()
        .await?;
    assert_eq!(
        (node.draft_text.as_deref(), node.draft_member_id),
        (Some("Segundo."), Some(member.id))
    );

    Ok(())
}

#[laravel::test]
async fn a_round_decides_the_questions_keeps_the_ticket_answers_and_starts_a_run(
    app: Application,
) -> laravel::Result<()> {
    let mut interview = interview(&app, "desbravar").await?;
    let (ok, text) = interview
        .write(json!([question("q", json!([])), ticket("t", "task")]))
        .await;
    assert!(ok, "{text}");
    let owner = interview.line.world.owner.clone();
    let (q, t) = (
        interview.node("Pergunta q").await?.id,
        interview.node("Ticket t").await?.id,
    );
    interview.send(&app).await.assert_status(422);
    interview
        .draft(&app, &owner, q, json!({ "option": "B" }))
        .await
        .assert_ok();
    let named = format!("A conta existe, como diz @{}.", interview.line.dev.name);
    interview
        .draft(&app, &owner, t, json!({ "text": named }))
        .await
        .assert_ok();
    let runs = runs_in(&interview.task).await?.len();

    let body: Value = interview.send(&app).await.assert_ok().json();
    assert_eq!(body["round"], json!(1));

    let question = DecisionNode::find_or_fail(q).await?;
    assert_eq!(
        (
            question.situation,
            question.answer_option.as_deref(),
            question.answered_round
        ),
        (NodeSituation::Settled, Some("B"), Some(1))
    );
    assert_eq!(question.answered_by_member_id, Some(interview.line.world.member.id));
    assert_eq!(question.draft_option, None);
    let ticket = DecisionNode::find_or_fail(t).await?;
    assert_eq!(
        (ticket.situation, ticket.answer_text.as_deref()),
        (NodeSituation::Open, Some(named.as_str()))
    );
    let said = thread(&interview.task).await?;
    let last = said
        .iter()
        .find(|body| body.starts_with("Respostas"))
        .expect("the message of the round");
    assert!(last.starts_with("Respostas da rodada 1:"), "{last}");
    assert!(last.contains("- Pergunta q → B (Link)"), "{last}");
    assert!(last.contains(&format!("- Ticket t → {named}")), "{last}");
    let after = runs_in(&interview.task).await?;
    assert_eq!(
        after.len(),
        runs + 1,
        "the round queues one Run, not one for the Agent it names"
    );
    assert_eq!(after.last().expect("a Run").agent_id, interview.line.qa.id);
    interview.send(&app).await.assert_status(422);

    Ok(())
}

#[laravel::test]
async fn a_new_wording_of_a_question_drops_its_draft(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "alinhar").await?;
    let (ok, text) = interview
        .write(json!([question("a", json!([])), question("b", json!([]))]))
        .await;
    assert!(ok, "{text}");
    let owner = interview.line.world.owner.clone();
    let (a, b) = (interview.node("Pergunta a").await?, interview.node("Pergunta b").await?);
    for node in [a.id, b.id] {
        interview
            .draft(&app, &owner, node, json!({ "option": "A" }))
            .await
            .assert_ok();
    }

    let (ok, text) = interview
        .write(json!([
            { "id": a.id, "question": "Outra pergunta?" },
            { "id": b.id, "title": "Outro título" },
        ]))
        .await;
    assert!(ok, "{text}");

    assert_eq!(DecisionNode::find_or_fail(a.id).await?.draft_option, None);
    assert_eq!(
        DecisionNode::find_or_fail(b.id).await?.draft_option.as_deref(),
        Some("A"),
        "a new title keeps the draft"
    );

    Ok(())
}

#[laravel::test]
async fn a_draft_with_a_key_the_agent_removed_refuses_the_whole_round(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "alinhar").await?;
    let (ok, text) = interview
        .write(json!([question("a", json!([])), question("b", json!([]))]))
        .await;
    assert!(ok, "{text}");
    let owner = interview.line.world.owner.clone();
    let (a, b) = (interview.node("Pergunta a").await?, interview.node("Pergunta b").await?);
    interview
        .draft(&app, &owner, a.id, json!({ "option": "A" }))
        .await
        .assert_ok();
    interview
        .draft(&app, &owner, b.id, json!({ "option": "B" }))
        .await
        .assert_ok();
    let mut b = DecisionNode::find_or_fail(b.id).await?;
    let options = vec![b.options.0[0].clone()];
    update!(b {
        options: laravel::db::Json(options),
        recommended: None,
    })
    .await?;

    interview.send(&app).await.assert_status(422);

    for node in [a.id, b.id] {
        let node = DecisionNode::find_or_fail(node).await?;
        assert_eq!((node.situation, node.answered_round), (NodeSituation::Open, None));
    }
    assert_eq!(interview.plan().await?.round, 0);

    Ok(())
}

#[laravel::test]
async fn a_doubt_starts_a_run_and_the_agent_answers_it_under_the_node(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "alinhar").await?;
    let (ok, text) = interview
        .write(json!([question("a", json!([])), question("b", json!([]))]))
        .await;
    assert!(ok, "{text}");
    let (a, b) = (
        interview.node("Pergunta a").await?.id,
        interview.node("Pergunta b").await?.id,
    );
    let (ok, text) = interview
        .write(json!([{ "id": b, "situation": "discarded", "reason": "Sem uso." }]))
        .await;
    assert!(ok, "{text}");
    let runs = runs_in(&interview.task).await?.len();

    interview.doubt(&app, a, "Link mágico expira?").await.assert_ok();
    let doubt = Message::query()
        .filter(Message::channel_id.eq(interview.task.channel_id) & Message::member_id.is_not_null())
        .order_by(Message::sequence.desc())
        .first_or_fail()
        .await?;
    assert_eq!(
        (doubt.body.as_str(), doubt.decision_node_id),
        ("Link mágico expira?", Some(a))
    );
    assert_eq!(
        runs_in(&interview.task).await?.len(),
        runs + 1,
        "the doubt queues a Run"
    );
    assert_eq!(interview.node("Pergunta a").await?.situation, NodeSituation::Open);
    interview.doubt(&app, b, "E esta?").await.assert_status(409);

    let (ok, read) = call(&mut interview.daemon, interview.run_id, "plan_read", json!({})).await;
    assert!(ok, "{read}");
    let read: Value = serde_json::from_str(&read).expect("json");
    assert_eq!(read["doubts"][0]["id"], json!(doubt.id));
    assert_eq!(read["doubts"][0]["node_id"], json!(a));

    let (ok, text) = call(
        &mut interview.daemon,
        interview.run_id,
        "plan_reply",
        json!({ "doubt": doubt.id, "text": "Expira em 15 minutos." }),
    )
    .await;
    assert!(ok, "{text}");
    let answer = Message::query()
        .filter(Message::channel_id.eq(interview.task.channel_id) & Message::decision_node_id.eq(a))
        .filter(Message::agent_id.eq(interview.line.qa.id))
        .order_by(Message::sequence.desc())
        .first_or_fail()
        .await?;
    assert_eq!(
        (answer.body.as_str(), answer.decision_node_id),
        ("Expira em 15 minutos.", Some(a))
    );
    assert!(Message::find_or_fail(doubt.id).await?.doubt_answered_at.is_some());
    let (ok, text) = call(
        &mut interview.daemon,
        interview.run_id,
        "plan_reply",
        json!({ "doubt": doubt.id, "text": "De novo." }),
    )
    .await;
    assert!(!ok && text.contains("already has an answer"), "{text}");

    let body: Value = app
        .get(interview.at(""))
        .acting_as(&interview.line.world.owner)
        .await
        .assert_ok()
        .json();
    let doubts = &body["nodes"][0]["doubts"];
    assert_eq!(doubts.as_array().map(Vec::len), Some(2));
    assert_eq!(
        (&doubts[0]["answered"], &doubts[1]["from_agent"]),
        (&json!(true), &json!(true))
    );

    Ok(())
}

#[laravel::test]
async fn the_actions_on_the_quadro_answer_404_outside_the_channel_and_409_outside_the_plan(
    app: Application,
) -> laravel::Result<()> {
    let mut interview = interview(&app, "alinhar").await?;
    let (ok, text) = interview.write(json!([question("a", json!([]))])).await;
    assert!(ok, "{text}");
    let a = interview.node("Pergunta a").await?.id;
    let (_, outside) = interview.line.world.other_members().await?;
    let draft = interview.at(&format!("/nodes/{a}/draft"));

    app.put(&draft)
        .acting_as(&outside)
        .json(json!({ "text": "x" }))
        .await
        .assert_not_found();
    app.delete(&draft).acting_as(&outside).await.assert_not_found();
    app.post(interview.at("/rounds"))
        .acting_as(&outside)
        .json(json!({}))
        .await
        .assert_not_found();
    app.post(interview.at(&format!("/nodes/{a}/doubts")))
        .acting_as(&outside)
        .json(json!({ "text": "x" }))
        .await
        .assert_not_found();

    move_with(&app, &interview.line, &interview.task, interview.line.backlog, None)
        .await
        .assert_redirect();
    let refused: Value = interview.doubt(&app, a, "Ainda vale?").await.assert_status(409).json();
    assert_eq!(refused["message"], "A Task não está no InteractivePlan.");
    interview.send(&app).await.assert_status(409);

    Ok(())
}

impl Interview {
    async fn set_state(&self, state: PlanState) -> laravel::Result<()> {
        let mut plan = self.plan().await?;
        update!(plan {
            state: state,
            confirmed_at: Some(laravel::now()),
        })
        .await
    }

    async fn tool(&mut self, name: &str, arguments: Value) -> (bool, String) {
        call(&mut self.daemon, self.run_id, name, arguments).await
    }
}

#[laravel::test]
async fn the_agent_proposes_the_end_only_with_no_open_or_fog_node(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "alinhar").await?;
    let (ok, text) = interview
        .write(json!([question("a", json!([])), question("b", json!(["a"]))]))
        .await;
    assert!(ok, "{text}");

    let (ok, text) = interview
        .tool("plan_propose_close", json!({ "summary": "Tudo decidido." }))
        .await;
    assert!(!ok, "{text}");
    assert!(
        text.contains("\"Pergunta b\"") && text.contains("\"Pergunta a\""),
        "{text}"
    );
    assert_eq!(interview.plan().await?.state, PlanState::Open);

    let mut a = interview.node("Pergunta a").await?;
    update!(a {
        situation: NodeSituation::Settled
    })
    .await?;
    let b = interview.node("Pergunta b").await?.id;
    let (ok, text) = interview.write(json!([{ "id": b, "situation": "out_of_scope" }])).await;
    assert!(ok, "{text}");
    let (ok, text) = interview
        .tool("plan_propose_close", json!({ "summary": "Tudo decidido." }))
        .await;
    assert!(ok, "{text}");
    let plan = interview.plan().await?;
    assert_eq!(
        (plan.state, plan.closing_summary.as_deref()),
        (PlanState::Closing, Some("Tudo decidido."))
    );
    let (ok, text) = interview
        .tool("plan_propose_close", json!({ "summary": "De novo." }))
        .await;
    assert!(!ok && text.contains("The plan is closing"), "{text}");

    Ok(())
}

#[laravel::test]
async fn a_member_confirms_the_end_and_continues_only_when_no_run_is_on_the_way(
    app: Application,
) -> laravel::Result<()> {
    let interview = interview(&app, "alinhar").await?;
    let owner = interview.line.world.owner.clone();
    let closing = interview.at("/closing");

    app.post(&closing)
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_status(409);
    interview.set_state(PlanState::Closing).await?;
    app.delete(&closing)
        .acting_as(&owner)
        .json(json!({ "text": "Falta o logout." }))
        .await
        .assert_ok();
    assert_eq!(interview.plan().await?.state, PlanState::Open);
    let said = thread(&interview.task).await?;
    assert!(
        said.contains(&"Continuar entrevista\n\nFalta o logout.".to_owned()),
        "{said:?}"
    );

    interview.set_state(PlanState::Closing).await?;
    let body: Value = app
        .post(&closing)
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_ok()
        .json();
    assert_eq!(body["state"], json!("confirmed"));
    assert!(interview.plan().await?.confirmed_at.is_some());
    assert!(thread(&interview.task).await?.contains(&"Fim confirmado".to_owned()));

    app.delete(&closing)
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_status(409);
    app.post(interview.at("/document"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_status(409);
    assert_eq!(interview.plan().await?.state, PlanState::Confirmed);

    Ok(())
}

#[laravel::test]
async fn with_no_run_on_the_way_a_confirmed_quadro_continues_or_asks_the_document(
    app: Application,
) -> laravel::Result<()> {
    let line = line(&app).await?;
    let plan = plan_column().await?;
    let task = create_in(&app, &line, plan.id, "Sem Agent", None).await?;
    let mut quadro = plan_of(&task).await?.expect("a Quadro");
    let owner = line.world.owner.clone();

    app.post(plan_url(&line, &task, "/document"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_status(409);
    update!(quadro {
        state: PlanState::Confirmed
    })
    .await?;
    app.post(plan_url(&line, &task, "/document"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_ok();
    assert!(thread(&task).await?.contains(&"Grave o DecisionDocument".to_owned()));

    app.delete(plan_url(&line, &task, "/closing"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_ok();
    assert_eq!(plan_of(&task).await?.expect("kept").state, PlanState::Open);

    Ok(())
}

#[laravel::test]
async fn the_decision_document_is_a_wiki_page_of_the_channel_and_takes_new_revisions(
    app: Application,
) -> laravel::Result<()> {
    let mut interview = interview(&app, "alinhar").await?;
    let mut task = fresh(&interview.task).await?;
    update!(task {
        title: "Entrar [x] rápido".to_owned()
    })
    .await?;
    let (ok, text) = interview
        .tool("plan_write_document", json!({ "content": "# Decisões" }))
        .await;
    assert!(!ok && text.contains("The plan is open"), "{text}");

    let title = format!("Task {} · Decisões: Entrar x rápido", task.id);
    let (workspace_id, general_id, member_id) = (
        interview.line.world.workspace.id,
        interview.line.world.general.id,
        interview.line.world.member.id,
    );
    wiki::write(
        workspace_id,
        Some(general_id),
        &wiki::Draft {
            title: &title,
            summary: "Uma página que já existe.",
            content: "Outra.",
        },
        None,
        Writer::Member(member_id),
    )
    .await?
    .expect("the page");
    interview.set_state(PlanState::Confirmed).await?;

    let (ok, text) = interview
        .tool(
            "plan_write_document",
            json!({ "content": "# Decisões\n\n- Link mágico." }),
        )
        .await;
    assert!(ok, "{text}");
    let page = WikiPage::find_or_fail(interview.plan().await?.wiki_page_id.expect("the page")).await?;
    assert_eq!(page.title, format!("{title} (2)"));
    assert_eq!(page.channel_id, Some(general_id));
    assert_eq!(
        page.summary,
        format!("Decisões do InteractivePlan da Task {} (alinhar)", task.id)
    );
    assert!(text.contains(&format!("[[{title} (2)]]")), "{text}");
    let body: Value = app
        .get(interview.at(""))
        .acting_as(&interview.line.world.owner)
        .await
        .assert_ok()
        .json();
    assert_eq!(body["wiki_page"]["id"], json!(page.id));

    let (ok, text) = interview
        .tool(
            "plan_write_document",
            json!({ "content": "# Decisões\n\n- Link de 15 minutos." }),
        )
        .await;
    assert!(ok, "{text}");
    let again = WikiPage::find_or_fail(page.id).await?;
    assert_eq!((again.revision, again.title), (2, page.title));
    assert!(interview.plan().await?.document_at.is_some());

    Ok(())
}

#[laravel::test]
async fn complete_task_waits_for_the_document_and_the_handoff_closes_the_quadro(
    app: Application,
) -> laravel::Result<()> {
    let mut interview = interview(&app, "alinhar").await?;
    let refused = |text: &str| text.contains("Grave o DecisionDocument antes");

    let (ok, text) = interview.tool("complete_task", json!({})).await;
    assert!(!ok && refused(&text), "{text}");
    interview.set_state(PlanState::Closing).await?;
    let (ok, text) = interview.tool("complete_task", json!({})).await;
    assert!(!ok && refused(&text), "{text}");

    let mut plan = interview.plan().await?;
    let before = laravel::now();
    update!(plan {
        state: PlanState::Confirmed,
        document_at: Some(before),
    })
    .await?;
    let mut plan = interview.plan().await?;
    update!(plan {
        confirmed_at: Some(laravel::now())
    })
    .await?;
    let (ok, text) = interview.tool("complete_task", json!({})).await;
    assert!(!ok && refused(&text), "a document before the confirmation: {text}");

    interview
        .tool("plan_write_document", json!({ "content": "# Decisões" }))
        .await;
    let (ok, text) = interview.tool("complete_task", json!({ "summary": "Decidido." })).await;
    assert!(ok, "{text}");
    finish(&mut interview.daemon, interview.run_id, FinishResult::Completed).await;

    assert_eq!(fresh(&interview.task).await?.column_id, interview.line.backlog);
    assert_eq!(interview.plan().await?.state, PlanState::Closed);

    Ok(())
}

#[laravel::test]
async fn a_deleted_decision_document_holds_the_task(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "alinhar").await?;
    interview.set_state(PlanState::Confirmed).await?;
    let delete_page = async |interview: &Interview| -> laravel::Result<()> {
        let page = WikiPage::find_or_fail(interview.plan().await?.wiki_page_id.expect("the page")).await?;
        page.delete().await?;
        Ok(())
    };
    interview
        .tool("plan_write_document", json!({ "content": "# Decisões" }))
        .await;
    delete_page(&interview).await?;
    let (ok, text) = interview.tool("complete_task", json!({})).await;
    assert!(!ok && text.contains("Grave o DecisionDocument antes"), "{text}");

    interview
        .tool("plan_write_document", json!({ "content": "# Decisões" }))
        .await;
    let (ok, text) = interview.tool("complete_task", json!({})).await;
    assert!(ok, "{text}");
    delete_page(&interview).await?;
    finish(&mut interview.daemon, interview.run_id, FinishResult::Completed).await;

    assert_eq!(fresh(&interview.task).await?.column_id, interview.task.column_id);
    assert_eq!(interview.plan().await?.state, PlanState::Confirmed);

    Ok(())
}

#[laravel::test]
async fn a_paused_task_stays_and_its_quadro_stays_confirmed(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "alinhar").await?;
    interview.set_state(PlanState::Confirmed).await?;
    let (ok, text) = interview
        .tool("plan_write_document", json!({ "content": "# Decisões" }))
        .await;
    assert!(ok, "{text}");
    let (ok, text) = interview.tool("complete_task", json!({})).await;
    assert!(ok, "{text}");
    post(
        &app,
        &interview.line.world,
        &format!("tasks/{}/pause", interview.task.id),
        json!({}),
    )
    .await;

    finish(&mut interview.daemon, interview.run_id, FinishResult::Completed).await;

    assert_eq!(fresh(&interview.task).await?.column_id, plan_column().await?.id);
    assert_eq!(interview.plan().await?.state, PlanState::Confirmed);

    Ok(())
}

#[laravel::test]
async fn reject_task_in_the_interactive_plan_keeps_the_state_of_the_quadro(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "alinhar").await?;
    let line = &interview.line;
    let task = line.create(&app, line.backlog, "Rejeitar").await?;
    let plan = plan_column().await?;
    move_with(&app, line, &task, plan.id, None).await.assert_redirect();
    let started = finish(&mut interview.daemon, interview.run_id, FinishResult::Completed)
        .await
        .expect("the Run of the second Task");
    let mut quadro = plan_of(&task).await?.expect("a Quadro");
    update!(quadro {
        state: PlanState::Closing
    })
    .await?;

    let (ok, text) = call(
        &mut interview.daemon,
        started.run_id,
        "reject_task",
        json!({ "reason": "Não é para planejar." }),
    )
    .await;
    assert!(ok, "{text}");
    finish(&mut interview.daemon, started.run_id, FinishResult::Completed).await;

    assert_eq!(fresh(&task).await?.column_id, interview.line.backlog);
    assert_eq!(plan_of(&task).await?.expect("kept").state, PlanState::Closing);

    Ok(())
}

#[laravel::test]
async fn the_end_routes_answer_404_outside_the_channel_and_409_outside_the_plan(
    app: Application,
) -> laravel::Result<()> {
    let interview = interview(&app, "alinhar").await?;
    let (_, outside) = interview.line.world.other_members().await?;
    for (method, rest) in [("post", "/closing"), ("delete", "/closing"), ("post", "/document")] {
        let url = interview.at(rest);
        let request = match method {
            "post" => app.post(url),
            _ => app.delete(url),
        };
        request.acting_as(&outside).json(json!({})).await.assert_not_found();
    }

    move_with(&app, &interview.line, &interview.task, interview.line.backlog, None)
        .await
        .assert_redirect();
    let owner = &interview.line.world.owner;
    app.post(interview.at("/closing"))
        .acting_as(owner)
        .json(json!({}))
        .await
        .assert_status(409);
    app.delete(interview.at("/closing"))
        .acting_as(owner)
        .json(json!({}))
        .await
        .assert_status(409);
    app.post(interview.at("/document"))
        .acting_as(owner)
        .json(json!({}))
        .await
        .assert_status(409);

    Ok(())
}

#[laravel::test]
async fn an_interview_goes_from_the_first_node_to_the_decision_document_and_the_next_column(
    app: Application,
) -> laravel::Result<()> {
    let mut interview = interview(&app, "alinhar").await?;
    let owner = interview.line.world.owner.clone();
    let (ok, text) = interview
        .write(json!([question("a", json!([])), question("b", json!(["a"]))]))
        .await;
    assert!(ok, "{text}");
    finish(&mut interview.daemon, interview.run_id, FinishResult::Completed).await;

    let (a, b) = (
        interview.node("Pergunta a").await?.id,
        interview.node("Pergunta b").await?.id,
    );
    interview
        .draft(&app, &owner, a, json!({ "option": "B" }))
        .await
        .assert_ok();
    interview.send(&app).await.assert_ok();
    interview.run_id = start_of(&mut interview.daemon).await.run_id;
    let (ok, text) = interview
        .tool("plan_propose_close", json!({ "summary": "Falta b." }))
        .await;
    assert!(!ok && text.contains("Pergunta b"), "{text}");
    finish(&mut interview.daemon, interview.run_id, FinishResult::Completed).await;

    interview
        .draft(&app, &owner, b, json!({ "option": "A" }))
        .await
        .assert_ok();
    interview.send(&app).await.assert_ok();
    interview.run_id = start_of(&mut interview.daemon).await.run_id;
    let (ok, text) = interview
        .tool(
            "plan_propose_close",
            json!({ "summary": "Login por link; senha fica de fora." }),
        )
        .await;
    assert!(ok, "{text}");
    finish(&mut interview.daemon, interview.run_id, FinishResult::Completed).await;

    app.post(interview.at("/closing"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_ok();
    interview.run_id = start_of(&mut interview.daemon).await.run_id;
    let (ok, text) = interview
        .tool(
            "plan_write_document",
            json!({ "content": "# Decisões\n\n- Link mágico.\n- Sem senha." }),
        )
        .await;
    assert!(ok, "{text}");
    let (ok, text) = interview
        .tool("complete_task", json!({ "summary": "Documento gravado." }))
        .await;
    assert!(ok, "{text}");
    finish(&mut interview.daemon, interview.run_id, FinishResult::Completed).await;

    let plan = interview.plan().await?;
    assert_eq!(plan.state, PlanState::Closed);
    assert_eq!(plan.round, 2);
    assert_eq!(fresh(&interview.task).await?.column_id, interview.line.backlog);
    let page = WikiPage::find_or_fail(plan.wiki_page_id.expect("the DecisionDocument")).await?;
    assert!(page.content.contains("Link mágico"));
    let body: Value = app.get(interview.at("")).acting_as(&owner).await.assert_ok().json();
    assert_eq!((&body["state"], &body["editable"]), (&json!("closed"), &json!(false)));

    Ok(())
}

#[laravel::test]
async fn plan_read_shows_the_document_after_it_is_written(app: Application) -> laravel::Result<()> {
    let mut interview = interview(&app, "alinhar").await?;
    let owner = interview.line.world.owner.clone();
    let document = async |interview: &mut Interview| -> Value {
        let (ok, text) = interview.tool("plan_read", json!({})).await;
        assert!(ok, "{text}");
        serde_json::from_str::<Value>(&text).expect("json")["document"].clone()
    };
    assert_eq!(document(&mut interview).await, Value::Null);

    let (ok, text) = interview.write(json!([question("a", json!([]))])).await;
    assert!(ok, "{text}");
    finish(&mut interview.daemon, interview.run_id, FinishResult::Completed).await;
    let a = interview.node("Pergunta a").await?.id;
    interview
        .draft(&app, &owner, a, json!({ "option": "B" }))
        .await
        .assert_ok();
    interview.send(&app).await.assert_ok();
    interview.run_id = start_of(&mut interview.daemon).await.run_id;
    let (ok, text) = interview
        .tool("plan_propose_close", json!({ "summary": "Tudo decidido." }))
        .await;
    assert!(ok, "{text}");
    finish(&mut interview.daemon, interview.run_id, FinishResult::Completed).await;
    app.post(interview.at("/closing"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_ok();
    interview.run_id = start_of(&mut interview.daemon).await.run_id;
    assert_eq!(document(&mut interview).await, Value::Null);

    let (ok, text) = interview
        .tool("plan_write_document", json!({ "content": "# Decisões" }))
        .await;
    assert!(ok, "{text}");
    let (ok, text) = interview.tool("complete_task", json!({})).await;
    assert!(ok, "{text}");
    finish(&mut interview.daemon, interview.run_id, FinishResult::Completed).await;

    let title = WikiPage::find_or_fail(interview.plan().await?.wiki_page_id.expect("the page"))
        .await?
        .title;
    let plan = plan_column().await?;
    move_with(&app, &interview.line, &interview.task, plan.id, None)
        .await
        .assert_redirect();
    interview.run_id = start_of(&mut interview.daemon).await.run_id;
    assert_eq!(document(&mut interview).await, json!(title));

    Ok(())
}
