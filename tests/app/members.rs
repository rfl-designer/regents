use app::actions::channels::join_channel;
use app::actions::members::remove_member;
use app::actions::messages::{PublishTarget, publish_message};
use app::actions::workspaces::create_workspace;
use app::events::MembershipChanged;
use app::models::{Channel, ChannelParticipant, Member, MemberRole, ReadMarker, User, Workspace};
use app::services::workspace_stream::{StreamConnection, StreamEnvelope, WorkspaceStream};
use laravel::db;
use laravel::event;
use laravel::task;
use laravel::testing::prelude::*;

const LAST_OWNER: &str = "O Workspace precisa de pelo menos um Owner.";

struct Setup {
    owner: User,
    owner_member: Member,
    workspace: Workspace,
    general: Channel,
}

async fn setup() -> laravel::Result<Setup> {
    let owner = User::factory().create().await?;
    let workspace = db::transaction(async |tx| create_workspace(tx, &owner, "Orquestra").await).await?;
    let owner_member = Member::query()
        .filter(Member::workspace_id.eq(workspace.id) & Member::user_id.eq(owner.id))
        .first_or_fail()
        .await?;
    let general = Channel::find_or_fail(workspace.default_channel_id.expect("a default channel")).await?;

    Ok(Setup {
        owner,
        owner_member,
        workspace,
        general,
    })
}

/// A new active `Member` of the `Workspace` with `role`, in the default `Channel`.
async fn member_in(workspace: &Workspace, role: MemberRole, name: &'static str) -> laravel::Result<(User, Member)> {
    let user = User::factory().state(move |user, _| user.name(name)).create().await?;
    let member = Member::factory()
        .for_(Member::workspace, workspace)
        .for_(Member::user, &user)
        .state(move |member, _| member.role(role))
        .create()
        .await?;
    let general = Channel::find_or_fail(workspace.default_channel_id.expect("a default channel")).await?;
    db::transaction(async |tx| join_channel(tx, &member, &general).await).await?;

    Ok((user, member))
}

fn members_url(workspace: &Workspace) -> String {
    format!("/workspaces/{}/members", workspace.id)
}

fn member_url(workspace: &Workspace, member: &Member) -> String {
    format!("{}/{}", members_url(workspace), member.id)
}

async fn role_of(member: &Member) -> laravel::Result<MemberRole> {
    Ok(Member::find_or_fail(member.id).await?.role)
}

async fn is_active(member: &Member) -> laravel::Result<bool> {
    Ok(Member::find_or_fail(member.id).await?.removed_at.is_none())
}

fn dispatched_for(workspace: &Workspace, user: &User) -> impl Fn(&MembershipChanged) -> bool {
    let (workspace_id, user_id) = (workspace.id, user.id);
    move |event| event.workspace_id == workspace_id && event.user_id == user_id
}

#[laravel::test]
async fn only_the_owner_changes_roles_and_an_owner_steps_down_when_another_owner_exists(
    app: Application,
) -> laravel::Result<()> {
    let Setup {
        owner,
        owner_member,
        workspace,
        ..
    } = setup().await?;
    let (admin, _) = member_in(&workspace, MemberRole::Admin, "Bia").await?;
    let (plain, plain_member) = member_in(&workspace, MemberRole::Member, "Caio").await?;
    let (_, second_owner) = member_in(&workspace, MemberRole::Owner, "Duda").await?;

    for user in [&admin, &plain] {
        app.put(member_url(&workspace, &plain_member))
            .acting_as(user)
            .json(json!({ "role": "admin" }))
            .await
            .assert_forbidden();
    }
    assert_eq!(role_of(&plain_member).await?, MemberRole::Member);

    app.put(member_url(&workspace, &owner_member))
        .acting_as(&owner)
        .json(json!({ "role": "admin" }))
        .await
        .assert_redirect_to(members_url(&workspace));
    assert_eq!(role_of(&owner_member).await?, MemberRole::Admin);
    assert_eq!(role_of(&second_owner).await?, MemberRole::Owner);

    Ok(())
}

#[laravel::test]
async fn the_last_owner_cannot_step_down_be_removed_or_leave(app: Application) -> laravel::Result<()> {
    let Setup {
        owner,
        owner_member,
        workspace,
        ..
    } = setup().await?;
    member_in(&workspace, MemberRole::Admin, "Bia").await?;
    let events = event::fake();

    app.put(member_url(&workspace, &owner_member))
        .acting_as(&owner)
        .json(json!({ "role": "member" }))
        .await
        .assert_invalid_messages(&[("form", LAST_OWNER)]);
    app.delete(member_url(&workspace, &owner_member))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_invalid_messages(&[("form", LAST_OWNER)]);

    assert_eq!(role_of(&owner_member).await?, MemberRole::Owner);
    assert!(is_active(&owner_member).await?);
    events.assert_nothing_dispatched();

    Ok(())
}

#[laravel::test]
async fn an_admin_removes_a_plain_member_but_not_another_admin(app: Application) -> laravel::Result<()> {
    let Setup { workspace, .. } = setup().await?;
    let (admin, _) = member_in(&workspace, MemberRole::Admin, "Bia").await?;
    let (_, other_admin) = member_in(&workspace, MemberRole::Admin, "Caio").await?;
    let (_, plain) = member_in(&workspace, MemberRole::Member, "Duda").await?;

    app.delete(member_url(&workspace, &plain))
        .acting_as(&admin)
        .await
        .assert_redirect_to(members_url(&workspace));
    assert!(!is_active(&plain).await?);

    app.delete(member_url(&workspace, &other_admin))
        .acting_as(&admin)
        .await
        .assert_forbidden();
    assert!(is_active(&other_admin).await?);

    // An already removed target, or one of another `Workspace`, isn't there to remove.
    let stranger = Member::factory().create().await?;
    for target in [&plain, &stranger] {
        app.delete(member_url(&workspace, target))
            .acting_as(&admin)
            .await
            .assert_not_found();
    }

    Ok(())
}

#[laravel::test]
async fn a_member_who_leaves_goes_home_and_then_gets_404_while_their_messages_keep_the_author_name(
    app: Application,
) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        general,
        ..
    } = setup().await?;
    let (leaver, leaver_member) = member_in(&workspace, MemberRole::Member, "Bia").await?;
    publish_message(
        &leaver_member,
        PublishTarget::Conversation(&general),
        "Até mais",
        laravel::str::uuid(),
    )
    .await?;

    app.delete(member_url(&workspace, &leaver_member))
        .acting_as(&leaver)
        .await
        .assert_redirect_to("/");

    app.get(format!("/workspaces/{}", workspace.id))
        .acting_as(&leaver)
        .await
        .assert_not_found();
    app.get(format!("/workspaces/{}/channels/{}", workspace.id, general.id))
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("conversation.messages.0.author.name", "Bia");

    Ok(())
}

#[laravel::test]
async fn removing_deletes_participations_and_read_markers_and_dispatches_membership_changed(
    app: Application,
) -> laravel::Result<()> {
    let Setup { owner, workspace, .. } = setup().await?;
    let (target, target_member) = member_in(&workspace, MemberRole::Member, "Bia").await?;
    let events = event::fake();

    app.delete(member_url(&workspace, &target_member))
        .acting_as(&owner)
        .await
        .assert_redirect_to(members_url(&workspace));

    let participations = ChannelParticipant::query()
        .filter(ChannelParticipant::member_id.eq(target_member.id))
        .count()
        .await?;
    let markers = ReadMarker::query()
        .filter(ReadMarker::member_id.eq(target_member.id))
        .count()
        .await?;
    assert_eq!((participations, markers), (0, 0));
    events.assert_dispatched_times::<MembershipChanged>(1);
    events.assert_dispatched_where::<MembershipChanged>(dispatched_for(&workspace, &target));

    Ok(())
}

#[laravel::test]
async fn changing_a_role_dispatches_membership_changed_for_the_target(app: Application) -> laravel::Result<()> {
    let Setup { owner, workspace, .. } = setup().await?;
    let (target, target_member) = member_in(&workspace, MemberRole::Member, "Bia").await?;
    let events = event::fake();

    app.put(member_url(&workspace, &target_member))
        .acting_as(&owner)
        .json(json!({ "role": "admin" }))
        .await
        .assert_redirect_to(members_url(&workspace));

    assert_eq!(role_of(&target_member).await?, MemberRole::Admin);
    events.assert_dispatched_times::<MembershipChanged>(1);
    events.assert_dispatched_where::<MembershipChanged>(dispatched_for(&workspace, &target));

    Ok(())
}

#[laravel::test]
async fn any_active_member_lists_the_active_members(app: Application) -> laravel::Result<()> {
    let Setup {
        owner_member,
        workspace,
        ..
    } = setup().await?;
    let (plain, plain_member) = member_in(&workspace, MemberRole::Member, "Bia").await?;
    let removed = Member::factory()
        .removed()
        .for_(Member::workspace, &workspace)
        .create()
        .await?;

    app.get(members_url(&workspace))
        .acting_as(&plain)
        .await
        .assert_inertia()
        .component("members/Index")
        .satisfies::<Vec<serde_json::Value>>("members", |members| {
            let mut ids: Vec<_> = members.iter().filter_map(|member| member["id"].as_i64()).collect();
            ids.sort();
            ids == [owner_member.id, plain_member.id] && !ids.contains(&removed.id)
        });

    Ok(())
}

async fn next(connection: &mut StreamConnection) -> Option<StreamEnvelope> {
    task::timeout(2.seconds(), connection.receiver.recv())
        .await
        .expect("the stream should deliver within 2 s")
}

#[laravel::test]
async fn a_removed_members_stream_gets_membership_changed_ends_and_then_responds_404(
    app: Application,
) -> laravel::Result<()> {
    let Setup { workspace, owner, .. } = setup().await?;
    let (target, target_member) = member_in(&workspace, MemberRole::Member, "Bia").await?;
    let stream = app.resolve::<WorkspaceStream>().await;
    let mut connection = stream.connect(workspace.id, target.id, vec![]);

    remove_member(&owner, &target_member).await?;

    assert_eq!(
        next(&mut connection).await.map(|envelope| envelope.kind).as_deref(),
        Some("membership.changed")
    );
    assert!(next(&mut connection).await.is_none());
    app.get(format!("/workspaces/{}/stream", workspace.id))
        .acting_as(&target)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test(app = app::testing::without_workspace)]
async fn member_routes_are_hidden_with_the_workspace_flag_off(app: Application) {
    let url = "/workspaces/1/members";

    app.get(url).await.assert_not_found();
    app.put(format!("{url}/1"))
        .form([("role", "admin")])
        .await
        .assert_not_found();
    app.delete(format!("{url}/1")).await.assert_not_found();
}
