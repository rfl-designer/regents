mod support;

use app::actions::direct_messages::{DirectTarget, open_direct_message};
use app::actions::members::remove_member;
use app::models::{
    Channel, ChannelParticipant, ChannelVisibility, ConversationKind, Invitation, Member, MemberRole, ReadMarker, User,
};
use app::services::workspace_stream::{StreamConnection, WorkspaceStream};
use laravel::db;
use laravel::task;
use laravel::testing::prelude::*;
use support::world::{World, world};

const INVITATION_TOKEN: &str = "z9y8x7w6v5u4t3s2r1q0p9o8n7m6l5k4j3i2h1g0f9e";

/// An active `Member` of the world's `Workspace`, in `general`.
async fn person(world: &World, name: &'static str, role: MemberRole) -> laravel::Result<(User, Member)> {
    let user = User::factory().state(move |user, _| user.name(name)).create().await?;
    let member = Member::factory()
        .for_(Member::workspace, &world.workspace)
        .for_(Member::user, &user)
        .state(move |member, _| member.role(role))
        .create()
        .await?;
    db::transaction(async |tx| app::actions::channels::join_channel(tx, &member, &world.general).await).await?;

    Ok((user, member))
}

fn direct_messages_url(world: &World) -> String {
    format!("/workspaces/{}/direct-messages", world.workspace.id)
}

fn conversation_url(world: &World, conversation: &Channel) -> String {
    world.channel_url(conversation)
}

async fn open(opener: &Member, other: &Member) -> laravel::Result<Channel> {
    open_direct_message(opener, DirectTarget::Member(other.clone())).await
}

async fn next_kind(connection: &mut StreamConnection) -> serde_json::Value {
    task::timeout(2.seconds(), connection.receiver.recv())
        .await
        .expect("the stream should deliver within 2 s")
        .expect("an envelope")
        .data
}

#[laravel::test]
async fn opening_with_the_same_member_from_each_side_returns_the_same_direct_message(
    _app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (_, bia) = person(&world, "Bia", MemberRole::Member).await?;

    let from_ana = open(&world.member, &bia).await?;
    let from_bia = open(&bia, &world.member).await?;

    assert_eq!(from_ana.id, from_bia.id);
    assert_eq!(from_ana.kind, ConversationKind::Direct);
    assert_eq!(from_ana.visibility, ChannelVisibility::Private);
    let (low, high) = (world.member.id.min(bia.id), world.member.id.max(bia.id));
    assert_eq!(from_ana.direct_key.as_deref(), Some(format!("m:{low}:{high}").as_str()));
    assert_eq!(from_ana.name, format!("dm:m:{low}:{high}"));
    assert_eq!(from_ana.workspace_id, world.workspace.id);
    assert_eq!(from_ana.direct_agent_id, None);
    let participants = ChannelParticipant::query()
        .filter(ChannelParticipant::channel_id.eq(from_ana.id))
        .count()
        .await?;
    assert_eq!(participants, 2);
    let directs = Channel::query()
        .filter(Channel::kind.eq(ConversationKind::Direct))
        .count()
        .await?;
    assert_eq!(directs, 1);

    Ok(())
}

#[laravel::test]
async fn the_store_endpoint_opens_the_direct_message_and_redirects_to_it(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Bia", MemberRole::Member).await?;

    app.post(direct_messages_url(&world))
        .acting_as(&world.owner)
        .json(json!({ "member_id": bia.id }))
        .await
        .assert_redirect_to(conversation_url(&world, &open(&world.member, &bia).await?));
    app.post(direct_messages_url(&world))
        .acting_as(&bia_user)
        .json(json!({ "member_id": world.member.id }))
        .await
        .assert_redirect_to(conversation_url(&world, &open(&world.member, &bia).await?));

    let directs = Channel::query()
        .filter(Channel::kind.eq(ConversationKind::Direct))
        .count()
        .await?;
    assert_eq!(directs, 1);

    Ok(())
}

#[laravel::test]
async fn the_store_endpoint_refuses_a_missing_ambiguous_or_own_target_and_hides_strangers(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (_, bia) = person(&world, "Bia", MemberRole::Member).await?;
    let (_, removed) = person(&world, "Caio", MemberRole::Member).await?;
    remove_member(&removed).await.expect("the member is removed");
    let stranger = Member::factory().create().await?;

    let choose = "Escolha uma pessoa ou um Agent.";
    for body in [json!({}), json!({ "member_id": bia.id, "agent_id": 1 })] {
        app.post(direct_messages_url(&world))
            .acting_as(&world.owner)
            .json(body)
            .await
            .assert_invalid_messages(&[("target", choose)]);
    }
    app.post(direct_messages_url(&world))
        .acting_as(&world.owner)
        .json(json!({ "member_id": world.member.id }))
        .await
        .assert_invalid_messages(&[("target", "Escolha outra pessoa.")]);
    for target in [stranger.id, removed.id] {
        app.post(direct_messages_url(&world))
            .acting_as(&world.owner)
            .json(json!({ "member_id": target }))
            .await
            .assert_not_found();
    }
    app.assert_database_count("channels", 1).await;

    Ok(())
}

#[laravel::test]
async fn the_create_endpoint_lists_the_other_active_members_by_name(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (_, zeca) = person(&world, "Zeca", MemberRole::Member).await?;
    let (_, bia) = person(&world, "Bia", MemberRole::Member).await?;
    let (_, removed) = person(&world, "Caio", MemberRole::Member).await?;
    remove_member(&removed).await.expect("the member is removed");

    app.get(format!("{}/create", direct_messages_url(&world)))
        .acting_as(&world.owner)
        .await
        .assert_status(200)
        .assert_json(json!({
            "members": [{ "id": bia.id, "name": "Bia" }, { "id": zeca.id, "name": "Zeca" }],
            "agents": [],
        }));

    Ok(())
}

#[laravel::test]
async fn a_third_member_who_is_also_an_owner_gets_404_everywhere(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (_, bia) = person(&world, "Bia", MemberRole::Member).await?;
    let (third, _) = person(&world, "Duda", MemberRole::Owner).await?;
    let direct = open(&world.member, &bia).await?;
    let published = world.say(&app, &direct, "Oi, Bia").await;
    published.assert_status(201);
    let message_id = published.json()["message"]["id"].clone();
    let url = conversation_url(&world, &direct);

    app.get(&url).acting_as(&third).await.assert_not_found();
    app.get(format!("{url}/messages"))
        .acting_as(&third)
        .await
        .assert_not_found();
    app.post(format!("{url}/messages"))
        .acting_as(&third)
        .json(json!({ "body": "Intruso", "client_id": laravel::str::uuid() }))
        .await
        .assert_not_found();
    app.put(format!("{url}/read-marker"))
        .acting_as(&third)
        .json(json!({ "message_id": message_id }))
        .await
        .assert_not_found();
    app.assert_database_count("messages", 1).await;

    Ok(())
}

#[laravel::test]
async fn the_direct_message_enters_the_other_members_shell_with_its_first_message(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Bia", MemberRole::Member).await?;
    let direct = open(&world.member, &bia).await?;
    let home = format!("/workspaces/{}/channels/{}", world.workspace.id, world.general.id);
    let stream = app.resolve::<WorkspaceStream>().await;
    let mut ana_stream = stream.connect(world.workspace.id, world.owner.id, None);
    let mut bia_stream = stream.connect(world.workspace.id, bia_user.id, None);

    app.get(&home)
        .acting_as(&bia_user)
        .await
        .assert_inertia()
        .has_count("shell.direct_messages", 0);

    world.say(&app, &direct, "Oi, Bia").await.assert_status(201);

    app.get(&home)
        .acting_as(&bia_user)
        .await
        .assert_inertia()
        .has_count("shell.direct_messages", 1)
        .equals("shell.direct_messages.0.id", direct.id)
        .equals("shell.direct_messages.0.unread_count", 1)
        .equals("shell.direct_messages.0.direct.members.0.name", "Ana")
        .has_count("shell.channels", 1);
    app.get(&home)
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("shell.direct_messages", 1)
        .equals("shell.direct_messages.0.unread_count", 0);

    for connection in [&mut ana_stream, &mut bia_stream] {
        let data = next_kind(connection).await;
        assert_eq!(data["conversation"]["kind"], json!("direct"));
        assert_eq!(data["conversation"]["id"], json!(direct.id));
        assert_eq!(
            data["conversation"]["direct"]["members"].as_array().map(Vec::len),
            Some(2)
        );
    }

    Ok(())
}

#[laravel::test]
async fn direct_messages_stay_out_of_channel_lists_and_refuse_channel_actions(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (_, bia) = person(&world, "Bia", MemberRole::Member).await?;
    let direct = open(&world.member, &bia).await?;
    let url = conversation_url(&world, &direct);
    let agent = world.agent("revisor", "/r").await?;

    app.get(format!("/workspaces/{}/channels", world.workspace.id))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("channels", 1);
    app.post(format!("{url}/participation"))
        .acting_as(&world.owner)
        .await
        .assert_not_found();
    app.delete(format!("{url}/participation"))
        .acting_as(&world.owner)
        .await
        .assert_not_found();
    app.post(format!("{url}/participants"))
        .acting_as(&world.owner)
        .json(json!({ "member_id": bia.id }))
        .await
        .assert_not_found();
    app.post(format!("{url}/agents"))
        .acting_as(&world.owner)
        .json(json!({ "agent_id": agent.id }))
        .await
        .assert_not_found();
    app.delete(format!("{url}/agents/{}", agent.id))
        .acting_as(&world.owner)
        .await
        .assert_not_found();

    app.get(&url)
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("conversation.channel.kind", "direct")
        .equals("conversation.channel.direct.members.1.name", "Bia")
        .has_count("conversation.addable_members", 0)
        .has_count("conversation.addable_agents", 0);

    Ok(())
}

#[laravel::test]
async fn removing_a_member_closes_the_direct_message_but_keeps_it_and_its_read_markers(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Bia", MemberRole::Member).await?;
    let direct = open(&world.member, &bia).await?;
    world.say(&app, &direct, "Oi, Bia").await.assert_status(201);
    world
        .say_as(&app, &bia_user, &direct, "Oi, Ana", laravel::str::uuid())
        .await
        .assert_status(201);

    remove_member(&bia).await.expect("the member is removed");

    let markers = |channel_id: i64| async move {
        ReadMarker::query()
            .filter(ReadMarker::member_id.eq(bia.id) & ReadMarker::channel_id.eq(channel_id))
            .count()
            .await
    };
    assert_eq!(markers(direct.id).await?, 1);
    assert_eq!(markers(world.general.id).await?, 0);
    let participants = ChannelParticipant::query()
        .filter(ChannelParticipant::channel_id.eq(direct.id))
        .count()
        .await?;
    assert_eq!(participants, 2);
    app.get(conversation_url(&world, &direct))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("conversation.messages", 2)
        .equals("conversation.channel.direct.members.1.removed", true);
    world
        .say(&app, &direct, "Você ainda está aí?")
        .await
        .assert_status(409)
        .assert_json(json!({ "error": "Bia não faz mais parte do Workspace" }));
    app.assert_database_count("messages", 2).await;

    Invitation::factory()
        .for_(Invitation::workspace, &world.workspace)
        .for_(Invitation::created_by, &world.member)
        .token(INVITATION_TOKEN)
        .create()
        .await?;
    app.post(format!("/invitations/{INVITATION_TOKEN}"))
        .acting_as(&bia_user)
        .await
        .assert_redirect();

    app.get(conversation_url(&world, &direct))
        .acting_as(&bia_user)
        .await
        .assert_inertia()
        .has_count("conversation.messages", 2);
    world
        .say_as(&app, &bia_user, &direct, "Voltei", laravel::str::uuid())
        .await
        .assert_status(201);
    world.say(&app, &direct, "Que bom").await.assert_status(201);
    app.assert_database_count("messages", 4).await;

    Ok(())
}
