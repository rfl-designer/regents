use crate::support;

use app::actions::device_channel::Presence;
use app::actions::device_grants::{GrantError, create_grant, revoke_grant};
use app::actions::devices::revoke_device;
use app::actions::members::remove_member;
use app::actions::workspaces::create_workspace;
use app::events::DeviceUpdated;
use app::models::{
    AuditEvent, AuditSubject, AutonomyLevel, Device, DeviceGrant, Member, MemberRole, RunStatus, User, Workspace,
};
use app::support::paths::{contains, normalize_absolute, overlaps};
use laravel::db;
use laravel::event;
use laravel::model::update;
use laravel::testing::prelude::*;
use regents_protocol::channel::ServerMessage;
use support::fake_daemon::FakeDaemon;
use support::world::{runs_of, world};

struct Setup {
    owner: User,
    owner_member: Member,
    workspace: Workspace,
}

async fn setup() -> laravel::Result<Setup> {
    let owner = User::factory().create().await?;
    let workspace = db::transaction(async |tx| create_workspace(tx, &owner, "Orquestra").await).await?;
    let owner_member = member_row(&workspace, &owner).await?;

    Ok(Setup {
        owner,
        owner_member,
        workspace,
    })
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

async fn device_of(user: &User, roots: &[&str]) -> laravel::Result<Device> {
    Device::factory()
        .for_(Device::user, user)
        .online()
        .with_roots(roots)
        .create()
        .await
}

async fn grant_in(device: &Device, workspace: &Workspace, folders: &[&str]) -> laravel::Result<DeviceGrant> {
    DeviceGrant::factory()
        .for_(DeviceGrant::device, device)
        .for_(DeviceGrant::workspace, workspace)
        .with_folders(folders)
        .create()
        .await
}

fn grants_url(workspace: &Workspace, device: &Device) -> String {
    format!("/workspaces/{}/devices/{}/grants", workspace.id, device.id)
}

fn grant_url(workspace: &Workspace, device: &Device, grant: &DeviceGrant) -> String {
    format!("{}/{}", grants_url(workspace, device), grant.id)
}

fn devices_url(workspace: &Workspace) -> String {
    format!("/workspaces/{}/devices", workspace.id)
}

fn folders(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|path| (*path).to_owned()).collect()
}

async fn is_revoked(grant: &DeviceGrant) -> laravel::Result<bool> {
    Ok(DeviceGrant::find_or_fail(grant.id).await?.revoked_at.is_some())
}

async fn grants_of(device: &Device) -> laravel::Result<Vec<DeviceGrant>> {
    DeviceGrant::query()
        .filter(DeviceGrant::device_id.eq(device.id))
        .order_by(DeviceGrant::id)
        .get()
        .await
}

fn refusal(result: Result<DeviceGrant, GrantError>) -> String {
    result.expect_err("the grant should be refused").to_string()
}

#[test]
fn normalizing_trims_the_ends_and_refuses_anything_but_a_clean_absolute_path() {
    assert_eq!(normalize_absolute("  /a/b  "), Some("/a/b".to_owned()));
    assert_eq!(normalize_absolute("/"), Some("/".to_owned()));
    assert_eq!(normalize_absolute("/a/b.c/.d"), Some("/a/b.c/.d".to_owned()));

    for refused in [
        "", "   ", "a/b", "./a", "/a/./b", "/a/../b", "/..", "/a//b", "//a", "/a/b/", "/a/.", "//", "/a\nb", "/a\0b",
        "/a\tb",
    ] {
        assert_eq!(normalize_absolute(refused), None, "{refused:?} should be refused");
    }
}

#[test]
fn containing_and_overlapping_compare_whole_components() {
    assert!(contains("/a/b", "/a/b"));
    assert!(contains("/a/b", "/a/b/c"));
    assert!(contains("/a/b", "/a/b/c/d"));
    assert!(!contains("/a/b", "/a/bc"));
    assert!(!contains("/a/b", "/a"));
    assert!(!contains("/a/b/c", "/a/b"));
    assert!(contains("/", "/a/b"));
    assert!(contains("/", "/"));
    assert!(!contains("/a", "/"));

    assert!(overlaps("/a/b", "/a/b/c"));
    assert!(overlaps("/a/b/c", "/a/b"));
    assert!(overlaps("/a/b", "/a/b"));
    assert!(!overlaps("/a/b", "/a/bc"));
    assert!(!overlaps("/a/b", "/c"));
}

#[laravel::test]
async fn a_folder_that_only_shares_a_text_prefix_with_the_root_is_refused_and_a_descendant_is_kept(
    _app: Application,
) -> laravel::Result<()> {
    let Setup {
        owner, owner_member, ..
    } = setup().await?;
    let device = device_of(&owner, &["/a/b"]).await?;

    assert_eq!(
        refusal(
            create_grant(
                &owner,
                &owner_member,
                &device,
                &folders(&["/a/bc"]),
                AutonomyLevel::EditsAllowed,
                true,
                None
            )
            .await
        ),
        "/a/bc está fora dos DeviceRoots do Device."
    );
    assert!(grants_of(&device).await?.is_empty());

    let grant = create_grant(
        &owner,
        &owner_member,
        &device,
        &folders(&["/a/b/c", "  /a/b  "]),
        AutonomyLevel::EditsAllowed,
        true,
        None,
    )
    .await?;

    let stored = DeviceGrant::find_or_fail(grant.id).await?;
    assert_eq!(
        (
            stored.device_id,
            stored.workspace_id,
            stored.folders.0,
            stored.revoked_at
        ),
        (device.id, owner_member.workspace_id, folders(&["/a/b/c", "/a/b"]), None)
    );

    Ok(())
}

#[laravel::test]
async fn dotted_repeated_and_too_many_folders_are_refused_and_a_device_without_roots_gets_the_command(
    _app: Application,
) -> laravel::Result<()> {
    let Setup {
        owner, owner_member, ..
    } = setup().await?;
    let device = device_of(&owner, &["/a/b"]).await?;
    let many: Vec<String> = (0..21).map(|index| format!("/a/b/{index}")).collect();
    let twenty: Vec<String> = (0..20).map(|index| format!("/a/b/{index}")).collect();

    assert_eq!(
        refusal(
            create_grant(
                &owner,
                &owner_member,
                &device,
                &folders(&["/a/b/../c"]),
                AutonomyLevel::EditsAllowed,
                true,
                None
            )
            .await
        ),
        "Caminho inválido: /a/b/../c"
    );
    assert_eq!(
        refusal(
            create_grant(
                &owner,
                &owner_member,
                &device,
                &folders(&["relativa"]),
                AutonomyLevel::EditsAllowed,
                true,
                None
            )
            .await
        ),
        "Caminho inválido: relativa"
    );
    assert_eq!(
        refusal(
            create_grant(
                &owner,
                &owner_member,
                &device,
                &folders(&["/a/b/c", " /a/b/c"]),
                AutonomyLevel::EditsAllowed,
                true,
                None
            )
            .await
        ),
        "/a/b/c está repetida."
    );
    assert_eq!(
        refusal(
            create_grant(
                &owner,
                &owner_member,
                &device,
                &many,
                AutonomyLevel::EditsAllowed,
                true,
                None
            )
            .await
        ),
        "Use de 1 a 20 pastas."
    );
    assert_eq!(
        refusal(
            create_grant(
                &owner,
                &owner_member,
                &device,
                &[],
                AutonomyLevel::EditsAllowed,
                true,
                None
            )
            .await
        ),
        "Use de 1 a 20 pastas."
    );
    assert!(grants_of(&device).await?.is_empty());
    create_grant(
        &owner,
        &owner_member,
        &device,
        &twenty,
        AutonomyLevel::EditsAllowed,
        true,
        None,
    )
    .await?;

    let bare = device_of(&owner, &[]).await?;
    assert_eq!(
        refusal(
            create_grant(
                &owner,
                &owner_member,
                &bare,
                &folders(&["/a"]),
                AutonomyLevel::EditsAllowed,
                true,
                None
            )
            .await
        ),
        "Defina um DeviceRoot na máquina com regents-device roots add <pasta>."
    );
    assert!(grants_of(&bare).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_revoked_device_gets_no_new_grant(_app: Application) -> laravel::Result<()> {
    let Setup {
        owner, owner_member, ..
    } = setup().await?;
    let device = device_of(&owner, &["/a"]).await?;
    revoke_device(&device).await?;

    assert_eq!(
        refusal(
            create_grant(
                &owner,
                &owner_member,
                &device,
                &folders(&["/a"]),
                AutonomyLevel::EditsAllowed,
                true,
                None
            )
            .await
        ),
        "Este Device foi revogado."
    );
    assert!(grants_of(&device).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_plain_member_creates_a_grant_for_their_own_device_and_lands_on_the_devices_page(
    app: Application,
) -> laravel::Result<()> {
    let Setup { workspace, .. } = setup().await?;
    let (user, _) = member_in(&workspace, MemberRole::Member).await?;
    let device = device_of(&user, &["/Users/bia/projetos"]).await?;

    app.post(grants_url(&workspace, &device))
        .from(&devices_url(&workspace))
        .acting_as(&user)
        .json(json!({ "folders": ["/Users/bia/projetos/api"] }))
        .await
        .assert_redirect_to(devices_url(&workspace));

    let grants = grants_of(&device).await?;
    assert_eq!(grants.len(), 1);
    assert_eq!(
        (grants[0].workspace_id, grants[0].folders.0.clone()),
        (workspace.id, folders(&["/Users/bia/projetos/api"]))
    );

    Ok(())
}

#[laravel::test]
async fn a_refused_folder_list_is_a_validation_error_on_the_folders_field_and_stores_nothing(
    app: Application,
) -> laravel::Result<()> {
    let Setup { owner, workspace, .. } = setup().await?;
    let device = device_of(&owner, &["/a/b"]).await?;
    let bare = device_of(&owner, &[]).await?;
    let post = |device: &Device, body: serde_json::Value| {
        app.post(grants_url(&workspace, device)).acting_as(&owner).json(body)
    };

    post(&device, json!({ "folders": ["/a/bc"] }))
        .await
        .assert_invalid_messages(&[("folders", "/a/bc está fora dos DeviceRoots do Device.")]);
    post(&device, json!({ "folders": ["/a/b/.."] }))
        .await
        .assert_invalid_messages(&[("folders", "Caminho inválido: /a/b/..")]);
    post(&device, json!({ "folders": ["/a/b", "/a/b"] }))
        .await
        .assert_invalid_messages(&[("folders", "/a/b está repetida.")]);
    post(&device, json!({ "folders": [] }))
        .await
        .assert_invalid_messages(&[("folders", "Use de 1 a 20 pastas.")]);
    post(&bare, json!({ "folders": ["/a"] }))
        .await
        .assert_invalid_messages(&[(
            "folders",
            "Defina um DeviceRoot na máquina com regents-device roots add <pasta>.",
        )]);
    assert!(grants_of(&device).await?.is_empty() && grants_of(&bare).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn creating_for_a_revoked_device_shows_the_revocation_on_the_folders_field(
    app: Application,
) -> laravel::Result<()> {
    let Setup { owner, workspace, .. } = setup().await?;
    let device = device_of(&owner, &["/a"]).await?;
    revoke_device(&device).await?;

    app.post(grants_url(&workspace, &device))
        .acting_as(&owner)
        .json(json!({ "folders": ["/a"] }))
        .await
        .assert_invalid_messages(&[("folders", "Este Device foi revogado.")]);
    assert!(grants_of(&device).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_stranger_to_the_workspace_or_to_the_device_gets_404_and_nothing_is_stored(
    app: Application,
) -> laravel::Result<()> {
    let Setup { owner, workspace, .. } = setup().await?;
    let device = device_of(&owner, &["/a"]).await?;
    let outsider = User::factory().create().await?;
    let outsider_device = device_of(&outsider, &["/a"]).await?;
    let (removed_user, _) = member_in(&workspace, MemberRole::Member).await?;
    Member::query()
        .filter(Member::user_id.eq(removed_user.id))
        .update()
        .removed_at(laravel::now())
        .await?;
    let removed_device = device_of(&removed_user, &["/a"]).await?;
    let (neighbour, _) = member_in(&workspace, MemberRole::Admin).await?;
    let body = json!({ "folders": ["/a"] });

    app.post(grants_url(&workspace, &outsider_device))
        .acting_as(&outsider)
        .json(&body)
        .await
        .assert_status(404);
    app.post(grants_url(&workspace, &removed_device))
        .acting_as(&removed_user)
        .json(&body)
        .await
        .assert_status(404);
    app.post(grants_url(&workspace, &device))
        .acting_as(&neighbour)
        .json(&body)
        .await
        .assert_status(404);
    app.post(grants_url(&workspace, &device))
        .acting_as(&outsider)
        .json(&body)
        .await
        .assert_status(404);

    for device in [&device, &outsider_device, &removed_device] {
        assert!(grants_of(device).await?.is_empty());
    }

    Ok(())
}

#[laravel::test]
async fn revoking_stamps_revoked_at_is_repeatable_and_a_foreign_grant_is_404(app: Application) -> laravel::Result<()> {
    let Setup { owner, workspace, .. } = setup().await?;
    let other_workspace = db::transaction(async |tx| create_workspace(tx, &owner, "Outra").await).await?;
    let device = device_of(&owner, &["/a"]).await?;
    let other_device = device_of(&owner, &["/a"]).await?;
    let grant = grant_in(&device, &workspace, &["/a"]).await?;
    let in_other_workspace = grant_in(&device, &other_workspace, &["/a"]).await?;
    let of_other_device = grant_in(&other_device, &workspace, &["/a"]).await?;

    app.delete(grant_url(&workspace, &device, &in_other_workspace))
        .acting_as(&owner)
        .await
        .assert_status(404);
    app.delete(grant_url(&workspace, &device, &of_other_device))
        .acting_as(&owner)
        .await
        .assert_status(404);
    assert!(!is_revoked(&in_other_workspace).await? && !is_revoked(&of_other_device).await?);

    app.delete(grant_url(&workspace, &device, &grant))
        .acting_as(&owner)
        .await
        .assert_redirect_to(devices_url(&workspace));
    let revoked_at = DeviceGrant::find_or_fail(grant.id).await?.revoked_at;
    assert!(revoked_at.is_some());

    app.delete(grant_url(&workspace, &device, &grant))
        .acting_as(&owner)
        .await
        .assert_redirect_to(devices_url(&workspace));
    assert_eq!(DeviceGrant::find_or_fail(grant.id).await?.revoked_at, revoked_at);
    assert!(!is_revoked(&in_other_workspace).await?);

    Ok(())
}

#[laravel::test]
async fn only_the_devices_owner_revokes_its_grant(app: Application) -> laravel::Result<()> {
    let Setup { owner, workspace, .. } = setup().await?;
    let (neighbour, _) = member_in(&workspace, MemberRole::Admin).await?;
    let device = device_of(&owner, &["/a"]).await?;
    let grant = grant_in(&device, &workspace, &["/a"]).await?;

    app.delete(grant_url(&workspace, &device, &grant))
        .acting_as(&neighbour)
        .await
        .assert_status(404);
    revoke_grant(&owner, &grant).await?;
    revoke_grant(&owner, &grant).await?;

    assert!(is_revoked(&grant).await?);

    Ok(())
}

#[laravel::test]
async fn revoking_the_device_revokes_its_grants_in_every_workspace(_app: Application) -> laravel::Result<()> {
    let _events = event::fake();
    let Setup { owner, workspace, .. } = setup().await?;
    let second = db::transaction(async |tx| create_workspace(tx, &owner, "Segunda").await).await?;
    let device = device_of(&owner, &["/a"]).await?;
    let untouched = device_of(&owner, &["/a"]).await?;
    let first_grant = grant_in(&device, &workspace, &["/a"]).await?;
    let second_grant = grant_in(&device, &second, &["/a"]).await?;
    let other_grant = grant_in(&untouched, &workspace, &["/a"]).await?;

    revoke_device(&device).await?;
    revoke_device(&device).await?;

    assert!(is_revoked(&first_grant).await? && is_revoked(&second_grant).await?);
    assert!(!is_revoked(&other_grant).await?);

    Ok(())
}

#[laravel::test]
async fn removing_the_owner_revokes_their_grants_there_and_leaves_other_workspaces_and_users_alone(
    _app: Application,
) -> laravel::Result<()> {
    let _events = event::fake();
    let Setup {
        owner: admin_user,
        workspace,
        ..
    } = setup().await?;
    let (user, target) = member_in(&workspace, MemberRole::Member).await?;
    let (bystander, _) = member_in(&workspace, MemberRole::Member).await?;
    let elsewhere = db::transaction(async |tx| create_workspace(tx, &admin_user, "Outra").await).await?;
    Member::factory()
        .for_(Member::workspace, &elsewhere)
        .for_(Member::user, &user)
        .create()
        .await?;
    let device = device_of(&user, &["/a"]).await?;
    let second_device = device_of(&user, &["/b"]).await?;
    let bystander_device = device_of(&bystander, &["/a"]).await?;
    let here = grant_in(&device, &workspace, &["/a"]).await?;
    let also_here = grant_in(&second_device, &workspace, &["/b"]).await?;
    let there = grant_in(&device, &elsewhere, &["/a"]).await?;
    let theirs = grant_in(&bystander_device, &workspace, &["/a"]).await?;

    remove_member(&user, &target).await?;

    assert!(is_revoked(&here).await? && is_revoked(&also_here).await?);
    assert!(!is_revoked(&there).await? && !is_revoked(&theirs).await?);

    Ok(())
}

#[laravel::test]
async fn a_member_who_leaves_by_themselves_revokes_their_grants_in_that_workspace(
    app: Application,
) -> laravel::Result<()> {
    let Setup { workspace, .. } = setup().await?;
    let (user, target) = member_in(&workspace, MemberRole::Member).await?;
    let device = device_of(&user, &["/a"]).await?;
    let grant = grant_in(&device, &workspace, &["/a"]).await?;

    app.delete(format!("/workspaces/{}/members/{}", workspace.id, target.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/");

    assert!(is_revoked(&grant).await?);

    Ok(())
}

#[laravel::test]
async fn a_refused_removal_of_the_last_owner_keeps_their_grants(_app: Application) -> laravel::Result<()> {
    let Setup {
        owner,
        owner_member,
        workspace,
    } = setup().await?;
    let device = device_of(&owner, &["/a"]).await?;
    let grant = grant_in(&device, &workspace, &["/a"]).await?;

    assert!(remove_member(&owner, &owner_member).await.is_err());

    assert!(!is_revoked(&grant).await?);

    Ok(())
}

type Recipients = Vec<(i64, Vec<i64>)>;

fn sorted(mut recipients: Recipients) -> Recipients {
    for (_, user_ids) in &mut recipients {
        user_ids.sort_unstable();
    }
    recipients.sort_unstable();

    recipients
}

#[laravel::test]
async fn revoking_the_device_tells_the_active_members_of_the_workspaces_that_had_a_grant(
    _app: Application,
) -> laravel::Result<()> {
    let events = event::fake();
    let Setup {
        owner,
        workspace: first,
        ..
    } = setup().await?;
    let (bia, _) = member_in(&first, MemberRole::Member).await?;
    let (gone, _) = member_in(&first, MemberRole::Member).await?;
    Member::query()
        .filter(Member::user_id.eq(gone.id))
        .update()
        .removed_at(laravel::now())
        .await?;
    let second = db::transaction(async |tx| create_workspace(tx, &owner, "Segunda").await).await?;
    let (carol, _) = member_in(&second, MemberRole::Admin).await?;
    let without_grant = db::transaction(async |tx| create_workspace(tx, &owner, "Sem grant").await).await?;
    member_in(&without_grant, MemberRole::Member).await?;
    let revoked_before = db::transaction(async |tx| create_workspace(tx, &owner, "Antiga").await).await?;
    member_in(&revoked_before, MemberRole::Member).await?;
    db::transaction(async |tx| create_workspace(tx, &User::factory().create().await?, "Alheia").await).await?;
    let device = device_of(&owner, &["/a"]).await?;
    grant_in(&device, &first, &["/a"]).await?;
    grant_in(&device, &second, &["/a"]).await?;
    let old = grant_in(&device, &revoked_before, &["/a"]).await?;
    revoke_grant(&owner, &old).await?;

    revoke_device(&device).await?;

    events.assert_dispatched_where::<DeviceUpdated>(|event| {
        sorted(event.recipients.clone())
            == sorted(vec![
                (first.id, vec![owner.id, bia.id]),
                (second.id, vec![owner.id, carol.id]),
                (without_grant.id, vec![owner.id]),
                (revoked_before.id, vec![owner.id]),
            ])
    });

    Ok(())
}

#[laravel::test]
async fn the_devices_page_lists_this_workspaces_active_grants_with_no_agents_yet(
    app: Application,
) -> laravel::Result<()> {
    let Setup { owner, workspace, .. } = setup().await?;
    let elsewhere = db::transaction(async |tx| create_workspace(tx, &owner, "Outra").await).await?;
    let device = device_of(&owner, &["/a"]).await?;
    let active = grant_in(&device, &workspace, &["/a/x", "/a/y"]).await?;
    let revoked = grant_in(&device, &workspace, &["/a/z"]).await?;
    revoke_grant(&owner, &revoked).await?;
    grant_in(&device, &elsewhere, &["/a/w"]).await?;

    app.get(devices_url(&workspace))
        .acting_as(&owner)
        .await
        .assert_inertia()
        .component("devices/Index")
        .equals(
            "devices.0.grants",
            json!([{
                "id": active.id,
                "folders": ["/a/x", "/a/y"],
                "autonomy_cap": "edits_allowed",
                "approvals_locked": true,
                "run_cap": null,
                "budget": null,
                "agents": [],
            }]),
        );

    Ok(())
}

#[laravel::test]
async fn creating_without_the_autonomy_fields_stores_edits_allowed_with_the_lock_on(
    app: Application,
) -> laravel::Result<()> {
    let Setup { owner, workspace, .. } = setup().await?;
    let device = device_of(&owner, &["/a"]).await?;

    app.post(grants_url(&workspace, &device))
        .from(&devices_url(&workspace))
        .acting_as(&owner)
        .json(json!({ "folders": ["/a"] }))
        .await
        .assert_redirect_to(devices_url(&workspace));

    let grant = &grants_of(&device).await?[0];
    assert_eq!(grant.autonomy_cap, AutonomyLevel::EditsAllowed);
    assert!(grant.approvals_locked);

    Ok(())
}

#[laravel::test]
async fn creating_with_supervised_and_the_lock_off_stores_both(app: Application) -> laravel::Result<()> {
    let Setup { owner, workspace, .. } = setup().await?;
    let device = device_of(&owner, &["/a"]).await?;

    app.post(grants_url(&workspace, &device))
        .from(&devices_url(&workspace))
        .acting_as(&owner)
        .json(json!({ "folders": ["/a"], "autonomy_cap": "supervised", "approvals_locked": false }))
        .await
        .assert_redirect_to(devices_url(&workspace));

    let grant = &grants_of(&device).await?[0];
    assert_eq!(grant.autonomy_cap, AutonomyLevel::Supervised);
    assert!(!grant.approvals_locked);

    Ok(())
}

#[laravel::test]
async fn updating_changes_the_cap_and_the_lock_and_repeating_keeps_the_state(app: Application) -> laravel::Result<()> {
    let Setup { owner, workspace, .. } = setup().await?;
    let device = device_of(&owner, &["/a"]).await?;
    let grant = grant_in(&device, &workspace, &["/a"]).await?;
    let body = json!({ "autonomy_cap": "autonomous", "approvals_locked": false });

    for _ in 0..2 {
        app.put(grant_url(&workspace, &device, &grant))
            .acting_as(&owner)
            .json(&body)
            .await
            .assert_redirect_to(devices_url(&workspace));

        let stored = DeviceGrant::find_or_fail(grant.id).await?;
        assert_eq!(stored.autonomy_cap, AutonomyLevel::Autonomous);
        assert!(!stored.approvals_locked);
        assert_eq!(stored.folders.0, grant.folders.0);
    }

    Ok(())
}

#[laravel::test]
async fn another_user_gets_404_on_update_and_a_revoked_grant_gets_404(app: Application) -> laravel::Result<()> {
    let Setup { owner, workspace, .. } = setup().await?;
    let (neighbour, _) = member_in(&workspace, MemberRole::Admin).await?;
    let device = device_of(&owner, &["/a"]).await?;
    let grant = grant_in(&device, &workspace, &["/a"]).await?;
    let body = json!({ "autonomy_cap": "supervised", "approvals_locked": false });

    app.put(grant_url(&workspace, &device, &grant))
        .acting_as(&neighbour)
        .json(&body)
        .await
        .assert_status(404);
    let untouched = DeviceGrant::find_or_fail(grant.id).await?;
    assert_eq!(untouched.autonomy_cap, AutonomyLevel::EditsAllowed);
    assert!(untouched.approvals_locked);

    revoke_grant(&owner, &grant).await?;
    app.put(grant_url(&workspace, &device, &grant))
        .acting_as(&owner)
        .json(&body)
        .await
        .assert_status(404);
    assert_eq!(
        DeviceGrant::find_or_fail(grant.id).await?.autonomy_cap,
        AutonomyLevel::EditsAllowed
    );

    Ok(())
}

#[laravel::test]
async fn the_owner_sets_and_clears_the_run_cap(app: Application) -> laravel::Result<()> {
    let Setup { owner, workspace, .. } = setup().await?;
    let device = device_of(&owner, &["/a"]).await?;
    let grant = grant_in(&device, &workspace, &["/a"]).await?;
    let put = |cap: serde_json::Value| {
        app.put(grant_url(&workspace, &device, &grant))
            .acting_as(&owner)
            .json(json!({ "autonomy_cap": "supervised", "approvals_locked": true, "run_cap": cap }))
    };

    put(json!(3)).await.assert_redirect_to(devices_url(&workspace));
    assert_eq!(DeviceGrant::find_or_fail(grant.id).await?.run_cap, Some(3));
    put(json!(null)).await.assert_redirect_to(devices_url(&workspace));
    assert_eq!(DeviceGrant::find_or_fail(grant.id).await?.run_cap, None);

    let events = AuditEvent::query()
        .filter(AuditEvent::subject_type.eq(AuditSubject::DeviceGrant) & AuditEvent::subject_id.eq(grant.id))
        .order_by(AuditEvent::id)
        .get()
        .await?;
    let run_caps: Vec<_> = events
        .iter()
        .map(|event| event.after.as_ref().map(|after| after.0["run_cap"].clone()))
        .collect();
    assert_eq!(run_caps, [Some(json!(3)), Some(json!(null))]);

    Ok(())
}

#[laravel::test]
async fn another_user_cannot_set_the_run_cap(app: Application) -> laravel::Result<()> {
    let Setup { owner, workspace, .. } = setup().await?;
    let (neighbour, _) = member_in(&workspace, MemberRole::Admin).await?;
    let device = device_of(&owner, &["/a"]).await?;
    let grant = grant_in(&device, &workspace, &["/a"]).await?;

    app.put(grant_url(&workspace, &device, &grant))
        .acting_as(&neighbour)
        .json(json!({ "autonomy_cap": "supervised", "approvals_locked": true, "run_cap": 2 }))
        .await
        .assert_status(404);

    assert_eq!(DeviceGrant::find_or_fail(grant.id).await?.run_cap, None);

    Ok(())
}

#[laravel::test]
async fn an_update_without_the_cap_keeps_it(app: Application) -> laravel::Result<()> {
    let Setup { owner, workspace, .. } = setup().await?;
    let device = device_of(&owner, &["/a"]).await?;
    let grant = grant_in(&device, &workspace, &["/a"]).await?;
    let url = grant_url(&workspace, &device, &grant);
    app.put(&url)
        .acting_as(&owner)
        .json(json!({ "autonomy_cap": "supervised", "approvals_locked": true, "run_cap": 5 }))
        .await
        .assert_redirect_to(devices_url(&workspace));

    app.put(&url)
        .acting_as(&owner)
        .json(json!({ "autonomy_cap": "edits_allowed", "approvals_locked": false }))
        .await
        .assert_redirect_to(devices_url(&workspace));

    let grant = DeviceGrant::find_or_fail(grant.id).await?;
    assert_eq!(
        (grant.autonomy_cap, grant.run_cap),
        (AutonomyLevel::EditsAllowed, Some(5))
    );

    Ok(())
}

#[laravel::test]
async fn a_cap_below_one_is_refused(app: Application) -> laravel::Result<()> {
    let Setup { owner, workspace, .. } = setup().await?;
    let device = device_of(&owner, &["/a"]).await?;
    let grant = grant_in(&device, &workspace, &["/a"]).await?;

    for cap in [0, -1] {
        app.put(grant_url(&workspace, &device, &grant))
            .acting_as(&owner)
            .json(json!({ "autonomy_cap": "supervised", "approvals_locked": true, "run_cap": cap }))
            .await
            .assert_invalid_messages(&[("run_cap", "O teto é um número inteiro a partir de 1.")]);
        app.post(grants_url(&workspace, &device))
            .acting_as(&owner)
            .json(json!({ "folders": ["/a"], "run_cap": cap }))
            .await
            .assert_invalid_messages(&[("run_cap", "O teto é um número inteiro a partir de 1.")]);
    }

    assert_eq!(DeviceGrant::find_or_fail(grant.id).await?.run_cap, None);
    assert_eq!(grants_of(&device).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn creating_a_grant_with_a_cap_records_it(app: Application) -> laravel::Result<()> {
    let Setup { owner, workspace, .. } = setup().await?;
    let device = device_of(&owner, &["/a"]).await?;

    app.post(grants_url(&workspace, &device))
        .from(&devices_url(&workspace))
        .acting_as(&owner)
        .json(json!({ "folders": ["/a"], "run_cap": 2 }))
        .await
        .assert_redirect_to(devices_url(&workspace));

    assert_eq!(grants_of(&device).await?[0].run_cap, Some(2));

    Ok(())
}

#[laravel::test]
async fn raising_the_cap_dispatches_the_waiting_run(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let second = world.agent("lider", "/s").await?;
    let mut grant = DeviceGrant::find_or_fail(world.grant.id).await?;
    update!(grant { run_cap: Some(1) }).await?;
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");
    world.say(&app, &world.general, "@revisor um").await.assert_status(201);
    daemon.recv().await.expect("the first run starts");
    world.say(&app, &world.general, "@lider dois").await.assert_status(201);
    assert_eq!(runs_of(&second).await?[0].status, RunStatus::Queued);

    app.put(grant_url(&world.workspace, &world.device, &grant))
        .acting_as(&world.owner)
        .json(json!({ "autonomy_cap": "edits_allowed", "approvals_locked": true, "run_cap": 2 }))
        .await
        .assert_redirect_to(devices_url(&world.workspace));

    assert!(matches!(daemon.recv().await, Some(ServerMessage::RunStart { .. })));
    assert_eq!(runs_of(&second).await?[0].status, RunStatus::Running);

    Ok(())
}
