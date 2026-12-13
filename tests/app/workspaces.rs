use app::actions::channels::join_channel;
use app::actions::workspaces::create_workspace;
use app::events::MembershipChanged;
use app::models::{Channel, ChannelVisibility, Member, MemberRole, User, Workspace};
use laravel::db;
use laravel::event;
use laravel::model::update;
use laravel::testing::prelude::*;

async fn workspace_for(user: &User, name: &str) -> laravel::Result<Workspace> {
    db::transaction(async |tx| create_workspace(tx, user, name).await).await
}

async fn member_of(user: &User, workspace: &Workspace) -> laravel::Result<Member> {
    Member::query()
        .filter(Member::workspace_id.eq(workspace.id) & Member::user_id.eq(user.id))
        .first_or_fail()
        .await
}

fn workspace_url(workspace: &Workspace) -> String {
    format!("/workspaces/{}", workspace.id)
}

fn channel_url(workspace: &Workspace, channel_id: i64) -> String {
    format!("/workspaces/{}/channels/{channel_id}", workspace.id)
}

fn general_id(workspace: &Workspace) -> i64 {
    workspace
        .default_channel_id
        .expect("every workspace has a default channel")
}

#[laravel::test]
async fn creating_a_workspace_makes_the_user_owner_of_it_and_of_general(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let response = app
        .post("/workspaces")
        .acting_as(&user)
        .form([("name", "  Orquestra  ")])
        .await;

    let workspace = Workspace::query()
        .filter(Workspace::name.eq("Orquestra"))
        .first_or_fail()
        .await?;
    response.assert_redirect_to(channel_url(&workspace, general_id(&workspace)));

    let general = Channel::find_or_fail(general_id(&workspace)).await?;
    assert_eq!(
        (general.workspace_id, general.name.as_str(), general.visibility),
        (workspace.id, "geral", ChannelVisibility::Public)
    );
    let owner = member_of(&user, &workspace).await?;
    assert_eq!(owner.role, MemberRole::Owner);
    app.assert_database_has(
        "channel_participants",
        json!({ "channel_id": general.id, "member_id": owner.id }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn creating_a_workspace_dispatches_membership_changed_for_the_creator(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let events = event::fake();

    app.post("/workspaces")
        .acting_as(&user)
        .form([("name", "Orquestra")])
        .await
        .assert_redirect();

    let workspace = Workspace::query()
        .filter(Workspace::name.eq("Orquestra"))
        .first_or_fail()
        .await?;
    events.assert_dispatched_times::<MembershipChanged>(1);
    events.assert_dispatched_where::<MembershipChanged>(|event| {
        event.workspace_id == workspace.id && event.user_id == user.id
    });

    Ok(())
}

#[laravel::test]
async fn a_workspace_name_needs_1_to_80_characters(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for name in ["   ".to_owned(), "a".repeat(81)] {
        app.post("/workspaces")
            .acting_as(&user)
            .form([("name", name.as_str())])
            .await
            .assert_invalid(&["name"]);
    }
    app.assert_database_count("workspaces", 0).await;

    Ok(())
}

#[laravel::test]
async fn guests_cannot_open_the_create_workspace_page(app: Application) {
    app.get("/workspaces/create").await.assert_redirect_to("/login");
}

#[laravel::test]
async fn home_opens_the_last_workspace_then_the_first_active_one_then_create(app: Application) -> laravel::Result<()> {
    let mut user = User::factory().create().await?;
    app.get("/")
        .acting_as(&user)
        .await
        .assert_redirect_to("/workspaces/create");

    let first = workspace_for(&user, "Primeiro").await?;
    let second = workspace_for(&user, "Segundo").await?;
    app.get("/")
        .acting_as(&user)
        .await
        .assert_redirect_to(workspace_url(&first));

    update!(user {
        last_workspace_id: second.id
    })
    .await?;
    app.get("/")
        .acting_as(&user)
        .await
        .assert_redirect_to(workspace_url(&second));

    let mut member = member_of(&user, &second).await?;
    update!(member {
        removed_at: laravel::now()
    })
    .await?;
    app.get("/")
        .acting_as(&user)
        .await
        .assert_redirect_to(workspace_url(&first));

    Ok(())
}

#[laravel::test]
async fn opening_a_channel_records_the_last_workspace_and_channel(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let workspace = workspace_for(&user, "Orquestra").await?;

    app.get(channel_url(&workspace, general_id(&workspace)))
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("channels/Show")
        .equals("shell.workspace.name", "Orquestra")
        .has_count("shell.channels", 1)
        .equals("conversation.channel.is_participant", true)
        .has_count("conversation.messages", 0);

    let user = User::find_or_fail(user.id).await?;
    assert_eq!(user.last_workspace_id, Some(workspace.id));
    let member = member_of(&user, &workspace).await?;
    assert_eq!(member.last_channel_id, Some(general_id(&workspace)));

    Ok(())
}

#[laravel::test]
async fn a_workspace_opens_the_members_last_channel_or_general(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let workspace = workspace_for(&user, "Orquestra").await?;

    app.get(workspace_url(&workspace))
        .acting_as(&user)
        .await
        .assert_redirect_to(channel_url(&workspace, general_id(&workspace)));

    let mut member = member_of(&user, &workspace).await?;
    let channel = Channel::factory().for_(Channel::workspace, &workspace).create().await?;
    db::transaction(async |tx| join_channel(tx, &member, &channel).await).await?;
    update!(member {
        last_channel_id: channel.id
    })
    .await?;

    app.get(workspace_url(&workspace))
        .acting_as(&user)
        .await
        .assert_redirect_to(channel_url(&workspace, channel.id));

    Ok(())
}

#[laravel::test]
async fn a_member_without_channels_sees_the_empty_workspace(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let workspace = workspace_for(&owner, "Orquestra").await?;
    let member = Member::factory().for_(Member::workspace, &workspace).create().await?;
    let user = User::find_or_fail(member.user_id).await?;

    app.get(workspace_url(&workspace))
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("workspaces/Show")
        .has_count("shell.channels", 0);

    Ok(())
}

#[laravel::test]
async fn users_without_an_active_member_get_404(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let workspace = workspace_for(&owner, "Orquestra").await?;
    let stranger = User::factory().create().await?;
    let removed = Member::factory()
        .removed()
        .for_(Member::workspace, &workspace)
        .create()
        .await?;
    let removed = User::find_or_fail(removed.user_id).await?;
    app.get(workspace_url(&workspace))
        .acting_as(&owner)
        .await
        .assert_redirect();

    for user in [&stranger, &removed] {
        app.get(workspace_url(&workspace))
            .acting_as(user)
            .await
            .assert_not_found();
        app.get(channel_url(&workspace, general_id(&workspace)))
            .acting_as(user)
            .await
            .assert_not_found();
    }

    Ok(())
}

#[laravel::test]
async fn a_channel_of_another_workspace_responds_404(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let workspace = workspace_for(&user, "Orquestra").await?;
    let elsewhere = workspace_for(&user, "Outro").await?;
    app.get(channel_url(&elsewhere, general_id(&elsewhere)))
        .acting_as(&user)
        .await
        .assert_successful();

    app.get(channel_url(&workspace, general_id(&elsewhere)))
        .acting_as(&user)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn a_private_channel_responds_404_to_non_participants_even_owners_and_admins(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let workspace = workspace_for(&owner, "Orquestra").await?;
    let admin = Member::factory()
        .admin()
        .for_(Member::workspace, &workspace)
        .create()
        .await?;
    let participant = Member::factory().for_(Member::workspace, &workspace).create().await?;
    let private = Channel::factory()
        .private()
        .for_(Channel::workspace, &workspace)
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, &participant, &private).await).await?;

    for user in [owner, User::find_or_fail(admin.user_id).await?] {
        app.get(channel_url(&workspace, private.id))
            .acting_as(&user)
            .await
            .assert_not_found();
    }
    app.get(channel_url(&workspace, private.id))
        .acting_as(&User::find_or_fail(participant.user_id).await?)
        .await
        .assert_successful();

    Ok(())
}

#[laravel::test(app = app::testing::without_workspace)]
async fn workspace_routes_are_hidden_with_the_workspace_flag_off(app: Application) {
    app.get("/workspaces/create").await.assert_not_found();
    app.post("/workspaces").await.assert_not_found();
    app.get("/workspaces/1").await.assert_not_found();
    app.get("/workspaces/1/channels/1").await.assert_not_found();
}

#[laravel::test]
async fn a_new_workspace_has_a_maestro_without_a_device_in_general(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let workspace = workspace_for(&user, "Orquestra").await?;

    let maestro = app::actions::maestro::of_workspace(workspace.id).await?;
    assert_eq!((maestro.name.as_str(), maestro.is_bound()), ("maestro", false));
    let inside: Vec<i64> = app::models::AgentChannelParticipant::query()
        .filter(app::models::AgentChannelParticipant::agent_id.eq(maestro.id))
        .get()
        .await?
        .into_iter()
        .map(|row| row.channel_id)
        .collect();
    assert_eq!(inside, [general_id(&workspace)]);
    let events = app::models::AuditEvent::query()
        .filter(
            app::models::AuditEvent::subject_type.eq(app::models::AuditSubject::Agent)
                & app::models::AuditEvent::subject_id.eq(maestro.id),
        )
        .get()
        .await?;
    assert_eq!(events.len(), 1);
    assert_eq!(
        (events[0].action, events[0].user_id, events[0].user_name.as_str()),
        (app::models::AuditAction::Created, Some(user.id), user.name.as_str())
    );

    Ok(())
}
