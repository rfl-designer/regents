use app::actions::direct_messages::{DirectTarget, open_direct_message};
use app::actions::search::{Place, Query, Who};
use app::actions::workspaces::create_workspace;
use app::models::{Attachment, Channel, ChannelVisibility, Member, Message, User};
use laravel::db;
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use url::form_urlencoded::Serializer;

use crate::support::fake_daemon::FakeDaemon;
use crate::support::world::{World, world};

fn search_url(world: &World, params: &[(&str, &str)]) -> String {
    let mut query = Serializer::new(String::new());
    for (key, value) in params {
        query.append_pair(key, value);
    }

    format!("/workspaces/{}/search?{}", world.workspace.id, query.finish())
}

async fn search(app: &Application, world: &World, user: &User, text: &str) -> TestResponse {
    app.get(search_url(world, &[("q", text)])).acting_as(user).await
}

/// The ids of the results of a search, in order.
async fn found(app: &Application, world: &World, user: &User, text: &str) -> Vec<i64> {
    let response = search(app, world, user, text).await;
    response.assert_ok();

    ids_of(&response)
}

/// A prop of the Inertia page.
fn prop(response: &TestResponse, path: &str) -> Value {
    response.assert_inertia().prop(path).cloned().expect("a prop")
}

fn ids_of(response: &TestResponse) -> Vec<i64> {
    prop(response, "results")
        .as_array()
        .expect("results")
        .iter()
        .map(|result| result["id"].as_i64().expect("an id"))
        .collect()
}

async fn say(app: &Application, world: &World, channel: &Channel, body: &str) -> laravel::Result<i64> {
    let response = world.say(app, channel, body).await;
    response.assert_status(201);

    Ok(response.json()["message"]["id"].as_i64().expect("a message id"))
}

async fn private_channel(world: &World) -> laravel::Result<Channel> {
    let channel = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .state(|channel, _| channel.visibility(ChannelVisibility::Private))
        .create()
        .await?;
    db::transaction(async |tx| app::actions::channels::join_channel(tx, &world.member, &channel).await).await?;

    Ok(channel)
}

async fn member_of(user: &User) -> laravel::Result<Member> {
    Member::query()
        .filter(Member::user_id.eq(user.id))
        .first_or_fail()
        .await
}

/// An `Attachment` with no bytes, published with `body` in `channel`.
async fn with_file(
    app: &Application,
    world: &World,
    channel: &Channel,
    body: &str,
    name: &str,
) -> laravel::Result<i64> {
    let file = create!(Attachment {
        workspace_id: world.workspace.id,
        member_id: world.member.id,
        name: name,
        size: 5,
        content_type: "application/pdf",
        path: format!("{}/{}", world.workspace.id, laravel::str::uuid()),
    })
    .await?;
    let response = app
        .post(format!("{}/messages", world.channel_url(channel)))
        .acting_as(&world.owner)
        .json(json!({ "body": body, "client_id": laravel::str::uuid(), "attachment_ids": [file.id] }))
        .await;
    response.assert_status(201);

    Ok(response.json()["message"]["id"].as_i64().expect("a message id"))
}

async fn set_date(id: i64, day: &str) -> laravel::Result<()> {
    db::query!("UPDATE messages SET created_at = CAST({day} AS timestamp) WHERE id = {id}")
        .statement()
        .await?;

    Ok(())
}

#[test]
fn the_parser_takes_the_filters_out_of_the_words() {
    let query = Query::parse(r#"reembolso "do cliente" in:#Produto from:@Ana after:2026-12-01 before:2026-12-31"#);

    assert_eq!(query.text, r#"reembolso "do cliente""#);
    assert_eq!(query.place, Some(Place::Named("produto".to_owned())));
    assert_eq!(query.from, Some(Who::Handle("ana".to_owned())));
    assert_eq!(query.after.as_deref(), Some("2026-12-01"));
    assert_eq!(query.before.as_deref(), Some("2026-12-31"));

    let here = Query::parse("erro in:aqui from:me");
    assert_eq!(
        (here.text.as_str(), here.place, here.from),
        ("erro", Some(Place::Here), Some(Who::Me))
    );
    assert_eq!(Query::parse("in:here").place, Some(Place::Here));

    // A filter with no value, a day that does not exist and a quoted filter are words; the first value of a repeated filter wins.
    let plain = Query::parse(r#"in: after:2026-02-30 before:ontem "in:geral" from:ana from:bia"#);
    assert_eq!(plain.text, r#"in: after:2026-02-30 before:ontem "in:geral""#);
    assert_eq!((plain.place, plain.after, plain.before), (None, None, None));
    assert_eq!(plain.from, Some(Who::Handle("ana".to_owned())));
    assert_eq!(Query::parse("after:2028-02-29").after.as_deref(), Some("2028-02-29"));
    assert_eq!(Query::parse("after:2027-02-29").after, None);
}

#[laravel::test]
async fn a_search_without_accents_finds_the_text_and_the_file_name(app: Application) -> laravel::Result<()> {
    storage::fake("attachments")?;
    let world = world().await?;
    let text = say(&app, &world, &world.general, "Reunião sobre o reembolso dos clientes").await?;
    let file = with_file(&app, &world, &world.general, "veja", "relatório-final.pdf").await?;
    say(&app, &world, &world.general, "Almoço de sexta").await?;

    assert_eq!(found(&app, &world, &world.owner, "reuniao").await, [text]);
    assert_eq!(found(&app, &world, &world.owner, "REUNIÃO reembolsos").await, [text]);
    assert_eq!(found(&app, &world, &world.owner, "relatorio").await, [file]);
    assert_eq!(found(&app, &world, &world.owner, "pdf").await, [file]);
    assert_eq!(found(&app, &world, &world.owner, "relatório-final.pdf").await, [file]);
    assert!(found(&app, &world, &world.owner, "inexistente").await.is_empty());
    assert!(found(&app, &world, &world.owner, "").await.is_empty());

    let response = search(&app, &world, &world.owner, "reuniao").await;
    let results = &prop(&response, "results");
    assert_eq!(
        results[0]["snippet"]["parts"][0],
        json!({ "text": "Reunião", "hit": true })
    );
    assert_eq!(results[0]["snippet"]["parts"][1]["hit"], false);
    assert_eq!(results[0]["conversation"], "#geral");
    assert_eq!(results[0]["author"]["name"], "Ana");

    let response = search(&app, &world, &world.owner, "relatorio").await;
    assert_eq!(
        prop(&response, "results")[0]["files"][0]["marked"][0],
        json!({ "text": "relatório", "hit": true })
    );

    Ok(())
}

#[laravel::test]
async fn the_snippet_has_at_most_200_letters_around_the_first_word_found_and_no_markup(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let body = format!("{} <b>alvo</b> {}", "antes ".repeat(60), "depois ".repeat(60));
    say(&app, &world, &world.general, &body).await?;

    let response = search(&app, &world, &world.owner, "alvo").await;

    let snippet = &prop(&response, "results")[0]["snippet"];
    let parts = snippet["parts"].as_array().unwrap();
    let text: String = parts.iter().map(|part| part["text"].as_str().unwrap()).collect();
    assert!(text.chars().count() <= 200, "{}", text.chars().count());
    assert_eq!(
        (snippet["before"].clone(), snippet["after"].clone()),
        (json!(true), json!(true))
    );
    let marked: Vec<&str> = parts
        .iter()
        .filter(|part| part["hit"] == true)
        .map(|part| part["text"].as_str().unwrap())
        .collect();
    assert_eq!(marked, ["alvo"]);
    assert!(text.contains("<b>"), "the text stays text for the page to escape");

    Ok(())
}

#[laravel::test]
async fn a_member_finds_only_what_they_read(app: Application) -> laravel::Result<()> {
    storage::fake("attachments")?;
    let world = world().await?;
    let (inside, outside) = world.other_members().await?;
    let (inside_member, outside_member) = (member_of(&inside).await?, member_of(&outside).await?);
    let public = world.channel().await?;
    let private = private_channel(&world).await?;
    let direct = open_direct_message(&world.member, DirectTarget::Member(inside_member.clone())).await?;

    let in_general = say(&app, &world, &world.general, "palavra-chave no geral").await?;
    let in_public = say(&app, &world, &public, "palavra-chave em público sem entrar").await?;
    let in_private = say(&app, &world, &private, "palavra-chave no privado").await?;
    let in_direct = say(&app, &world, &direct, "palavra-chave na conversa direta").await?;
    let thread_public = app
        .post(format!("{}/messages/{in_public}/replies", world.channel_url(&public)))
        .acting_as(&world.owner)
        .json(json!({ "body": "palavra-chave na thread pública", "client_id": laravel::str::uuid() }))
        .await;
    thread_public.assert_status(201);
    let thread_public = thread_public.json()["message"]["id"].as_i64().unwrap();
    let thread_private = app
        .post(format!("{}/messages/{in_private}/replies", world.channel_url(&private)))
        .acting_as(&world.owner)
        .json(json!({ "body": "palavra-chave na thread privada", "client_id": laravel::str::uuid() }))
        .await;
    thread_private.assert_status(201);
    let thread_private = thread_private.json()["message"]["id"].as_i64().unwrap();
    let thread_direct = app
        .post(format!("{}/messages/{in_direct}/replies", world.channel_url(&direct)))
        .acting_as(&world.owner)
        .json(json!({ "body": "palavra-chave na thread direta", "client_id": laravel::str::uuid() }))
        .await;
    thread_direct.assert_status(201);
    let thread_direct = thread_direct.json()["message"]["id"].as_i64().unwrap();

    let stranger = User::factory().create().await?;
    let elsewhere = db::transaction(async |tx| create_workspace(tx, &stranger, "Outra").await).await?;
    let other_channel = Channel::find_or_fail(elsewhere.default_channel_id.unwrap()).await?;
    let foreign = create!(Message {
        channel_id: other_channel.id,
        member_id: member_of(&stranger).await?.id,
        sequence: 1,
        body: "palavra-chave de outro workspace",
    })
    .await?;

    let mut everywhere = found(&app, &world, &world.owner, "palavra-chave").await;
    everywhere.sort_unstable();
    let mut expected = vec![
        in_general,
        in_public,
        in_private,
        in_direct,
        thread_public,
        thread_private,
        thread_direct,
    ];
    expected.sort_unstable();
    assert_eq!(
        everywhere, expected,
        "the owner reads all of it, and nothing of the other Workspace"
    );

    let mut outsider = found(&app, &world, &outside, "palavra-chave").await;
    outsider.sort_unstable();
    let mut expected = vec![in_general, in_public, thread_public];
    expected.sort_unstable();
    assert_eq!(
        outsider, expected,
        "public Channels without joining; no private, no DirectMessage of others"
    );

    let mut party = found(&app, &world, &inside, "palavra-chave").await;
    party.sort_unstable();
    let mut expected = vec![in_general, in_public, in_direct, thread_public, thread_direct];
    expected.sort_unstable();
    assert_eq!(
        party, expected,
        "the other side of the DirectMessage reads it and its Thread"
    );

    assert!(
        !found(&app, &world, &world.owner, "palavra-chave")
            .await
            .contains(&foreign.id),
        "another Workspace never shows"
    );
    app.get(search_url(&world, &[("q", "palavra-chave")]))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    assert_eq!(outside_member.workspace_id, world.workspace.id);

    Ok(())
}

#[laravel::test]
async fn a_removed_member_finds_nothing(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (inside, _) = world.other_members().await?;
    say(&app, &world, &world.general, "palavra-chave").await?;
    app::actions::members::remove_member(&world.owner, &member_of(&inside).await?).await?;

    app.get(search_url(&world, &[("q", "palavra-chave")]))
        .acting_as(&inside)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn the_filters_in_from_and_the_dates_narrow_the_results(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (inside, _) = world.other_members().await?;
    let produto = {
        let channel = Channel::factory()
            .for_(Channel::workspace, &world.workspace)
            .state(|channel, _| channel.name("produto"))
            .create()
            .await?;
        db::transaction(async |tx| app::actions::channels::join_channel(tx, &world.member, &channel).await).await?;
        channel
    };
    let agent = world.agent("revisor", "/r").await?;
    let in_general = say(&app, &world, &world.general, "plano do trimestre").await?;
    let in_produto = say(&app, &world, &produto, "plano do produto").await?;
    let by_inside = app
        .post(format!("{}/messages", world.channel_url(&world.general)))
        .acting_as(&inside)
        .json(json!({ "body": "plano da engenharia", "client_id": laravel::str::uuid() }))
        .await;
    by_inside.assert_status(201);
    let by_inside = by_inside.json()["message"]["id"].as_i64().unwrap();
    let by_agent = create!(Message {
        channel_id: world.general.id,
        agent_id: agent.id,
        sequence: 90,
        body: "plano revisado",
    })
    .await?
    .id;
    let mut user = User::find_or_fail(inside.id).await?;
    update!(user { name: "Bia Souza" }).await?;
    let handle = {
        let user = User::find_or_fail(inside.id).await?;
        app::actions::mentions::handle_of(&user.name, &user.email, member_of(&inside).await?.id)
    };

    let sorted = |mut ids: Vec<i64>| {
        ids.sort_unstable();
        ids
    };
    let all = sorted(vec![in_general, in_produto, by_inside, by_agent]);
    assert_eq!(sorted(found(&app, &world, &world.owner, "plano").await), all);
    assert_eq!(
        found(&app, &world, &world.owner, "plano in:produto").await,
        [in_produto]
    );
    assert_eq!(
        found(&app, &world, &world.owner, "plano in:#PRODUTO").await,
        [in_produto]
    );
    assert_eq!(
        sorted(found(&app, &world, &world.owner, "plano in:geral").await),
        sorted(vec![in_general, by_inside, by_agent])
    );
    assert_eq!(
        found(&app, &world, &world.owner, "plano from:ana").await,
        [in_produto, in_general]
    );
    assert_eq!(
        found(&app, &world, &world.owner, "plano from:me").await,
        [in_produto, in_general]
    );
    assert_eq!(found(&app, &world, &inside, "plano from:me").await, [by_inside]);
    assert_eq!(
        found(&app, &world, &world.owner, &format!("plano from:{handle}")).await,
        [by_inside]
    );
    assert_eq!(
        found(&app, &world, &world.owner, "plano from:bia").await,
        [by_inside],
        "the first name finds bia-souza"
    );
    assert!(found(&app, &world, &world.owner, "plano from:bi").await.is_empty());
    assert_eq!(
        found(&app, &world, &world.owner, "plano from:revisor").await,
        [by_agent]
    );
    assert!(found(&app, &world, &world.owner, "plano from:ninguem").await.is_empty());
    assert_eq!(
        sorted(found(&app, &world, &world.owner, "from:ana from:revisor").await),
        sorted(vec![in_produto, in_general]),
        "filters alone list; the first from: wins"
    );

    set_date(in_general, "2026-01-10 08:00:00").await?;
    set_date(in_produto, "2026-02-01 23:59:00").await?;
    assert_eq!(
        sorted(found(&app, &world, &world.owner, "plano after:2026-02-01").await),
        sorted(vec![in_produto, by_inside, by_agent])
    );
    assert_eq!(
        found(&app, &world, &world.owner, "plano before:2026-01-10").await,
        [in_general]
    );
    assert_eq!(
        found(&app, &world, &world.owner, "plano after:2026-01-10 before:2026-02-01").await,
        [in_produto, in_general]
    );
    assert_eq!(
        found(&app, &world, &world.owner, "plano after:2026-01-11 before:2026-01-31").await,
        Vec::<i64>::new()
    );
    // The day is the day of the `Workspace` (São Paulo): 01:30 UTC of the 11th is 22:30 of the 10th.
    set_date(in_general, "2026-01-11 01:30:00").await?;
    assert_eq!(
        found(&app, &world, &world.owner, "plano after:2026-01-10 before:2026-01-10").await,
        [in_general]
    );
    assert!(
        found(&app, &world, &world.owner, "plano after:2026-01-11 before:2026-01-11")
            .await
            .is_empty()
    );

    // The form fields join the typed words, and `in:aqui` is the conversation of the field.
    let response = app
        .get(search_url(
            &world,
            &[
                ("q", "plano"),
                ("channel", "produto"),
                ("from", "ana"),
                ("after", "2026-02-01"),
            ],
        ))
        .acting_as(&world.owner)
        .await;
    assert_eq!(ids_of(&response), [in_produto]);
    let here = world.general.id.to_string();
    let response = app
        .get(search_url(&world, &[("q", "plano in:aqui from:ana"), ("here", &here)]))
        .acting_as(&world.owner)
        .await;
    assert_eq!(ids_of(&response), [in_general]);
    assert!(
        found(&app, &world, &world.owner, "plano in:aqui").await.is_empty(),
        "no conversation, no answer"
    );

    Ok(())
}

#[laravel::test]
async fn the_order_is_by_date_or_by_relevance_and_a_page_has_50(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let weak = say(
        &app,
        &world,
        &world.general,
        "foguete numa frase longa com muitas outras palavras soltas",
    )
    .await?;
    let strong = say(&app, &world, &world.general, "foguete foguete foguete").await?;
    let newest = say(&app, &world, &world.general, "outro foguete").await?;
    set_date(weak, "2026-03-01 10:00:00").await?;
    set_date(strong, "2026-03-02 10:00:00").await?;

    assert_eq!(
        found(&app, &world, &world.owner, "foguete").await,
        [newest, strong, weak]
    );
    let by_relevance = app
        .get(search_url(&world, &[("q", "foguete"), ("order", "relevance")]))
        .acting_as(&world.owner)
        .await;
    assert_eq!(ids_of(&by_relevance)[0], strong);

    for index in 0..52 {
        say(&app, &world, &world.general, &format!("paginado {index}")).await?;
    }
    let first = search(&app, &world, &world.owner, "paginado").await;
    assert_eq!(ids_of(&first).len(), 50);
    assert_eq!(prop(&first, "has_more"), true);
    let second = app
        .get(search_url(&world, &[("q", "paginado"), ("page", "2")]))
        .acting_as(&world.owner)
        .await;
    assert_eq!(ids_of(&second).len(), 2);
    assert_eq!(prop(&second, "has_more"), false);
    app.get(search_url(
        &world,
        &[("q", "paginado"), ("page", &i64::MAX.to_string())],
    ))
    .acting_as(&world.owner)
    .await
    .assert_ok();
    let mut all = ids_of(&first);
    all.extend(ids_of(&second));
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), 52, "no result twice, none lost");

    Ok(())
}

#[laravel::test]
async fn a_public_channel_opens_for_reading_and_the_attachment_and_the_result_agree(
    app: Application,
) -> laravel::Result<()> {
    let disk = storage::fake("attachments")?;
    let world = world().await?;
    let (_, outside) = world.other_members().await?;
    let public = world.channel().await?;
    let private = private_channel(&world).await?;
    let open = with_file(&app, &world, &public, "planilha", "orçamento.pdf").await?;
    let hidden = with_file(&app, &world, &private, "planilha", "cofre.pdf").await?;
    for id in [open, hidden] {
        let file = Attachment::query()
            .filter(Attachment::message_id.eq(id))
            .first_or_fail()
            .await?;
        disk.put(&file.path, "bytes").await?;
    }
    let (open_file, hidden_file) = (
        Attachment::query()
            .filter(Attachment::message_id.eq(open))
            .first_or_fail()
            .await?,
        Attachment::query()
            .filter(Attachment::message_id.eq(hidden))
            .first_or_fail()
            .await?,
    );

    // Found, so openable: the result, the page of the channel and the file.
    let response = search(&app, &world, &outside, "planilha").await;
    assert_eq!(ids_of(&response), [open]);
    let href = prop(&response, "results")[0]["href"].as_str().unwrap().to_owned();
    assert_eq!(
        href,
        format!("{}?message={open}#message-{open}", world.channel_url(&public))
    );
    let page = app.get(href.split('#').next().unwrap()).acting_as(&outside).await;
    page.assert_inertia()
        .component("channels/Show")
        .equals("conversation.channel.is_participant", false)
        .equals("conversation.messages.0.id", open)
        .equals("conversation.messages.0.attachments.0.id", open_file.id);
    app.get(&open_file.payload().url).acting_as(&outside).await.assert_ok();
    // The route of the file reads from the unjoined channel, with the same bytes a member gets.
    assert_eq!(
        app.get(&open_file.payload().url).acting_as(&outside).await.text(),
        "bytes"
    );

    // Not found, so not openable.
    assert!(!ids_of(&search(&app, &world, &outside, "cofre").await).contains(&hidden));
    app.get(world.channel_url(&private))
        .acting_as(&outside)
        .await
        .assert_not_found();
    app.get(&hidden_file.payload().url)
        .acting_as(&outside)
        .await
        .assert_not_found();
    app.get(format!("{}/messages", world.channel_url(&private)))
        .acting_as(&outside)
        .await
        .assert_not_found();

    // Reading is not posting.
    app.post(format!("{}/messages", world.channel_url(&public)))
        .acting_as(&outside)
        .json(json!({ "body": "oi", "client_id": laravel::str::uuid() }))
        .await
        .assert_not_found();
    app.get(format!("{}/messages", world.channel_url(&public)))
        .acting_as(&outside)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn a_result_far_back_opens_with_its_context_and_a_reply_opens_its_thread(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (_, outside) = world.other_members().await?;
    let old = say(&app, &world, &world.general, "agulha no palheiro").await?;
    for index in 0..60 {
        say(&app, &world, &world.general, &format!("ruído {index}")).await?;
    }
    let reply = app
        .post(format!("{}/messages/{old}/replies", world.channel_url(&world.general)))
        .acting_as(&world.owner)
        .json(json!({ "body": "resposta com tesouro", "client_id": laravel::str::uuid() }))
        .await;
    reply.assert_status(201);
    let reply = reply.json()["message"]["id"].as_i64().unwrap();

    let page = app
        .get(format!("{}?message={old}", world.channel_url(&world.general)))
        .acting_as(&outside)
        .await;
    page.assert_inertia().equals("conversation.messages.0.sequence", 1);
    assert_eq!(prop(&page, "conversation.messages").as_array().unwrap().len(), 61);
    let latest = app.get(world.channel_url(&world.general)).acting_as(&outside).await;
    assert_eq!(prop(&latest, "conversation.messages").as_array().unwrap().len(), 50);

    let response = search(&app, &world, &outside, "tesouro").await;
    let href = prop(&response, "results")[0]["href"].as_str().unwrap().to_owned();
    assert_eq!(
        href,
        format!(
            "{}?thread={old}&message={reply}#message-{reply}",
            world.channel_url(&world.general)
        )
    );
    app.get(href.split('#').next().unwrap())
        .acting_as(&outside)
        .await
        .assert_inertia()
        .equals("conversation.thread.parent.id", old)
        .equals("conversation.thread.messages.0.id", reply);

    Ok(())
}

struct Live {
    daemon: FakeDaemon,
    next: u64,
}

impl Live {
    async fn call(&mut self, run_id: i64, tool: &str, arguments: Value) -> Value {
        use regents_protocol::channel::{DaemonMessage, ServerMessage};
        self.next += 1;
        self.daemon
            .send(DaemonMessage::McpRequest {
                run_id,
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
}

#[laravel::test]
async fn search_messages_finds_only_the_conversations_where_the_agent_is(app: Application) -> laravel::Result<()> {
    use app::actions::device_channel::Presence;
    use app::models::Run;
    use regents_protocol::channel::ServerMessage;

    storage::fake("attachments")?;
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");
    world
        .say(&app, &world.general, "@revisor olhe")
        .await
        .assert_status(201);
    let Some(ServerMessage::RunStart { run_id, .. }) = daemon.recv().await else {
        panic!("expected run.start");
    };
    let run = Run::find_or_fail(run_id).await?;
    let mut live = Live { daemon, next: 0 };

    let public_without_agent = world.channel().await?;
    let private = private_channel(&world).await?;
    let (inside, _) = world.other_members().await?;
    let direct = open_direct_message(&world.member, DirectTarget::Member(member_of(&inside).await?)).await?;
    let with_agent = open_direct_message(&world.member, DirectTarget::Agent(agent.clone())).await?;
    let mine = with_file(
        &app,
        &world,
        &world.general,
        "o balanço do mês",
        "balanço-de-dezembro.pdf",
    )
    .await?;
    let other_agent = world.agent_outside("atlas", "/a").await?;
    world.enroll(&public_without_agent, &other_agent).await?;
    say(&app, &world, &public_without_agent, "o balanço sem o agente").await?;
    say(&app, &world, &private, "o balanço privado").await?;
    say(&app, &world, &direct, "o balanço direto de outros").await?;
    let direct_agent = {
        let response = world.say(&app, &with_agent, "o balanço do chat com o agente").await;
        response.assert_status(201);
        response.json()["message"]["id"].as_i64().unwrap()
    };

    let result = live
        .call(run.id, "search_messages", json!({ "query": "balanco" }))
        .await;

    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(text.contains(&format!("[id {mine} · #geral ")), "{text}");
    assert!(
        text.contains(&format!("[id {direct_agent} · dm:{} ", with_agent.id)),
        "{text}"
    );
    for outside in ["sem o agente", "privado", "direto de outros"] {
        assert!(!text.contains(outside), "{text}");
    }
    assert_eq!(
        text.lines().filter(|line| line.starts_with("[id ")).count(),
        2,
        "{text}"
    );
    let file = Attachment::query()
        .filter(Attachment::message_id.eq(mine))
        .first_or_fail()
        .await?;
    assert!(
        text.contains(&format!(
            "attachments: [id {} · balanço-de-dezembro.pdf · 5 bytes · application/pdf]",
            file.id
        )),
        "{text}"
    );
    assert!(!text.contains(&file.path), "no path: {text}");

    let by_file = live
        .call(run.id, "search_messages", json!({ "query": "dezembro in:here" }))
        .await;
    assert!(
        by_file["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains(&format!("[id {mine} "))
    );
    let nothing = live
        .call(run.id, "search_messages", json!({ "query": "balanco in:privado" }))
        .await;
    assert_eq!(nothing["content"][0]["text"], "No messages.");
    let none = live.call(run.id, "search_messages", json!({ "query": "" })).await;
    assert_eq!(none["content"][0]["text"], "No messages.");

    Ok(())
}

#[laravel::test]
async fn a_deleted_message_leaves_the_search_of_the_member_and_of_the_agent(app: Application) -> laravel::Result<()> {
    use app::actions::device_channel::Presence;
    use app::models::Run;
    use regents_protocol::channel::ServerMessage;

    storage::fake("attachments")?;
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");
    world
        .say(&app, &world.general, "@revisor olhe")
        .await
        .assert_status(201);
    let Some(ServerMessage::RunStart { run_id, .. }) = daemon.recv().await else {
        panic!("expected run.start");
    };
    let run = Run::find_or_fail(run_id).await?;
    let mut live = Live { daemon, next: 0 };
    let kept = with_file(&app, &world, &world.general, "o balanço fica", "balanco-fica.pdf").await?;
    let gone = with_file(&app, &world, &world.general, "o balanço sai", "balanco-sai.pdf").await?;
    assert_eq!(found(&app, &world, &world.owner, "balanco").await, vec![gone, kept]);

    app.delete(format!("{}/messages/{gone}", world.channel_url(&world.general)))
        .acting_as(&world.owner)
        .await
        .assert_status(200);

    assert_eq!(found(&app, &world, &world.owner, "balanco").await, vec![kept]);
    assert!(found(&app, &world, &world.owner, "sai").await.is_empty(), "the text");
    assert!(
        found(&app, &world, &world.owner, "balanco-sai").await.is_empty(),
        "the file name"
    );
    let in_general = format!("in:{}", world.general.name.to_lowercase());
    assert!(
        !found(&app, &world, &world.owner, &in_general).await.contains(&gone),
        "a filter alone"
    );
    let text = live
        .call(run.id, "search_messages", json!({ "query": "balanco" }))
        .await["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(text.contains(&format!("[id {kept} ")), "{text}");
    assert!(
        !text.contains(&format!("[id {gone} ")) && !text.contains("sai"),
        "{text}"
    );

    Ok(())
}

/// Ask 17 of M11: the same image and the same search, for whoever reads the private `Channel` and for the three who
/// do not. The `Agent` side is in `search_messages_finds_only_the_conversations_where_the_agent_is` and in
/// `mcp_attachments::fetch_attachment_names_the_file_for_the_daemon_inside_the_scope_and_refuses_outside_it`.
#[laravel::test]
async fn the_image_and_its_search_reach_only_who_reads_the_private_channel_now(
    app: Application,
) -> laravel::Result<()> {
    let disk = storage::fake("attachments")?;
    let world = world().await?;
    let private = private_channel(&world).await?;
    let (inside, outside) = world.other_members().await?;
    let removed = User::factory().create().await?;
    let removed_member = Member::factory()
        .for_(Member::workspace, &world.workspace)
        .for_(Member::user, &removed)
        .create()
        .await?;
    for member in [member_of(&inside).await?, removed_member.clone()] {
        db::transaction(async |tx| app::actions::channels::join_channel(tx, &member, &private).await).await?;
    }
    let stranger = User::factory().create().await?;
    db::transaction(async |tx| create_workspace(tx, &stranger, "Outra").await).await?;
    let path = format!("{}/{}", world.workspace.id, laravel::str::uuid());
    disk.put(&path, "png").await?;
    let file = create!(Attachment {
        workspace_id: world.workspace.id,
        member_id: world.member.id,
        name: "print-erro.png",
        size: 3,
        content_type: "image/png",
        path: path,
    })
    .await?;
    app.post(format!("{}/messages", world.channel_url(&private)))
        .acting_as(&world.owner)
        .json(
            json!({ "body": "o que diz esta imagem?", "client_id": laravel::str::uuid(), "attachment_ids": [file.id] }),
        )
        .await
        .assert_status(201);
    app::actions::members::remove_member(&world.owner, &removed_member).await?;
    let url = format!("/workspaces/{}/attachments/{}", world.workspace.id, file.id);

    let mut counts = Vec::new();
    for user in [&inside, &outside, &removed, &stranger] {
        let image = app.get(&url).acting_as(user).await.status().as_u16();
        let page = search(&app, &world, user, "print-erro").await;
        let results = match page.status().as_u16() {
            200 => ids_of(&page).len(),
            _ => 0,
        };
        counts.push((image, page.status().as_u16(), results));
    }

    assert_eq!(counts, [(200, 200, 1), (404, 200, 0), (404, 404, 0), (404, 404, 0)]);

    Ok(())
}

#[laravel::test]
async fn the_snippet_shows_the_text_without_the_markdown_marks(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    say(
        &app,
        &world,
        &world.general,
        "## Falha\n> **ERRO 418** no [checkout](https://loja.test/pagar) depois do `deploy` em #produto\n---\n* * *\n- TANGERINA-82",
    )
    .await?;

    let response = search(&app, &world, &world.owner, "418").await;

    let text: String = prop(&response, "results.0.snippet.parts")
        .as_array()
        .expect("parts")
        .iter()
        .map(|part| part["text"].as_str().expect("text"))
        .collect();
    assert_eq!(
        text,
        "Falha ERRO 418 no checkout depois do deploy em #produto TANGERINA-82"
    );

    Ok(())
}

#[laravel::test]
async fn a_pasted_print_is_found_by_its_name_without_the_extension(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("attachments")?;
    let world = world().await?;
    let path = format!("{}/{}", world.workspace.id, laravel::str::uuid());
    disk.put(&path, "png").await?;
    let file = create!(Attachment {
        workspace_id: world.workspace.id,
        member_id: world.member.id,
        name: "print-2026-12-10-094353.png",
        size: 3,
        content_type: "image/png",
        path: path,
    })
    .await?;
    let response = app
        .post(format!("{}/messages", world.channel_url(&world.general)))
        .acting_as(&world.owner)
        .json(json!({ "body": "Erro JABUTICABA-93", "client_id": laravel::str::uuid(), "attachment_ids": [file.id] }))
        .await;
    response.assert_status(201);
    let id = response.json()["message"]["id"].as_i64().unwrap();

    for text in [
        "print-2026-12-10-094353",
        "print-2026",
        "print-2026-12-10-094353.png",
        "JABUTICABA-93",
    ] {
        assert_eq!(found(&app, &world, &world.owner, text).await, [id], "{text}");
    }
    assert!(found(&app, &world, &world.owner, "print-2025").await.is_empty());

    Ok(())
}
