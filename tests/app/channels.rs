use app::actions::channels::join_channel;
use app::actions::messages::{PublishTarget, publish_message};
use app::actions::read_markers::unread_count;
use app::actions::workspaces::create_workspace;
use app::events::MembershipChanged;
use app::models::{Channel, ChannelVisibility, Member, User, Workspace};
use laravel::db;
use laravel::event;
use laravel::testing::prelude::*;

struct Setup {
    user: User,
    member: Member,
    workspace: Workspace,
}

async fn setup() -> laravel::Result<Setup> {
    let user = User::factory().create().await?;
    let workspace = db::transaction(async |tx| create_workspace(tx, &user, "Orquestra").await).await?;
    let member = Member::query()
        .filter(Member::workspace_id.eq(workspace.id) & Member::user_id.eq(user.id))
        .first_or_fail()
        .await?;

    Ok(Setup {
        user,
        member,
        workspace,
    })
}

/// A new active `Member` of the `Workspace`, in no `Channel`.
async fn member_in(workspace: &Workspace, name: &'static str) -> laravel::Result<(User, Member)> {
    let user = User::factory().state(move |user, _| user.name(name)).create().await?;
    let member = Member::factory()
        .for_(Member::workspace, workspace)
        .for_(Member::user, &user)
        .create()
        .await?;

    Ok((user, member))
}

/// A `Channel` of the `Workspace` in which `member` participates, with `messages` from them.
async fn channel_with(
    workspace: &Workspace,
    member: &Member,
    visibility: ChannelVisibility,
    messages: usize,
) -> laravel::Result<Channel> {
    let channel = Channel::factory()
        .for_(Channel::workspace, workspace)
        .state(move |channel, _| channel.visibility(visibility))
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, member, &channel).await).await?;
    for _ in 0..messages {
        publish_message(
            member,
            PublishTarget::Conversation(&channel),
            "Oi",
            laravel::str::uuid(),
        )
        .await
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
    }

    Channel::find_or_fail(channel.id).await
}

fn channels_url(workspace: &Workspace) -> String {
    format!("/workspaces/{}/channels", workspace.id)
}

fn channel_url(workspace: &Workspace, channel_id: i64) -> String {
    format!("/workspaces/{}/channels/{channel_id}", workspace.id)
}

fn participation_url(workspace: &Workspace, channel_id: i64) -> String {
    format!("{}/participation", channel_url(workspace, channel_id))
}

fn participants_url(workspace: &Workspace, channel_id: i64) -> String {
    format!("{}/participants", channel_url(workspace, channel_id))
}

fn index_item(channel: &Channel, is_participant: bool) -> serde_json::Value {
    json!({ "id": channel.id, "name": channel.name, "is_participant": is_participant })
}

#[laravel::test]
async fn a_name_is_normalized_and_must_be_unique_and_not_only_symbols(app: Application) -> laravel::Result<()> {
    let Setup { user, workspace, .. } = setup().await?;

    let response = app
        .post(channels_url(&workspace))
        .acting_as(&user)
        .json(json!({ "name": "  Projeto   Novo ", "visibility": "public" }))
        .await;

    let channel = Channel::query()
        .filter(Channel::workspace_id.eq(workspace.id) & Channel::name.eq("projeto-novo"))
        .first_or_fail()
        .await?;
    response.assert_redirect_to(channel_url(&workspace, channel.id));

    for (name, error) in [
        ("PROJETO novo", "Já existe um canal com este nome."),
        ("Projéto Novo", "Já existe um canal com este nome."),
        ("!!! ***", "Use letras, números e hífens."),
    ] {
        app.post(channels_url(&workspace))
            .acting_as(&user)
            .json(json!({ "name": name, "visibility": "private" }))
            .await
            .assert_invalid_messages(&[("name", error)]);
    }
    assert_eq!(
        Channel::query()
            .filter(Channel::workspace_id.eq(workspace.id))
            .count()
            .await?,
        2
    );

    Ok(())
}

#[laravel::test]
async fn entering_a_channel_with_messages_leaves_nothing_unread(app: Application) -> laravel::Result<()> {
    let Setup { member, workspace, .. } = setup().await?;
    let channel = channel_with(&workspace, &member, ChannelVisibility::Public, 3).await?;
    let (newcomer, newcomer_member) = member_in(&workspace, "Bia").await?;

    app.get(channels_url(&workspace))
        .acting_as(&newcomer)
        .await
        .assert_inertia()
        .component("channels/Index")
        .contains("channels", index_item(&channel, false));

    app.post(participation_url(&workspace, channel.id))
        .acting_as(&newcomer)
        .await
        .assert_redirect_to(channel_url(&workspace, channel.id));

    assert_eq!(unread_count(newcomer_member.id, channel.id).await?, 0);
    app.get(channels_url(&workspace))
        .acting_as(&newcomer)
        .await
        .assert_inertia()
        .contains("channels", index_item(&channel, true));

    Ok(())
}

#[laravel::test]
async fn a_member_added_to_a_private_channel_reads_the_earlier_messages(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        member,
        workspace,
    } = setup().await?;
    let channel = channel_with(&workspace, &member, ChannelVisibility::Private, 2).await?;
    let (guest, guest_member) = member_in(&workspace, "Bia").await?;

    app.post(participants_url(&workspace, channel.id))
        .acting_as(&user)
        .json(json!({ "member_id": guest_member.id }))
        .await
        .assert_redirect_to(channel_url(&workspace, channel.id));

    app.get(channel_url(&workspace, channel.id))
        .acting_as(&guest)
        .await
        .assert_inertia()
        .equals("conversation.channel.is_participant", true)
        .has_count("conversation.messages", 2);

    Ok(())
}

#[laravel::test]
async fn outsiders_of_a_private_channel_cannot_enter_it_or_add_members(app: Application) -> laravel::Result<()> {
    let Setup { member, workspace, .. } = setup().await?;
    let channel = channel_with(&workspace, &member, ChannelVisibility::Private, 0).await?;
    let (outsider, outsider_member) = member_in(&workspace, "Bia").await?;
    let events = event::fake();

    app.post(participants_url(&workspace, channel.id))
        .acting_as(&outsider)
        .json(json!({ "member_id": outsider_member.id }))
        .await
        .assert_not_found();
    app.post(participation_url(&workspace, channel.id))
        .acting_as(&outsider)
        .await
        .assert_not_found();

    app.assert_database_missing(
        "channel_participants",
        json!({ "channel_id": channel.id, "member_id": outsider_member.id }),
    )
    .await;
    events.assert_nothing_dispatched();

    // The same requests work on a `Public` one, so the 404 above is the privacy rule.
    let public = channel_with(&workspace, &member, ChannelVisibility::Public, 0).await?;
    app.post(participation_url(&workspace, public.id))
        .acting_as(&outsider)
        .await
        .assert_redirect_to(channel_url(&workspace, public.id));

    Ok(())
}

#[laravel::test]
async fn create_enter_leave_and_add_dispatch_membership_changed_for_the_affected_user(
    app: Application,
) -> laravel::Result<()> {
    let Setup {
        user,
        member,
        workspace,
    } = setup().await?;
    let public = channel_with(&workspace, &member, ChannelVisibility::Public, 0).await?;
    let private = channel_with(&workspace, &member, ChannelVisibility::Private, 0).await?;
    let (other, other_member) = member_in(&workspace, "Bia").await?;
    let dispatched_for =
        |user_id: i64| move |event: &MembershipChanged| event.workspace_id == workspace.id && event.user_id == user_id;

    let events = event::fake();
    app.post(channels_url(&workspace))
        .acting_as(&user)
        .json(json!({ "name": "novo", "visibility": "public" }))
        .await
        .assert_redirect();
    events.assert_dispatched_times::<MembershipChanged>(1);
    events.assert_dispatched_where::<MembershipChanged>(dispatched_for(user.id));

    let events = event::fake();
    app.post(participation_url(&workspace, public.id))
        .acting_as(&other)
        .await
        .assert_redirect();
    events.assert_dispatched_times::<MembershipChanged>(1);
    events.assert_dispatched_where::<MembershipChanged>(dispatched_for(other.id));

    let events = event::fake();
    app.post(participation_url(&workspace, public.id))
        .acting_as(&other)
        .await
        .assert_redirect();
    events.assert_nothing_dispatched();

    let events = event::fake();
    app.delete(participation_url(&workspace, public.id))
        .acting_as(&other)
        .await
        .assert_redirect_to(format!("/workspaces/{}", workspace.id));
    events.assert_dispatched_times::<MembershipChanged>(1);
    events.assert_dispatched_where::<MembershipChanged>(dispatched_for(other.id));

    let events = event::fake();
    app.post(participants_url(&workspace, private.id))
        .acting_as(&user)
        .json(json!({ "member_id": other_member.id }))
        .await
        .assert_redirect();
    events.assert_dispatched_times::<MembershipChanged>(1);
    events.assert_dispatched_where::<MembershipChanged>(dispatched_for(other.id));

    let events = event::fake();
    app.post(participants_url(&workspace, private.id))
        .acting_as(&user)
        .json(json!({ "member_id": other_member.id }))
        .await
        .assert_redirect_to(channel_url(&workspace, private.id));
    events.assert_nothing_dispatched();

    Ok(())
}

#[laravel::test]
async fn addable_members_are_the_active_members_outside_the_private_channel(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        member,
        workspace,
    } = setup().await?;
    let private = channel_with(&workspace, &member, ChannelVisibility::Private, 0).await?;
    let public = channel_with(&workspace, &member, ChannelVisibility::Public, 0).await?;
    let (_, inside) = member_in(&workspace, "Carla").await?;
    db::transaction(async |tx| join_channel(tx, &inside, &private).await).await?;
    let (_, bruno) = member_in(&workspace, "Bruno").await?;
    let (_, ana) = member_in(&workspace, "Ana").await?;
    Member::factory()
        .removed()
        .for_(Member::workspace, &workspace)
        .create()
        .await?;
    Member::factory().create().await?;

    app.get(channel_url(&workspace, private.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals(
            "conversation.addable_members",
            json!([{ "id": ana.id, "name": "Ana" }, { "id": bruno.id, "name": "Bruno" }]),
        );
    app.get(channel_url(&workspace, public.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("conversation.addable_members", json!([]));

    app.post(participants_url(&workspace, public.id))
        .acting_as(&user)
        .json(json!({ "member_id": ana.id }))
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn opening_a_public_channel_without_participating_reads_its_messages_and_offers_to_join(
    app: Application,
) -> laravel::Result<()> {
    let Setup { member, workspace, .. } = setup().await?;
    let channel = channel_with(&workspace, &member, ChannelVisibility::Public, 2).await?;
    let (visitor, _) = member_in(&workspace, "Bia").await?;

    app.get(channel_url(&workspace, channel.id))
        .acting_as(&visitor)
        .await
        .assert_inertia()
        .equals("conversation.channel.is_participant", false)
        .has_count("conversation.messages", 2)
        .equals("conversation.read_marker", json!(null))
        .equals("conversation.addable_members", json!([]));

    Ok(())
}

#[laravel::test]
async fn a_channel_outlives_its_last_participant(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        member,
        workspace,
    } = setup().await?;
    let channel = channel_with(&workspace, &member, ChannelVisibility::Private, 1).await?;

    app.delete(participation_url(&workspace, channel.id))
        .acting_as(&user)
        .await
        .assert_redirect_to(format!("/workspaces/{}", workspace.id));

    assert!(Channel::find(channel.id).await?.is_some());
    app.assert_database_missing("channel_participants", json!({ "channel_id": channel.id }))
        .await;
    app.assert_database_missing(
        "read_markers",
        json!({ "channel_id": channel.id, "member_id": member.id }),
    )
    .await;

    Ok(())
}

#[laravel::test(app = app::testing::without_workspace)]
async fn channel_routes_are_hidden_with_the_workspace_flag_off(app: Application) {
    let url = "/workspaces/1/channels";

    app.get(url).await.assert_not_found();
    app.post(url).form([("name", "geral")]).await.assert_not_found();
    app.post(format!("{url}/1/participation")).await.assert_not_found();
    app.delete(format!("{url}/1/participation")).await.assert_not_found();
    app.post(format!("{url}/1/participants")).await.assert_not_found();
}
