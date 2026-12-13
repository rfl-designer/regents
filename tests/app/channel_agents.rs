use app::actions::channels::join_channel;
use app::actions::workspaces::create_workspace;
use app::models::{
    Agent, AgentChannelParticipant, Channel, ChannelVisibility, Device, DeviceGrant, Member, MemberRole, User,
    Workspace,
};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;

struct Setup {
    owner: User,
    workspace: Workspace,
    grant: DeviceGrant,
}

async fn setup() -> laravel::Result<Setup> {
    let owner = User::factory().state(|user, _| user.name("Ana")).create().await?;
    let workspace = db::transaction(async |tx| create_workspace(tx, &owner, "Orquestra").await).await?;
    let device = Device::factory()
        .for_(Device::user, &owner)
        .online()
        .state(|device, _| device.name("mac-da-ana"))
        .create()
        .await?;
    let grant = DeviceGrant::factory()
        .for_(DeviceGrant::device, &device)
        .for_(DeviceGrant::workspace, &workspace)
        .create()
        .await?;

    Ok(Setup {
        owner,
        workspace,
        grant,
    })
}

async fn agent_in(workspace: &Workspace, grant: &DeviceGrant, name: &'static str) -> laravel::Result<Agent> {
    Agent::factory()
        .for_(Agent::workspace, workspace)
        .for_(Agent::device_grant, grant)
        .state(move |agent, _| agent.name(name))
        .create()
        .await
}

async fn paused_agent_in(workspace: &Workspace, grant: &DeviceGrant, name: &'static str) -> laravel::Result<Agent> {
    Agent::factory()
        .for_(Agent::workspace, workspace)
        .for_(Agent::device_grant, grant)
        .paused()
        .state(move |agent, _| agent.name(name))
        .create()
        .await
}

async fn member_row(workspace: &Workspace, user: &User) -> laravel::Result<Member> {
    Member::query()
        .filter(Member::workspace_id.eq(workspace.id) & Member::user_id.eq(user.id))
        .first_or_fail()
        .await
}

async fn member_in(workspace: &Workspace, role: MemberRole) -> laravel::Result<(User, Member)> {
    let user = User::factory().create().await?;
    let member = Member::factory()
        .for_(Member::workspace, workspace)
        .for_(Member::user, &user)
        .state(move |member, _| member.role(role))
        .create()
        .await?;

    Ok((user, member))
}

async fn channel_of(workspace: &Workspace, member: &Member, visibility: ChannelVisibility) -> laravel::Result<Channel> {
    let channel = Channel::factory()
        .for_(Channel::workspace, workspace)
        .state(move |channel, _| channel.visibility(visibility))
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, member, &channel).await).await?;

    Ok(channel)
}

async fn enroll(channel: &Channel, agent: &Agent) -> laravel::Result<()> {
    create!(AgentChannelParticipant {
        channel_id: channel.id,
        agent_id: agent.id,
    })
    .await?;

    Ok(())
}

async fn agent_count(channel: &Channel) -> laravel::Result<u64> {
    AgentChannelParticipant::query()
        .filter(AgentChannelParticipant::channel_id.eq(channel.id))
        .count()
        .await
}

fn channel_url(workspace: &Workspace, channel: &Channel) -> String {
    format!("/workspaces/{}/channels/{}", workspace.id, channel.id)
}

fn agents_url(workspace: &Workspace, channel: &Channel) -> String {
    format!("{}/agents", channel_url(workspace, channel))
}

fn agent_url(workspace: &Workspace, channel: &Channel, agent: &Agent) -> String {
    format!("{}/{}", agents_url(workspace, channel), agent.id)
}

#[laravel::test]
async fn a_participant_adds_and_removes_an_agent_and_adding_twice_keeps_one_participation(
    app: Application,
) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        grant,
    } = setup().await?;
    let member = member_row(&workspace, &owner).await?;
    let channel = channel_of(&workspace, &member, ChannelVisibility::Private).await?;
    let agent = agent_in(&workspace, &grant, "revisor").await?;

    for _ in 0..2 {
        app.post(agents_url(&workspace, &channel))
            .acting_as(&owner)
            .json(json!({ "agent_id": agent.id }))
            .await
            .assert_redirect_to(channel_url(&workspace, &channel));
        assert_eq!(agent_count(&channel).await?, 1);
    }

    app.delete(agent_url(&workspace, &channel, &agent))
        .acting_as(&owner)
        .await
        .assert_redirect_to(channel_url(&workspace, &channel));
    assert_eq!(agent_count(&channel).await?, 0);

    app.delete(agent_url(&workspace, &channel, &agent))
        .acting_as(&owner)
        .await
        .assert_redirect_to(channel_url(&workspace, &channel));
    assert_eq!(agent_count(&channel).await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_non_participant_of_a_private_channel_gets_404_even_as_owner_or_admin(
    app: Application,
) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        grant,
    } = setup().await?;
    let (insider, member) = member_in(&workspace, MemberRole::Member).await?;
    let private = channel_of(&workspace, &member, ChannelVisibility::Private).await?;
    let agent = agent_in(&workspace, &grant, "revisor").await?;
    let enrolled = agent_in(&workspace, &grant, "implementador").await?;
    enroll(&private, &enrolled).await?;
    let (admin, _) = member_in(&workspace, MemberRole::Admin).await?;

    app.post(agents_url(&workspace, &private))
        .acting_as(&insider)
        .json(json!({ "agent_id": agent.id }))
        .await
        .assert_redirect_to(channel_url(&workspace, &private));
    app.delete(agent_url(&workspace, &private, &agent))
        .acting_as(&insider)
        .await
        .assert_redirect_to(channel_url(&workspace, &private));
    assert_eq!(agent_count(&private).await?, 1);

    for outsider in [&owner, &admin] {
        app.post(agents_url(&workspace, &private))
            .acting_as(outsider)
            .json(json!({ "agent_id": agent.id }))
            .await
            .assert_not_found();
        app.delete(agent_url(&workspace, &private, &enrolled))
            .acting_as(outsider)
            .await
            .assert_not_found();
    }
    assert_eq!(agent_count(&private).await?, 1);

    Ok(())
}

#[laravel::test]
async fn an_agent_of_another_workspace_gets_404(app: Application) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        grant,
    } = setup().await?;
    let member = member_row(&workspace, &owner).await?;
    let channel = channel_of(&workspace, &member, ChannelVisibility::Private).await?;
    let other = setup().await?;
    let foreign = agent_in(&other.workspace, &other.grant, "revisor").await?;
    let own = agent_in(&workspace, &grant, "implementador").await?;
    app.post(agents_url(&workspace, &channel))
        .acting_as(&owner)
        .json(json!({ "agent_id": own.id }))
        .await
        .assert_redirect_to(channel_url(&workspace, &channel));

    app.post(agents_url(&workspace, &channel))
        .acting_as(&owner)
        .json(json!({ "agent_id": foreign.id }))
        .await
        .assert_not_found();
    app.delete(agent_url(&workspace, &channel, &foreign))
        .acting_as(&owner)
        .await
        .assert_not_found();
    assert_eq!(agent_count(&channel).await?, 1);

    Ok(())
}

#[laravel::test]
async fn a_paused_agent_is_not_added_but_stays_removable(app: Application) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        grant,
    } = setup().await?;
    let member = member_row(&workspace, &owner).await?;
    let channel = channel_of(&workspace, &member, ChannelVisibility::Public).await?;
    let paused = paused_agent_in(&workspace, &grant, "revisor").await?;

    app.post(agents_url(&workspace, &channel))
        .acting_as(&owner)
        .json(json!({ "agent_id": paused.id }))
        .await
        .assert_invalid_messages(&[("agent_id", "Este Agent está pausado.")]);
    assert_eq!(agent_count(&channel).await?, 0);

    enroll(&channel, &paused).await?;
    app.delete(agent_url(&workspace, &channel, &paused))
        .acting_as(&owner)
        .await
        .assert_redirect_to(channel_url(&workspace, &channel));
    assert_eq!(agent_count(&channel).await?, 0);

    Ok(())
}

#[laravel::test]
async fn the_conversation_lists_the_agents_of_the_channel_and_the_addable_ones(
    app: Application,
) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        grant,
    } = setup().await?;
    let member = member_row(&workspace, &owner).await?;
    let channel = channel_of(&workspace, &member, ChannelVisibility::Public).await?;
    let mut inside = agent_in(&workspace, &grant, "revisor").await?;
    update!(inside {
        description: "Revisa os PRs."
    })
    .await?;
    let paused = paused_agent_in(&workspace, &grant, "antigo").await?;
    let outside = agent_in(&workspace, &grant, "implementador").await?;
    paused_agent_in(&workspace, &grant, "dormindo").await?;
    enroll(&channel, &inside).await?;
    enroll(&channel, &paused).await?;
    let other = setup().await?;
    agent_in(&other.workspace, &other.grant, "estranho").await?;

    app.get(channel_url(&workspace, &channel))
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals(
            "conversation.agents",
            json!([
                {
                    "id": paused.id, "name": "antigo", "description": null, "kit": paused.kit(), "cli": paused.cli, "paused": true, "activity": "idle", "has_active_run": false, "is_maestro": false,
                    "device": { "name": "mac-da-ana", "state": "online" }, "owner_name": "Ana",
                },
                {
                    "id": inside.id, "name": "revisor", "description": "Revisa os PRs.", "kit": inside.kit(), "cli": inside.cli, "paused": false, "activity": "idle", "has_active_run": false, "is_maestro": false,
                    "device": { "name": "mac-da-ana", "state": "online" }, "owner_name": "Ana",
                },
            ]),
        )
        .equals(
            "conversation.addable_agents",
            json!([{
                "id": outside.id, "name": "implementador", "kit": outside.kit(), "cli": outside.cli,
                "device_name": "mac-da-ana", "owner_name": "Ana",
            }]),
        );

    let (visitor, _) = member_in(&workspace, MemberRole::Member).await?;
    app.get(channel_url(&workspace, &channel))
        .acting_as(&visitor)
        .await
        .assert_inertia()
        .equals("conversation.agents", json!([]))
        .equals("conversation.addable_agents", json!([]));

    Ok(())
}

#[laravel::test]
async fn the_agent_page_lists_the_channels_the_viewer_can_see(app: Application) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        grant,
    } = setup().await?;
    let member = member_row(&workspace, &owner).await?;
    let (viewer, viewer_member) = member_in(&workspace, MemberRole::Member).await?;
    let agent = agent_in(&workspace, &grant, "revisor").await?;
    let public = channel_of(&workspace, &member, ChannelVisibility::Public).await?;
    let shared = channel_of(&workspace, &viewer_member, ChannelVisibility::Private).await?;
    let hidden = channel_of(&workspace, &member, ChannelVisibility::Private).await?;
    for channel in [&public, &shared, &hidden] {
        enroll(channel, &agent).await?;
    }
    let mut expected = vec![
        json!({ "id": public.id, "name": public.name, "visibility": "public" }),
        json!({ "id": shared.id, "name": shared.name, "visibility": "private" }),
    ];
    expected.sort_by_key(|item| item["name"].as_str().map(str::to_owned));

    app.get(format!("/workspaces/{}/agents/{}", workspace.id, agent.id))
        .acting_as(&viewer)
        .await
        .assert_inertia()
        .component("agents/Show")
        .equals("channels", json!(expected));

    Ok(())
}
