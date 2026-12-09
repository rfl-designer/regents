use crate::support;

use app::models::{AgentMcpServer, AgentSecret, McpServer, MemberRole, ToolRisk, User};
use laravel::http::client::{self, Request};
use laravel::testing::prelude::*;
use serde_json::json;
use support::world::{World, world};

const CREDENTIAL: &str = "ghp-credencial-do-servidor";

fn remote() -> client::HttpFake {
    client::fake().with("mcp.test/*", |request: &Request| {
        let body = request.data();
        let result = json!({ "tools": [{ "name": "get_issue", "annotations": { "readOnlyHint": true } }] });

        client::response().json(json!({ "jsonrpc": "2.0", "id": body["id"], "result": result }))
    })
}

fn catalog(world: &World) -> String {
    format!("/workspaces/{}/mcp-servers", world.workspace.id)
}

async fn add(app: &Application, world: &World, user: &User, name: &str, url: &str) -> laravel::testing::TestResponse {
    app.post(catalog(world))
        .acting_as(user)
        .json(json!({ "name": name, "url": url, "credential": CREDENTIAL }))
        .await
}

#[laravel::test]
async fn an_owner_registers_a_server_and_no_page_ever_shows_the_credential(app: Application) -> laravel::Result<()> {
    let _http = remote();
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;

    add(&app, &world, &world.owner, "github", "https://mcp.test/mcp")
        .await
        .assert_redirect_to(catalog(&world));

    let server = McpServer::query().first_or_fail().await?;
    assert_eq!(server.tools.0[0].base_risk(), ToolRisk::Allowed);
    let stored = laravel::db::query!("SELECT credential FROM mcp_servers")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(!stored.contains(CREDENTIAL));
    for url in [
        catalog(&world),
        format!("/workspaces/{}/agents/{}", world.workspace.id, agent.id),
    ] {
        app.get(url)
            .acting_as(&world.owner)
            .await
            .assert_ok()
            .assert_see("github")
            .assert_dont_see(CREDENTIAL);
    }

    Ok(())
}

#[laravel::test]
async fn the_name_and_the_url_are_checked(app: Application) -> laravel::Result<()> {
    let _http = remote();
    let world = world().await?;
    add(&app, &world, &world.owner, "github", "https://mcp.test/mcp")
        .await
        .assert_status(302);

    for (name, url, field) in [
        ("github", "https://mcp.test/mcp", "name"),
        ("regents", "https://mcp.test/mcp", "name"),
        ("git__hub", "https://mcp.test/mcp", "name"),
        ("local", "file:///etc/passwd", "url"),
        ("metadata", "https://169.254.169.254/latest", "url"),
        ("decimal", "https://2852039166/latest", "url"),
        ("mapeado", "https://[::ffff:a9fe:a9fe]/x", "url"),
        ("claro", "http://mcp.test/mcp", "url"),
    ] {
        add(&app, &world, &world.owner, name, url)
            .await
            .assert_invalid(&[field]);
    }
    assert_eq!(McpServer::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn a_member_cannot_manage_the_catalog_the_tools_or_the_secrets(app: Application) -> laravel::Result<()> {
    let http = remote();
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let (member, _) = world.other_members().await?;
    let base = format!("/workspaces/{}/agents/{}", world.workspace.id, agent.id);

    app.get(catalog(&world)).acting_as(&member).await.assert_status(403);
    add(&app, &world, &member, "github", "https://mcp.test/mcp")
        .await
        .assert_status(403);
    app.put(format!("{base}/tools"))
        .acting_as(&member)
        .json(json!({ "servers": [], "device_mcp": ["figma"] }))
        .await
        .assert_status(403);
    app.post(format!("{base}/secrets"))
        .acting_as(&member)
        .json(json!({ "name": "NPM_TOKEN", "value": "x" }))
        .await
        .assert_status(403);
    http.assert_nothing_sent();

    Ok(())
}

#[laravel::test]
async fn an_admin_of_another_workspace_does_not_reach_the_server(app: Application) -> laravel::Result<()> {
    let _http = remote();
    let ours = world().await?;
    let theirs = world().await?;
    add(&app, &ours, &ours.owner, "github", "https://mcp.test/mcp")
        .await
        .assert_status(302);
    let server = McpServer::query().first_or_fail().await?;

    app.delete(format!("{}/{}", catalog(&theirs), server.id))
        .acting_as(&theirs.owner)
        .await
        .assert_status(404);
    let agent = theirs.agent("revisor", "/r").await?;
    app.put(format!("/workspaces/{}/agents/{}/tools", theirs.workspace.id, agent.id))
        .acting_as(&theirs.owner)
        .json(json!({ "servers": [{ "id": server.id, "restrictions": [] }], "device_mcp": [] }))
        .await
        .assert_status(302);

    assert_eq!(McpServer::query().count().await?, 1);
    assert_eq!(AgentMcpServer::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn an_admin_chooses_the_tools_of_an_agent_and_writes_its_secrets(app: Application) -> laravel::Result<()> {
    let _http = remote();
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let admin = {
        let member = app::models::Member::factory()
            .for_(app::models::Member::workspace, &world.workspace)
            .state(|member, _| member.role(MemberRole::Admin))
            .create()
            .await?;
        User::find_or_fail(member.user_id).await?
    };
    add(&app, &world, &admin, "github", "https://mcp.test/mcp")
        .await
        .assert_status(302);
    let server = McpServer::query().first_or_fail().await?;
    let base = format!("/workspaces/{}/agents/{}", world.workspace.id, agent.id);

    app.put(format!("{base}/tools"))
        .acting_as(&admin)
        .json(json!({
            "servers": [{ "id": server.id, "restrictions": [{ "tool": "get_issue", "risk": "blocked" }] }],
            "device_mcp": ["figma"],
        }))
        .await
        .assert_status(302);
    let choice = AgentMcpServer::query().first_or_fail().await?;
    assert_eq!(choice.restrictions.0.get("get_issue"), Some(&ToolRisk::Blocked));

    for name in ["npm_token", "PATH", "ANTHROPIC_API_KEY", "1X"] {
        app.post(format!("{base}/secrets"))
            .acting_as(&admin)
            .json(json!({ "name": name, "value": "x" }))
            .await
            .assert_invalid(&["name"]);
    }
    for value in ["primeiro", "segredo-novo"] {
        app.post(format!("{base}/secrets"))
            .acting_as(&admin)
            .json(json!({ "name": "NPM_TOKEN", "value": value }))
            .await
            .assert_status(302);
    }
    let secret = AgentSecret::query().first_or_fail().await?;
    assert_eq!(secret.value.as_str(), "segredo-novo");
    app.get(base.clone())
        .acting_as(&admin)
        .await
        .assert_see("NPM_TOKEN")
        .assert_dont_see("segredo-novo");

    app.delete(format!("{base}/secrets/{}", secret.id))
        .acting_as(&admin)
        .await
        .assert_status(302);
    assert_eq!(AgentSecret::query().count().await?, 0);

    Ok(())
}
