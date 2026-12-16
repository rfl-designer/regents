use app::actions::channels::join_channel;
use app::actions::invitations::revoke_invitation;
use app::actions::members::remove_member;
use app::actions::totp::{PENDING_SIGNUP, VERIFIED};
use app::actions::workspaces::create_workspace;
use app::events::MembershipChanged;
use app::models::{
    Channel, ChannelParticipant, ChannelVisibility, Invitation, InvitationRole, InvitationStatus, Member, MemberRole,
    User, UserTotp, Workspace,
};
use app::support::totp::{code_at, from_base32, step_of};
use laravel::db;
use laravel::event;
use laravel::hash;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::testing::{TestRequest, TestResponse};
use laravel::time::ToSpan;
use serde_json::Value;

const TOKEN: &str = "z9y8x7w6v5u4t3s2r1q0p9o8n7m6l5k4j3i2h1g0f9e";
const URL: &str = "/invitations/z9y8x7w6v5u4t3s2r1q0p9o8n7m6l5k4j3i2h1g0f9e";
const EMAIL_TAKEN: &str = "Este e-mail já tem conta. Entre para aceitar o convite.";
const ALREADY_MEMBER: &str = "Você já faz parte deste Workspace.";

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

async fn member_in(workspace: &Workspace, role: MemberRole) -> laravel::Result<(User, Member)> {
    let user = User::factory().create().await?;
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

/// A `Pending` `Member` invitation with the URL token `TOKEN`, created by `creator`.
async fn invitation_by(creator: &Member, role: InvitationRole) -> laravel::Result<Invitation> {
    let workspace = Workspace::find_or_fail(creator.workspace_id).await?;
    Invitation::factory()
        .for_(Invitation::workspace, &workspace)
        .for_(Invitation::created_by, creator)
        .state(move |invitation, _| invitation.role(role))
        .token(TOKEN)
        .create()
        .await
}

fn invitations_url(workspace: &Workspace) -> String {
    format!("/workspaces/{}/invitations", workspace.id)
}

fn general_url(setup: &Setup) -> String {
    format!("/workspaces/{}/channels/{}", setup.workspace.id, setup.general.id)
}

fn sign_up(email: &str) -> [(&'static str, &str); 3] {
    [("name", "Bia"), ("email", email), ("password", "uma-senha-longa")]
}

async fn status_of(invitation: &Invitation) -> laravel::Result<InvitationStatus> {
    Ok(Invitation::find_or_fail(invitation.id).await?.status(laravel::now()))
}

async fn member_of(workspace: &Workspace, user: &User) -> laravel::Result<Member> {
    Member::query()
        .filter(Member::workspace_id.eq(workspace.id) & Member::user_id.eq(user.id))
        .first_or_fail()
        .await
}

async fn channels_of(member: &Member) -> laravel::Result<Vec<i64>> {
    let participations = ChannelParticipant::query()
        .filter(ChannelParticipant::member_id.eq(member.id))
        .get()
        .await?;

    Ok(participations
        .iter()
        .map(|participation| participation.channel_id)
        .collect())
}

#[laravel::test]
async fn an_admin_invites_members_only_and_a_plain_member_invites_no_one(app: Application) -> laravel::Result<()> {
    let Setup { owner, workspace, .. } = setup().await?;
    let (admin, _) = member_in(&workspace, MemberRole::Admin).await?;
    let (plain, _) = member_in(&workspace, MemberRole::Member).await?;
    let url = invitations_url(&workspace);

    app.post(&url)
        .from(&url)
        .acting_as(&admin)
        .json(json!({ "role": "member" }))
        .await
        .assert_redirect_to(&url);
    let invitation = Invitation::query().first_or_fail().await?;
    assert_eq!(invitation.role, InvitationRole::Member);
    assert_eq!(invitation.status(laravel::now()), InvitationStatus::Pending);

    // The link stays on the list while the invitation is pending, and leads to it.
    let index = app.get(&url).acting_as(&admin).await;
    let link = index.assert_inertia().page().props["invitations"][0]["link"]
        .as_str()
        .expect("the invitation link")
        .to_owned();
    let origin = app.config().app.url.trim_end_matches('/');
    let path = link.strip_prefix(origin).expect("an absolute link");
    app.get(path).await.assert_inertia().component("invitations/Accept");

    app.post(&url)
        .acting_as(&admin)
        .json(json!({ "role": "admin" }))
        .await
        .assert_forbidden();
    for role in ["member", "admin"] {
        app.post(&url)
            .acting_as(&plain)
            .json(json!({ "role": role }))
            .await
            .assert_forbidden();
    }
    app.get(&url).acting_as(&plain).await.assert_forbidden();
    app.post(&url)
        .acting_as(&owner)
        .json(json!({ "role": "owner" }))
        .await
        .assert_invalid(&["role"]);

    app.assert_database_count("invitations", 1).await;

    Ok(())
}

#[laravel::test]
async fn a_guest_accepts_with_new_details_and_is_logged_in_with_remember(app: Application) -> laravel::Result<()> {
    let setup = setup().await?;
    let invitation = invitation_by(&setup.owner_member, InvitationRole::Member).await?;
    app.get(URL).await.assert_inertia().component("invitations/Accept");

    let response = app.post(URL).form(sign_up("bia@example.com")).await;

    let user = User::query()
        .filter(User::email.eq("bia@example.com"))
        .first_or_fail()
        .await?;
    let member = member_of(&setup.workspace, &user).await?;
    assert_eq!(member.role, MemberRole::Member);
    assert_eq!(channels_of(&member).await?, [setup.general.id]);
    response
        .assert_redirect_to(general_url(&setup))
        .assert_authenticated_as(&user)
        .assert_cookie_present("remember_web");
    let accepted = Invitation::find_or_fail(invitation.id).await?;
    assert_eq!(accepted.status(laravel::now()), InvitationStatus::Accepted);
    assert_eq!(accepted.accepted_by_user_id, Some(user.id));

    Ok(())
}

#[laravel::test]
async fn a_guest_password_of_11_characters_is_refused(app: Application) -> laravel::Result<()> {
    let setup = setup().await?;
    invitation_by(&setup.owner_member, InvitationRole::Member).await?;

    app.post(URL)
        .form([
            ("name", "Bia"),
            ("email", "bia@example.com"),
            ("password", "onze-chars!"),
        ])
        .await
        .assert_invalid_messages(&[("password", "A senha tem no mínimo 12 caracteres.")])
        .assert_guest();
    app.assert_database_missing("users", json!({ "email": "bia@example.com" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn a_logged_in_user_accepts_without_a_new_user(app: Application) -> laravel::Result<()> {
    let setup = setup().await?;
    invitation_by(&setup.owner_member, InvitationRole::Admin).await?;
    let user = User::factory().create().await?;
    let events = event::fake();

    app.get(URL)
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("invitations/Accept")
        .equals("workspace", "Orquestra")
        .equals("role", "admin");
    app.post(URL)
        .acting_as(&user)
        .await
        .assert_redirect_to(general_url(&setup));

    let member = member_of(&setup.workspace, &user).await?;
    assert_eq!(member.role, MemberRole::Admin);
    assert_eq!(channels_of(&member).await?, [setup.general.id]);
    app.assert_database_count("users", 2).await;
    let (workspace_id, user_id) = (setup.workspace.id, user.id);
    events.assert_dispatched_where::<MembershipChanged>(move |event| {
        event.workspace_id == workspace_id && event.user_id == user_id
    });

    Ok(())
}

#[laravel::test]
async fn a_guest_signing_up_with_an_existing_email_is_told_to_log_in_and_the_invitation_stays_pending(
    app: Application,
) -> laravel::Result<()> {
    let setup = setup().await?;
    let invitation = invitation_by(&setup.owner_member, InvitationRole::Member).await?;

    app.post(URL)
        .form(sign_up(&setup.owner.email.to_uppercase()))
        .await
        .assert_invalid_messages(&[("email", EMAIL_TAKEN)])
        .assert_guest();

    assert_eq!(status_of(&invitation).await?, InvitationStatus::Pending);
    app.assert_database_count("users", 1).await;
    app.assert_database_count("members", 1).await;

    Ok(())
}

#[laravel::test]
async fn get_shows_why_an_invitation_is_not_pending_and_404_for_an_unknown_token(
    app: Application,
) -> laravel::Result<()> {
    let setup = setup().await?;
    let workspace = &setup.workspace;
    let factory = || {
        Invitation::factory()
            .for_(Invitation::workspace, workspace)
            .for_(Invitation::created_by, &setup.owner_member)
    };
    factory().accepted().token("an-accepted-token").create().await?;
    factory().expired().token("an-expired-token").create().await?;
    factory().revoked().token("a-revoked-token").create().await?;

    for (token, message) in [
        ("an-accepted-token", "Este convite já foi usado."),
        ("an-expired-token", "Este convite expirou."),
        ("a-revoked-token", "Este convite foi revogado."),
    ] {
        app.get(format!("/invitations/{token}"))
            .await
            .assert_inertia()
            .component("invitations/Unavailable")
            .equals("message", message);
    }
    app.get(URL).await.assert_not_found();
    app.post(URL).form(sign_up("bia@example.com")).await.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn an_invitation_by_an_admin_who_became_a_member_is_still_acceptable(app: Application) -> laravel::Result<()> {
    let setup = setup().await?;
    let (_, admin) = member_in(&setup.workspace, MemberRole::Admin).await?;
    invitation_by(&admin, InvitationRole::Member).await?;
    let mut demoted = admin.clone();
    laravel::model::update!(demoted {
        role: MemberRole::Member
    })
    .await?;
    let user = User::factory().create().await?;

    app.post(URL)
        .acting_as(&user)
        .await
        .assert_redirect_to(general_url(&setup));
    member_of(&setup.workspace, &user).await?;

    Ok(())
}

#[laravel::test]
async fn accepted_expired_and_revoked_invitations_are_refused_without_writing(app: Application) -> laravel::Result<()> {
    let setup = setup().await?;
    let factory = || {
        Invitation::factory()
            .for_(Invitation::workspace, &setup.workspace)
            .for_(Invitation::created_by, &setup.owner_member)
    };
    factory().accepted().token("an-accepted-token").create().await?;
    factory().revoked().token("a-revoked-token").create().await?;
    factory().token(TOKEN).create().await?;
    app.travel(7.days().minutes(1));
    let user = User::factory().create().await?;

    for url in ["/invitations/an-accepted-token", "/invitations/a-revoked-token", URL] {
        app.post(url)
            .form(sign_up("bia@example.com"))
            .await
            .assert_inertia()
            .component("invitations/Unavailable");
        app.post(url)
            .acting_as(&user)
            .await
            .assert_inertia()
            .component("invitations/Unavailable");
    }

    app.assert_database_count("users", 2).await;
    app.assert_database_count("members", 1).await;
    assert_eq!(
        Invitation::query()
            .filter(Invitation::accepted_by_user_id.is_not_null())
            .count()
            .await?,
        0
    );

    Ok(())
}

#[laravel::test]
async fn the_second_acceptance_of_the_same_token_fails_and_only_one_member_exists(
    app: Application,
) -> laravel::Result<()> {
    let setup = setup().await?;
    invitation_by(&setup.owner_member, InvitationRole::Member).await?;
    let (first, second) = (User::factory().create().await?, User::factory().create().await?);

    app.post(URL).acting_as(&first).await.assert_redirect();
    app.post(URL)
        .acting_as(&second)
        .await
        .assert_inertia()
        .component("invitations/Unavailable");

    app.assert_database_count("members", 2).await;
    member_of(&setup.workspace, &first).await?;

    Ok(())
}

#[laravel::test]
async fn an_active_member_who_accepts_is_refused_and_the_invitation_stays_pending(
    app: Application,
) -> laravel::Result<()> {
    let setup = setup().await?;
    let (plain, plain_member) = member_in(&setup.workspace, MemberRole::Member).await?;
    let invitation = invitation_by(&setup.owner_member, InvitationRole::Admin).await?;

    app.post(URL)
        .acting_as(&plain)
        .await
        .assert_invalid_messages(&[("form", ALREADY_MEMBER)]);

    assert_eq!(status_of(&invitation).await?, InvitationStatus::Pending);
    assert_eq!(Member::find_or_fail(plain_member.id).await?.role, MemberRole::Member);

    Ok(())
}

#[laravel::test]
async fn a_removed_member_who_accepts_is_reactivated_with_the_same_id_and_the_new_role_in_general_only(
    app: Application,
) -> laravel::Result<()> {
    let setup = setup().await?;
    let (user, member) = member_in(&setup.workspace, MemberRole::Member).await?;
    let other = create!(Channel {
        workspace_id: setup.workspace.id,
        name: "outro",
        visibility: ChannelVisibility::Public,
    })
    .await?;
    db::transaction(async |tx| join_channel(tx, &member, &other).await).await?;
    remove_member(&setup.owner, &member)
        .await
        .expect("the member is removed");
    invitation_by(&setup.owner_member, InvitationRole::Admin).await?;

    app.post(URL)
        .acting_as(&user)
        .await
        .assert_redirect_to(general_url(&setup));

    let back = member_of(&setup.workspace, &user).await?;
    assert_eq!(back.id, member.id);
    assert_eq!(back.role, MemberRole::Admin);
    assert!(back.removed_at.is_none());
    assert_eq!(channels_of(&back).await?, [setup.general.id]);
    app.assert_database_count("members", 2).await;

    Ok(())
}

#[laravel::test]
async fn the_list_shows_the_state_of_each_invitation_and_revoking_twice_is_refused(
    app: Application,
) -> laravel::Result<()> {
    let Setup {
        owner,
        owner_member,
        workspace,
        ..
    } = setup().await?;
    let factory = || {
        Invitation::factory()
            .for_(Invitation::workspace, &workspace)
            .for_(Invitation::created_by, &owner_member)
    };
    factory().create().await?;
    factory().accepted().create().await?;
    factory().expired().create().await?;
    let revoked = factory().create().await?;
    let url = invitations_url(&workspace);
    let revoke_url = format!("{url}/{}", revoked.id);

    app.delete(&revoke_url)
        .from(&url)
        .acting_as(&owner)
        .await
        .assert_redirect_to(&url);
    app.delete(&revoke_url)
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_invalid_messages(&[("form", "Este convite não está mais pendente.")]);

    app.get(&url)
        .acting_as(&owner)
        .await
        .assert_inertia()
        .component("invitations/Index")
        .has_count("invitations", 4)
        .equals("invitations.0.status", "revoked")
        .equals("invitations.1.status", "expired")
        .equals("invitations.2.status", "accepted")
        .equals("invitations.3.status", "pending")
        .equals("invitations.3.role", "member")
        .equals("invitations.3.created_by", owner.name.as_str());

    Ok(())
}

#[laravel::test]
async fn the_link_is_read_by_who_may_invite_to_the_role_and_ends_with_the_invitation(
    app: Application,
) -> laravel::Result<()> {
    let Setup { owner, workspace, .. } = setup().await?;
    let (admin, _) = member_in(&workspace, MemberRole::Admin).await?;
    let url = invitations_url(&workspace);
    for role in ["admin", "member"] {
        app.post(&url).acting_as(&owner).json(json!({ "role": role })).await;
    }
    let link = async |reader: &User, role: usize| {
        let page = app.get(&url).acting_as(reader).await;
        page.assert_inertia().page().props["invitations"][1 - role]["link"].clone()
    };

    assert!(link(&owner, 0).await.is_string());
    assert!(link(&admin, 0).await.is_null());
    assert!(link(&admin, 1).await.is_string());
    let (member, _) = member_in(&workspace, MemberRole::Member).await?;
    for (reader, seen) in [(&admin, 2), (&member, 0)] {
        app.get(format!("/workspaces/{}/members", workspace.id))
            .acting_as(reader)
            .await
            .assert_inertia()
            .has_count("pending_invitations", seen);
    }

    let invitation = Invitation::query()
        .filter(Invitation::role.eq(InvitationRole::Member))
        .first_or_fail()
        .await?;
    app.delete(format!("{url}/{}", invitation.id)).acting_as(&owner).await;
    assert!(link(&owner, 1).await.is_null());
    assert!(Invitation::find_or_fail(invitation.id).await?.token.is_none());

    Ok(())
}

#[laravel::test]
async fn logging_in_through_the_invitation_returns_to_it(app: Application) -> laravel::Result<()> {
    let setup = setup().await?;
    invitation_by(&setup.owner_member, InvitationRole::Member).await?;

    let visit = app.get(URL).await;
    visit.assert_inertia().component("invitations/Accept");

    app.post("/login")
        .with_cookies_from(&visit)
        .form([("email", setup.owner.email.as_str()), ("password", "password")])
        .await
        .assert_redirect_to(URL);

    Ok(())
}

#[laravel::test(app = app::testing::without_workspace)]
async fn invitation_routes_are_hidden_with_the_workspace_flag_off(app: Application) {
    let url = "/workspaces/1/invitations";

    app.get(url).await.assert_not_found();
    app.post(url).form([("role", "member")]).await.assert_not_found();
    app.delete(format!("{url}/1")).await.assert_not_found();
    app.get(URL).await.assert_not_found();
    app.post(URL)
        .form([("name", "Ana"), ("email", "ana@example.com"), ("password", "password")])
        .await
        .assert_not_found();
}

const FUNNEL: (&str, &str) = ("tailscale-funnel-request", "?1");
const SIGNUP_EXPIRED: &str = "O tempo para o código acabou. Preencha os dados de novo.";

fn code_for(secret: &str) -> String {
    let secret = from_base32(secret).expect("a Base32 secret");

    code_at(&secret, step_of(laravel::now().timestamp().as_second()))
}

fn wrong_code_for(secret: &str) -> String {
    let right: u32 = code_for(secret).parse().expect("six digits");

    format!("{:06}", (right + 500_000) % 1_000_000)
}

/// The secret of the TOTP step that the acceptance page shows through Funnel.
async fn enrollment_secret(app: &Application, after: &TestResponse) -> String {
    let page = app.get(URL).header(FUNNEL.0, FUNNEL.1).with_cookies_from(after).await;
    let page = page.assert_inertia();
    page.component("invitations/Accept");

    page.prop("enrollment.secret")
        .and_then(Value::as_str)
        .expect("the page shows the enrollment")
        .to_owned()
}

fn send_code(app: &Application, code: &str, after: &TestResponse) -> TestRequest {
    app.post(format!("{URL}/totp"))
        .header(FUNNEL.0, FUNNEL.1)
        .with_cookies_from(after)
        .form([("code", code)])
}

async fn assert_nobody_was_born(app: &Application, invitation: &Invitation) -> laravel::Result<()> {
    app.assert_database_missing("users", json!({ "email": "bia@example.com" }))
        .await;
    app.assert_database_count("user_totps", 0).await;
    app.assert_database_count("members", 1).await;
    assert_eq!(status_of(invitation).await?, InvitationStatus::Pending);

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn through_funnel_the_details_wait_for_the_code_and_nothing_is_written(app: Application) -> laravel::Result<()> {
    let setup = setup().await?;
    let invitation = invitation_by(&setup.owner_member, InvitationRole::Member).await?;

    let details = app
        .post(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .form(sign_up("bia@example.com"))
        .await;

    details.assert_redirect_to(URL).assert_guest();
    details.assert_session_where(PENDING_SIGNUP, |pending: Value| {
        let text = pending.to_string();
        let hash = pending["password_hash"].as_str().unwrap_or_default();

        !text.contains("uma-senha-longa") && hash.starts_with("$2")
    });
    let secret = enrollment_secret(&app, &details).await;
    details.assert_session_where(PENDING_SIGNUP, |pending: Value| !pending.to_string().contains(&secret));
    assert_nobody_was_born(&app, &invitation).await
}

#[laravel::test(app = app::testing::with_public_access)]
async fn through_funnel_the_right_code_creates_the_user_the_totp_and_the_member(
    app: Application,
) -> laravel::Result<()> {
    let setup = setup().await?;
    let invitation = invitation_by(&setup.owner_member, InvitationRole::Member).await?;
    let details = app
        .post(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .form(sign_up("bia@example.com"))
        .await;
    let secret = enrollment_secret(&app, &details).await;

    let code = send_code(&app, &code_for(&secret), &details).await;

    let user = User::query()
        .filter(User::email.eq("bia@example.com"))
        .first_or_fail()
        .await?;
    assert!(hash::check("uma-senha-longa", &user.password).await);
    assert_eq!(member_of(&setup.workspace, &user).await?.role, MemberRole::Member);
    let totp = UserTotp::query()
        .filter(UserTotp::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    assert!(totp.confirmed_at.is_some());
    assert_eq!(status_of(&invitation).await?, InvitationStatus::Accepted);
    code.assert_redirect_to(general_url(&setup))
        .assert_authenticated_as(&user)
        .assert_cookie_present("remember_web")
        .assert_session_has(VERIFIED, user.id)
        .assert_session_missing(PENDING_SIGNUP);
    app.get("/workspaces/create")
        .header(FUNNEL.0, FUNNEL.1)
        .with_cookies_from(&code)
        .await
        .assert_ok();

    Ok(())
}

/// TLC counterexample of `ARevokedInvitationNeverCreatesAMember` (verify/tla/PendingSignup.tla): the owner's page read
/// the Invitation as pending, the code then accepted it, and only then the revocation took the row lock. The
/// Invitation that created the `Member` stays accepted and never gets `revoked_at`.
#[laravel::test(app = app::testing::with_public_access)]
async fn through_funnel_a_revocation_that_read_before_the_code_leaves_the_invitation_accepted(
    app: Application,
) -> laravel::Result<()> {
    let setup = setup().await?;
    let invitation = invitation_by(&setup.owner_member, InvitationRole::Member).await?;
    let details = app
        .post(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .form(sign_up("bia@example.com"))
        .await;
    let read_by_the_owner = Invitation::find_or_fail(invitation.id).await?;
    send_code(&app, &code_for(&enrollment_secret(&app, &details).await), &details)
        .await
        .assert_redirect_to(general_url(&setup));

    revoke_invitation(&setup.owner, read_by_the_owner).await?;

    let after = Invitation::find_or_fail(invitation.id).await?;
    assert!(after.revoked_at.is_none(), "an accepted Invitation got revoked_at");
    assert_eq!(status_of(&invitation).await?, InvitationStatus::Accepted);

    Ok(())
}

/// Finding of the breaker agent: the browser's back button showed the QR code and the secret of the account that the
/// code had just created. The page with the secret stays encrypted in the history, and the code clears it.
#[laravel::test(app = app::testing::with_public_access)]
async fn through_funnel_the_page_with_the_secret_stays_encrypted_in_the_history(
    app: Application,
) -> laravel::Result<()> {
    let setup = setup().await?;
    invitation_by(&setup.owner_member, InvitationRole::Member).await?;
    let details = app
        .post(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .form(sign_up("bia@example.com"))
        .await;

    let page = app
        .get(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .with_cookies_from(&details)
        .await;
    let page = page.assert_inertia();
    page.has("enrollment.secret");
    assert!(
        page.page().encrypt_history,
        "the secret on the page must not stay readable in the history"
    );

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn through_funnel_the_right_code_clears_the_history_with_the_secret(app: Application) -> laravel::Result<()> {
    let setup = setup().await?;
    invitation_by(&setup.owner_member, InvitationRole::Member).await?;
    let details = app
        .post(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .form(sign_up("bia@example.com"))
        .await;
    let secret = enrollment_secret(&app, &details).await;

    send_code(&app, &code_for(&secret), &details)
        .await
        .assert_session_has("inertia.clear_history", true);

    Ok(())
}

/// `ADoubleCodeCreatesOneAccount` (verify/tla/PendingSignup.tla): the right code sent twice from the same page, the
/// second with the cookies the first one had, creates one `User`, one TOTP and one `Member`.
#[laravel::test(app = app::testing::with_public_access)]
async fn through_funnel_the_right_code_sent_twice_creates_one_account(app: Application) -> laravel::Result<()> {
    let setup = setup().await?;
    invitation_by(&setup.owner_member, InvitationRole::Member).await?;
    let details = app
        .post(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .form(sign_up("bia@example.com"))
        .await;
    let code = code_for(&enrollment_secret(&app, &details).await);

    let first = send_code(&app, &code, &details).await;
    let second = send_code(&app, &code, &details).await;

    first.assert_redirect_to(general_url(&setup));
    second.assert_redirect_to(URL);
    app.assert_database_count("users", 2).await;
    app.assert_database_count("user_totps", 1).await;
    app.assert_database_count("members", 2).await;

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn through_funnel_a_wrong_code_keeps_the_same_secret_and_the_sixth_is_throttled(
    app: Application,
) -> laravel::Result<()> {
    let setup = setup().await?;
    let invitation = invitation_by(&setup.owner_member, InvitationRole::Member).await?;
    let details = app
        .post(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .form(sign_up("bia@example.com"))
        .await;
    let secret = enrollment_secret(&app, &details).await;

    send_code(&app, &wrong_code_for(&secret), &details)
        .await
        .assert_invalid_messages(&[("code", "Código inválido.")]);

    assert_nobody_was_born(&app, &invitation).await?;
    assert_eq!(enrollment_secret(&app, &details).await, secret);
    for _ in 0..4 {
        send_code(&app, &wrong_code_for(&secret), &details).await;
    }
    send_code(&app, &code_for(&secret), &details).await.assert_status(429);
    assert_nobody_was_born(&app, &invitation).await
}

#[laravel::test(app = app::testing::with_public_access)]
async fn through_funnel_an_invitation_revoked_between_the_steps_creates_nobody(
    app: Application,
) -> laravel::Result<()> {
    let setup = setup().await?;
    let invitation = invitation_by(&setup.owner_member, InvitationRole::Member).await?;
    let details = app
        .post(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .form(sign_up("bia@example.com"))
        .await;
    let secret = enrollment_secret(&app, &details).await;
    revoke_invitation(&setup.owner, invitation.clone()).await?;

    let code = send_code(&app, &code_for(&secret), &details).await;

    code.assert_inertia()
        .component("invitations/Unavailable")
        .equals("message", "Este convite foi revogado.");
    code.assert_guest().assert_session_missing(PENDING_SIGNUP);
    app.assert_database_missing("users", json!({ "email": "bia@example.com" }))
        .await;
    app.assert_database_count("user_totps", 0).await;

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn through_funnel_a_code_901_seconds_after_the_details_starts_over(app: Application) -> laravel::Result<()> {
    let setup = setup().await?;
    let invitation = invitation_by(&setup.owner_member, InvitationRole::Member).await?;
    let details = app
        .post(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .form(sign_up("bia@example.com"))
        .await;
    let secret = enrollment_secret(&app, &details).await;
    app.travel(901.seconds());

    let code = send_code(&app, &code_for(&secret), &details).await;

    code.assert_redirect_to(URL)
        .assert_session_has("status", SIGNUP_EXPIRED)
        .assert_session_missing(PENDING_SIGNUP)
        .assert_guest();
    assert_nobody_was_born(&app, &invitation).await?;
    app.get(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .with_cookies_from(&code)
        .await
        .assert_inertia()
        .missing("enrollment");

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn on_the_tailnet_the_details_create_the_user_without_a_totp(app: Application) -> laravel::Result<()> {
    let setup = setup().await?;
    invitation_by(&setup.owner_member, InvitationRole::Member).await?;

    let response = app.post(URL).form(sign_up("bia@example.com")).await;

    let user = User::query()
        .filter(User::email.eq("bia@example.com"))
        .first_or_fail()
        .await?;
    member_of(&setup.workspace, &user).await?;
    response
        .assert_redirect_to(general_url(&setup))
        .assert_authenticated_as(&user)
        .assert_session_missing(PENDING_SIGNUP);
    app.assert_database_count("user_totps", 0).await;

    Ok(())
}
