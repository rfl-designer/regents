use crate::support;

use app::actions::device_channel::Presence;
use app::actions::direct_messages::{DirectTarget, open_direct_message};
use app::actions::maestro_reach::reach_of;
use app::actions::members::remove_member;
use app::actions::routines::fire_now;
use app::actions::wiki::{self, Draft, Writer};
use app::models::{Agent, Attachment, Channel, ChannelVisibility, ConversationKind, Member, Message, Run, Task, User};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use regents_protocol::channel::{DaemonMessage, ServerMessage};
use serde_json::{Value, json};
use support::fake_daemon::FakeDaemon;
use support::world::{World, runs_of, world};

/// Who asks the `Maestro` in `general`: Ana is in #rh (private) and #produto (public, with a `Board`); Bia is only in
/// `general`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asker {
    Ana,
    Bia,
    /// Ana asks the `Agent` `bela`, whose reply mentions the `Maestro`: a chain with Ana as its origin.
    Chain,
}

pub(crate) struct LiveMaestro {
    pub(crate) world: World,
    daemon: FakeDaemon,
    pub(crate) run: Run,
    pub(crate) rh: Channel,
    pub(crate) produto: Channel,
    next: u64,
}

/// A `Run` of the `Maestro` in `general`, asked by `asker`. #rh has a `Message` with a file and a `WikiPage`.
pub(crate) async fn live_maestro(app: &Application, asker: Asker) -> laravel::Result<LiveMaestro> {
    let world = world().await?;
    world.bind_maestro().await?;
    let rh = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .state(|channel, _| channel.name("rh"))
        .private()
        .create()
        .await?;
    db::transaction(async |tx| app::actions::channels::join_channel(tx, &world.member, &rh).await).await?;
    let produto = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .state(|channel, _| channel.name("produto"))
        .create()
        .await?;
    db::transaction(async |tx| app::actions::channels::join_channel(tx, &world.member, &produto).await).await?;
    let maestro = world.maestro().await?;
    world.enroll(&rh, &maestro).await?;
    world.enroll(&produto, &maestro).await?;
    app.post(format!("{}/board", world.channel_url(&produto)))
        .acting_as(&world.owner)
        .json(json!({}))
        .await
        .assert_redirect();
    world.say(app, &rh, "segredo do rh: salários").await.assert_status(201);
    let secret = Message::query()
        .filter(Message::body.eq("segredo do rh: salários") & Message::channel_id.eq(rh.id))
        .first_or_fail()
        .await?;
    create!(Attachment {
        workspace_id: world.workspace.id,
        message_id: Some(secret.id),
        member_id: Some(world.member.id),
        name: "folha.pdf",
        size: 10,
        content_type: "application/pdf",
        path: format!("{}/folha", world.workspace.id),
    })
    .await?;
    wiki::write(
        world.workspace.id,
        Some(rh.id),
        &Draft {
            title: "Folha",
            summary: "Só do rh",
            content: "salário da diretoria",
        },
        None,
        Writer::Member(world.member.id),
    )
    .await?
    .unwrap();

    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");
    let user = match asker {
        Asker::Ana | Asker::Chain => User::find_or_fail(world.owner.id).await?,
        Asker::Bia => bia(&world).await?.0,
    };
    let body = match asker {
        Asker::Chain => {
            world.agent("bela", "/r").await?;
            "@bela peça ao maestro"
        }
        _ => "@maestro resuma o #rh",
    };
    world
        .say_as(app, &user, &world.general, body, laravel::str::uuid())
        .await
        .assert_status(201);
    let run_id = loop {
        match daemon.recv().await {
            Some(ServerMessage::RunStart { run_id, .. }) => break run_id,
            Some(_) => {}
            None => panic!("expected run.start"),
        }
    };
    let run_id = match asker {
        Asker::Chain => {
            crate::run_origin::finish(&mut daemon, run_id, "s-bela", "@maestro crie o agent").await;
            crate::run_origin::next_start(&mut daemon).await.0
        }
        _ => run_id,
    };
    let run = Run::find_or_fail(run_id).await?;

    Ok(LiveMaestro {
        world,
        daemon,
        run,
        rh,
        produto,
        next: 0,
    })
}

/// Bia: a `Member` of `general` only, the first time it is asked for; the same `Member` after.
pub(crate) async fn bia(world: &World) -> laravel::Result<(User, Member)> {
    let found = Member::query()
        .filter(Member::workspace_id.eq(world.workspace.id) & Member::id.ne(world.member.id))
        .first()
        .await?;
    let member = match found {
        Some(member) => member,
        None => {
            let member = Member::factory()
                .for_(Member::workspace, &world.workspace)
                .state(|member, _| member.role(app::models::MemberRole::Member))
                .create()
                .await?;
            db::transaction(async |tx| app::actions::channels::join_channel(tx, &member, &world.general).await).await?;
            member
        }
    };

    Ok((User::find_or_fail(member.user_id).await?, member))
}

impl LiveMaestro {
    pub(crate) async fn call(&mut self, tool: &str, arguments: Value) -> Value {
        self.next += 1;
        self.daemon
            .send(DaemonMessage::McpRequest {
                run_id: self.run.id,
                request_id: self.next,
                method: "tools/call".to_owned(),
                params: json!({ "name": tool, "arguments": arguments }),
            })
            .await;
        loop {
            match self.daemon.recv().await {
                Some(ServerMessage::McpResponse { result, .. }) => return result,
                Some(_) => {}
                None => panic!("no mcp.response"),
            }
        }
    }

    pub(crate) async fn definitions(&mut self) -> Vec<Value> {
        self.next += 1;
        self.daemon
            .send(DaemonMessage::McpRequest {
                run_id: self.run.id,
                request_id: self.next,
                method: "tools/list".to_owned(),
                params: Value::Null,
            })
            .await;
        loop {
            match self.daemon.recv().await {
                Some(ServerMessage::McpResponse { result, .. }) => return result["tools"].as_array().unwrap().clone(),
                Some(_) => {}
                None => panic!("no mcp.response"),
            }
        }
    }
}

pub(crate) fn text(result: &Value) -> &str {
    result["content"][0]["text"].as_str().unwrap_or_default()
}

pub(crate) fn refused(result: &Value, message: &str) {
    assert_eq!(result["isError"], true, "{result}");
    assert_eq!(text(result), message);
}

/// Scenarios 9 and 11: Bia, outside #rh, gets nothing of #rh, and the `Maestro` posts nothing there for her.
#[laravel::test]
async fn a_member_outside_a_private_channel_gets_nothing_of_it(app: Application) -> laravel::Result<()> {
    let mut live = live_maestro(&app, Asker::Bia).await?;

    refused(
        &live.call("read_messages", json!({ "conversation": "#rh" })).await,
        "You are not in that conversation.",
    );
    let found = live.call("search_messages", json!({ "query": "segredo" })).await;
    assert_eq!(text(&found), "No messages.");
    let named = live
        .call("search_messages", json!({ "query": "salários in:#rh" }))
        .await;
    assert_eq!(text(&named), "No messages.");
    let post = json!({ "conversation": "#rh", "text": "intruso" });
    refused(
        &live.call("post_message", post).await,
        "You are not in that conversation.",
    );
    assert_eq!(Message::query().filter(Message::body.eq("intruso")).count().await?, 0);
    let here = live.call("read_messages", json!({})).await;
    assert!(text(&here).contains("@maestro resuma o #rh"));

    let definitions = live.definitions().await;
    let read = definitions.iter().find(|tool| tool["name"] == "read_messages").unwrap();
    let names = read["inputSchema"]["properties"]["conversation"]["description"]
        .as_str()
        .unwrap();
    assert!(
        names.contains("#geral") && !names.contains("#rh") && !names.contains("#produto"),
        "{names}"
    );

    Ok(())
}

/// Scenario 9, the other half: Ana, of #rh, finds #rh and can post the summary in `general`.
#[laravel::test]
async fn a_member_of_the_private_channel_reads_it_and_gets_the_summary(app: Application) -> laravel::Result<()> {
    let mut live = live_maestro(&app, Asker::Ana).await?;

    let read = live.call("read_messages", json!({ "conversation": "#rh" })).await;
    assert!(text(&read).contains("segredo do rh"), "{read}");
    let found = live.call("search_messages", json!({ "query": "salários" })).await;
    assert!(text(&found).contains("#rh"), "{found}");
    let post = json!({ "conversation": "#geral", "text": "Resumo do rh: salários." });
    let posted = live.call("post_message", post).await;
    assert_eq!(posted["isError"], Value::Null, "{posted}");
    let summary = Message::query()
        .filter(Message::body.eq("Resumo do rh: salários."))
        .first_or_fail()
        .await?;
    assert_eq!(summary.channel_id, live.world.general.id);

    Ok(())
}

/// The file of a `Message` of #rh: Bia does not get it.
#[laravel::test]
async fn a_member_outside_the_channel_does_not_fetch_its_files(app: Application) -> laravel::Result<()> {
    let mut live = live_maestro(&app, Asker::Bia).await?;
    let file = Attachment::query().first_or_fail().await?;

    refused(
        &live.call("fetch_attachment", json!({ "id": file.id })).await,
        "There is no file with that id in the conversations you are in.",
    );

    let mut ana = live_maestro(&app, Asker::Ana).await?;
    let file = Attachment::query()
        .filter(Attachment::workspace_id.eq(ana.world.workspace.id))
        .first_or_fail()
        .await?;
    let fetched = ana.call("fetch_attachment", json!({ "id": file.id })).await;
    assert_eq!(fetched["attachment"]["id"], file.id, "{fetched}");

    Ok(())
}

/// A file in a `Thread` of #rh counts as #rh: Ana gets it and Bia does not.
#[laravel::test]
async fn a_file_in_a_thread_follows_the_channel_that_holds_it(app: Application) -> laravel::Result<()> {
    for asker in [Asker::Ana, Asker::Bia] {
        let mut live = live_maestro(&app, asker).await?;
        let secret = Message::query()
            .filter(Message::channel_id.eq(live.rh.id))
            .first_or_fail()
            .await?;
        let thread = create!(Channel {
            workspace_id: live.world.workspace.id,
            name: "thread",
            visibility: ChannelVisibility::Private,
            kind: ConversationKind::Thread,
            root_channel_id: live.rh.id,
            parent_message_id: secret.id,
        })
        .await?;
        let reply = create!(Message {
            channel_id: thread.id,
            member_id: Some(live.world.member.id),
            sequence: 1,
            body: "a planilha",
        })
        .await?;
        let file = create!(Attachment {
            workspace_id: live.world.workspace.id,
            message_id: Some(reply.id),
            member_id: Some(live.world.member.id),
            name: "planilha.csv",
            size: 10,
            content_type: "text/csv",
            path: format!("{}/planilha", live.world.workspace.id),
        })
        .await?;

        let fetched = live.call("fetch_attachment", json!({ "id": file.id })).await;
        match asker {
            Asker::Bia => refused(
                &fetched,
                "There is no file with that id in the conversations you are in.",
            ),
            _ => assert_eq!(fetched["attachment"]["id"], file.id, "{fetched}"),
        }
    }

    Ok(())
}

/// Scenario 9b: with no `channel`, the `Task` tools use the `Board` of the `Run` only while the origin `Member` is in
/// its `Channel`.
#[laravel::test]
async fn the_board_of_the_run_needs_the_member_in_its_channel(app: Application) -> laravel::Result<()> {
    let mut ana = live_maestro(&app, Asker::Ana).await?;
    app.post(format!("{}/board", ana.world.channel_url(&ana.world.general)))
        .acting_as(&ana.world.owner)
        .json(json!({}))
        .await
        .assert_redirect();
    let listed = ana.call("list_tasks", json!({})).await;
    assert!(text(&listed).contains("## Backlog"), "{listed}");

    app::actions::channels::leave_channel(&ana.world.member, &ana.world.general).await?;
    refused(
        &ana.call("list_tasks", json!({})).await,
        "You are not in that conversation.",
    );
    refused(
        &ana.call("create_task", json!({ "title": "Intrusa" })).await,
        "You are not in that conversation.",
    );
    assert_eq!(Task::query().filter(Task::title.eq("Intrusa")).count().await?, 0);

    Ok(())
}

/// Scenario 9a: the `channel` of the `Task` tools follows the participation of the `Member`, and a public `Channel`
/// she is not in is read only.
#[laravel::test]
async fn the_board_of_another_channel_follows_the_member(app: Application) -> laravel::Result<()> {
    let mut ana = live_maestro(&app, Asker::Ana).await?;
    let listed = ana.call("list_tasks", json!({ "channel": "#produto" })).await;
    assert!(text(&listed).contains("## Backlog"), "{listed}");
    let created = ana
        .call("create_task", json!({ "channel": "produto", "title": "Roteiro" }))
        .await;
    assert!(text(&created).starts_with("Created task"), "{created}");
    let task = Task::query().filter(Task::title.eq("Roteiro")).first_or_fail().await?;
    let thread = Channel::find_or_fail(task.channel_id).await?;
    assert_eq!(thread.root_channel_id, Some(ana.produto.id));
    let schema = ana.definitions().await;
    let list = schema.iter().find(|tool| tool["name"] == "list_tasks").unwrap();
    assert!(list["inputSchema"]["properties"]["channel"].is_object());

    let mut bia = live_maestro(&app, Asker::Bia).await?;
    refused(
        &bia.call("list_tasks", json!({ "channel": "#rh" })).await,
        "There is no channel with that name.",
    );
    refused(
        &bia.call("list_tasks", json!({ "channel": "#produto" })).await,
        "You are not in that conversation.",
    );
    refused(
        &bia.call("read_task", json!({ "channel": "#produto", "task": task.id }))
            .await,
        "You are not in that conversation.",
    );
    refused(
        &bia.call("create_task", json!({ "channel": "#produto", "title": "Intrusa" }))
            .await,
        "You are not in that conversation.",
    );
    let post = json!({ "conversation": "#produto", "text": "intruso" });
    refused(
        &bia.call("post_message", post).await,
        "You are not in that conversation.",
    );
    let read = bia.call("read_messages", json!({ "conversation": "#produto" })).await;
    assert_eq!(read["isError"], Value::Null, "{read}");
    assert!(bia.produto.id != ana.produto.id);

    Ok(())
}

/// The `Run.start` input of a `Firing` of the `Maestro` in #rh whose creator is Ana (in #rh) or Bia (not in #rh).
async fn firing_input_in_rh(asker: Asker) -> laravel::Result<String> {
    let world = world().await?;
    let maestro = world.bind_maestro().await?;
    let rh = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .state(|channel, _| channel.name("rh"))
        .private()
        .create()
        .await?;
    db::transaction(async |tx| app::actions::channels::join_channel(tx, &world.member, &rh).await).await?;
    world.enroll(&rh, &maestro).await?;
    wiki::write(
        world.workspace.id,
        Some(rh.id),
        &Draft {
            title: "Folha",
            summary: "Só do rh",
            content: "salário da diretoria",
        },
        None,
        Writer::Member(world.member.id),
    )
    .await?
    .unwrap();
    let creator = match asker {
        Asker::Ana | Asker::Chain => world.member.clone(),
        Asker::Bia => bia(&world).await?.1,
    };
    db::transaction(async |tx| app::actions::channels::join_channel(tx, &creator, &rh).await).await?;
    let mut routine = world.routine(&maestro, "Resuma o rh.").await?;
    update!(routine {
        channel_id: rh.id,
        creator_member_id: creator.id,
    })
    .await?;
    // The `Firing` waits for the `Device` in the queue; Bia leaves #rh before it starts.
    fire_now(&routine).await.expect("the Routine fires");
    let firing = runs_of(&maestro).await?.remove(0);
    create!(Message {
        channel_id: firing.channel_id,
        member_id: Some(world.member.id),
        sequence: 50,
        body: "novidade do rh",
    })
    .await?;
    if asker == Asker::Bia {
        app::actions::channels::leave_channel(&creator, &rh).await?;
    }
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");
    loop {
        match daemon.recv().await {
            Some(ServerMessage::RunStart { input, .. }) => return Ok(input),
            Some(_) => {}
            None => panic!("expected run.start"),
        }
    }
}

/// Scenario 9b: the `Wiki` index of a new session of the `Maestro` in #rh, for Bia, who left #rh while the `Firing`
/// waited, has no page of #rh; for Ana, in #rh, it has.
#[laravel::test]
async fn the_wiki_index_of_a_new_session_follows_the_member(_app: Application) -> laravel::Result<()> {
    let ana = firing_input_in_rh(Asker::Ana).await?;
    assert!(ana.contains("[[Folha]]"), "{ana}");
    assert!(ana.contains("novidade do rh"), "{ana}");

    let bia = firing_input_in_rh(Asker::Bia).await?;
    assert!(!bia.contains("[[Folha]]"), "{bia}");
    assert!(!bia.contains("novidade do rh"), "{bia}");

    Ok(())
}

/// Scenario 9c: the `Task` the `Maestro` creates for Ana has Ana as the one who put it there.
#[laravel::test]
async fn a_task_of_the_maestro_has_the_member_who_asked(app: Application) -> laravel::Result<()> {
    let mut ana = live_maestro(&app, Asker::Ana).await?;

    ana.call("create_task", json!({ "channel": "#produto", "title": "Plano" }))
        .await;

    let task = Task::query().filter(Task::title.eq("Plano")).first_or_fail().await?;
    assert_eq!(task.moved_by_member_id, Some(ana.world.member.id));

    Ok(())
}

/// Scenario 10: a page of #rh does not exist for Bia, and she writes no page of #rh or of a channel she is not in.
#[laravel::test]
async fn a_page_of_a_private_channel_does_not_exist_for_a_member_outside_it(app: Application) -> laravel::Result<()> {
    let mut live = live_maestro(&app, Asker::Bia).await?;

    for arguments in [
        json!({ "title": "Folha" }),
        json!({ "title": "Folha", "channel": "rh" }),
    ] {
        let read = live.call("wiki_read", arguments).await;
        assert_eq!(read["isError"], true);
        assert!(!text(&read).contains("diretoria"));
    }
    let search = live.call("wiki_search", json!({ "query": "folha" })).await;
    assert_eq!(text(&search), "No pages.");
    let write = json!({ "title": "Rota", "summary": "x", "content": "y", "channel": "produto" });
    refused(&live.call("wiki_write", write).await, "You are not in that channel.");
    let write = json!({ "title": "Rota", "summary": "x", "content": "y", "channel": "workspace" });
    assert_eq!(live.call("wiki_write", write).await["isError"], Value::Null);

    let mut ana = live_maestro(&app, Asker::Ana).await?;
    let read = ana
        .call("wiki_read", json!({ "title": "Folha", "channel": "rh" }))
        .await;
    assert!(text(&read).contains("diretoria"), "{read}");

    Ok(())
}

/// Scenario 12: the `Maestro` does not read its `DirectMessage` with another `Member`.
#[laravel::test]
async fn the_maestro_does_not_read_its_direct_message_with_another_member(app: Application) -> laravel::Result<()> {
    let mut live = live_maestro(&app, Asker::Bia).await?;
    let maestro = live.world.maestro().await?;
    let direct = open_direct_message(&live.world.member, DirectTarget::Agent(maestro)).await?;
    live.world
        .say(&app, &direct, "segredo da dm da Ana")
        .await
        .assert_status(201);
    // The Mention in the `DirectMessage` queues a `Run` of the `Maestro`; this test reads only.

    refused(
        &live
            .call("read_messages", json!({ "conversation": format!("dm:{}", direct.id) }))
            .await,
        "You are not in that conversation.",
    );
    let found = live.call("search_messages", json!({ "query": "segredo dm" })).await;
    assert_eq!(text(&found), "No messages.");

    Ok(())
}

/// Scenario 7, the reach: a `Firing` queued before its creator left reads and acts only in the conversation of the
/// `Run`.
#[laravel::test]
async fn a_firing_whose_creator_left_reaches_only_its_conversation(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let maestro = world.bind_maestro().await?;
    let (_, bia) = bia(&world).await?;
    let mut routine = world.routine(&maestro, "Resuma a semana.").await?;
    update!(routine {
        creator_member_id: bia.id
    })
    .await?;
    fire_now(&routine).await.expect("the Routine fires");
    let run = runs_of(&maestro).await?.remove(0);

    let reach = reach_of(&run, &maestro).await?.expect("the Maestro has a reach");
    assert!(reach.read.contains(&world.general.id) && reach.participate.contains(&world.general.id));

    remove_member(&world.owner, &bia).await.expect("Bia leaves");
    let reach = reach_of(&run, &maestro).await?.expect("the Maestro has a reach");
    assert_eq!(reach.read, [world.general.id]);
    assert_eq!(reach.participate, [world.general.id]);

    Ok(())
}

/// An ordinary `Agent` has no reach of a `Member`: it reads where it is, as before.
#[laravel::test]
async fn an_ordinary_agent_has_no_reach_of_a_member(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent: Agent = world.agent("revisor", "/r").await?;
    let routine = world.routine(&agent, "Revise.").await?;
    fire_now(&routine).await.expect("the Routine fires");
    let run = runs_of(&agent).await?.remove(0);

    assert!(reach_of(&run, &agent).await?.is_none());

    Ok(())
}
