use crate::support;

use app::models::{Member, MemberRole, Routine, User, Workspace};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::json;
use support::world::{World, world};

fn url(world: &World) -> String {
    format!("/workspaces/{}/timezone", world.workspace.id)
}

async fn timezone_of(world: &World) -> laravel::Result<String> {
    Ok(Workspace::find_or_fail(world.workspace.id).await?.timezone)
}

#[laravel::test]
async fn the_owner_moves_the_workspace_and_its_active_routines_to_another_timezone(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let active = world.routine(&agent, "Resuma o dia anterior.").await?;
    let mut paused = world.routine(&agent, "Resuma a semana.").await?;
    update!(paused {
        paused_at: laravel::now().timestamp(),
        next_at: laravel::now().timestamp() + (30 * 24).hours(),
    })
    .await?;
    // PostgreSQL keeps microseconds; the Linux clock gives nanoseconds.
    let parked = Routine::find_or_fail(paused.id).await?.next_at;

    app.put(url(&world))
        .acting_as(&world.owner)
        .json(json!({ "timezone": "Asia/Tokyo" }))
        .await
        .assert_redirect();

    assert_eq!(timezone_of(&world).await?, "Asia/Tokyo");
    let next_at = Routine::find_or_fail(active.id).await?.next_at;
    let local = next_at.in_tz("Asia/Tokyo")?;
    assert_eq!(
        (local.hour(), local.minute()),
        (9, 0),
        "0 9 * * * now turns at 09:00 in Tokyo"
    );
    assert!(next_at > laravel::now().timestamp() && next_at <= laravel::now().timestamp() + 24.hours());
    assert_eq!(
        Routine::find_or_fail(paused.id).await?.next_at,
        parked,
        "a paused Routine waits for its resume"
    );

    Ok(())
}

#[laravel::test]
async fn an_admin_or_a_member_cannot_change_the_timezone(app: Application) -> laravel::Result<()> {
    let world = world().await?;

    for role in [MemberRole::Admin, MemberRole::Member] {
        let user = User::factory().create().await?;
        Member::factory()
            .for_(Member::workspace, &world.workspace)
            .for_(Member::user, &user)
            .state(move |member, _| member.role(role))
            .create()
            .await?;

        app.put(url(&world))
            .acting_as(&user)
            .json(json!({ "timezone": "Asia/Tokyo" }))
            .await
            .assert_status(403);
    }

    assert_eq!(timezone_of(&world).await?, "America/Sao_Paulo");

    Ok(())
}

#[laravel::test]
async fn an_unknown_timezone_is_refused_and_changes_nothing(app: Application) -> laravel::Result<()> {
    let world = world().await?;

    app.put(url(&world))
        .acting_as(&world.owner)
        .json(json!({ "timezone": "Marte/Olympus" }))
        .await
        .assert_invalid_messages(&[(
            "timezone",
            "Fuso desconhecido. Use um nome IANA, como America/Sao_Paulo.",
        )]);
    // In the tz database, but no browser formats a date with it.
    app.put(url(&world))
        .acting_as(&world.owner)
        .json(json!({ "timezone": "Etc/Unknown" }))
        .await
        .assert_invalid_messages(&[(
            "timezone",
            "Fuso desconhecido. Use um nome IANA, como America/Sao_Paulo.",
        )]);

    assert_eq!(timezone_of(&world).await?, "America/Sao_Paulo");

    Ok(())
}
