use crate::support;

use app::actions::channels::join_channel;
use app::actions::push_notifications::subscribe;
use app::actions::run_alerts::notify_run_end;
use app::jobs::PushMessage;
use app::models::{BudgetWindow, Locale, Member, MemberRole, Message, Notice, Run, RunStatus, SetupToken, User};
use app::services::workspace_stream::StreamEnvelope;
use laravel::http::client;
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use laravel::{db, queue, str};
use serde_json::{Value, json};
use support::browser::Browser;
use support::world::{World, world};

const TOKEN: &str = "a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6q7r8s9t0u1v";
const EN: &str = "en-US,en;q=0.9";
const PT: &str = "pt-BR,pt;q=0.9,en;q=0.8";

async fn fresh(user: &User) -> laravel::Result<User> {
    User::find_or_fail(user.id).await
}

/// A `Member` of the `Workspace` in `general` who reads in `locale`, with a browser that takes push.
async fn reader(world: &World, name: &'static str, locale: Locale) -> laravel::Result<(User, Member, Browser)> {
    let user = User::factory()
        .state(move |user, _| user.name(name).locale(locale))
        .create()
        .await?;
    let member = Member::factory()
        .for_(Member::workspace, &world.workspace)
        .for_(Member::user, &user)
        .state(|member, _| member.role(MemberRole::Member))
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, &member, &world.general).await).await?;
    let browser = Browser::new();
    subscribe(
        &user,
        &format!("https://push.test/send/{name}"),
        &browser.p256dh,
        &browser.auth,
        "Chrome",
    )
    .await?;

    Ok((user, member, browser))
}

fn pushed_to(sent: &[laravel::http::client::Request], name: &str) -> Vec<laravel::http::client::Request> {
    let target = format!("https://push.test/send/{name}");
    sent.iter().filter(|request| request.url() == target).cloned().collect()
}

#[laravel::test]
async fn a_sign_up_saves_the_language_of_the_browser(app: Application) -> laravel::Result<()> {
    SetupToken::factory().token(TOKEN).create().await?;
    let form = |email: &'static str| {
        [
            ("name", "Rafael"),
            ("email", email),
            ("password", "uma-senha-longa"),
            ("workspace_name", "Orquestra"),
        ]
    };

    app.post(format!("/setup/{TOKEN}"))
        .header("accept-language", EN)
        .form(form("rafael@example.com"))
        .await
        .assert_authenticated();

    let user = User::query().first_or_fail().await?;
    assert_eq!(user.locale, Some(Locale::En));

    Ok(())
}

#[laravel::test]
async fn a_user_who_never_chose_takes_the_browser_at_the_first_access_and_keeps_it(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    assert_eq!(user.locale, None);

    app.get("/workspaces/create")
        .acting_as(&user)
        .header("accept-language", "fr-FR")
        .await;
    assert_eq!(
        fresh(&user).await?.locale,
        None,
        "a language the app does not speak chooses nothing"
    );

    app.get("/workspaces/create")
        .acting_as(&user)
        .header("accept-language", EN)
        .await;
    assert_eq!(fresh(&user).await?.locale, Some(Locale::En));

    app.get("/workspaces/create")
        .acting_as(&fresh(&user).await?)
        .header("accept-language", PT)
        .await;
    assert_eq!(
        fresh(&user).await?.locale,
        Some(Locale::En),
        "the browser no longer decides"
    );

    Ok(())
}

#[laravel::test]
async fn the_account_changes_the_language_and_the_page_and_its_html_follow(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let settings = json!({ "timezone": "America/Sao_Paulo", "hide_preview": false });

    app.put("/notification-settings")
        .acting_as(&world.owner)
        .json(json!({ "timezone": "America/Sao_Paulo", "hide_preview": false, "locale": "en" }))
        .await
        .assert_redirect();
    assert_eq!(fresh(&world.owner).await?.locale, Some(Locale::En));

    let page = app
        .get(format!("/workspaces/{}/notifications", world.workspace.id))
        .acting_as(&fresh(&world.owner).await?)
        .header("accept-language", PT)
        .await;
    page.assert_inertia()
        .equals("locale", "en")
        .equals("settings.locale", "en");
    assert!(
        page.text().contains("<html lang=\"en\">"),
        "the document says the language"
    );

    app.put("/notification-settings")
        .acting_as(&world.owner)
        .json(settings.clone())
        .await
        .assert_redirect();
    assert_eq!(
        fresh(&world.owner).await?.locale,
        Some(Locale::En),
        "a form that leaves the language out keeps it"
    );

    app.put("/notification-settings")
        .acting_as(&world.owner)
        .json(json!({ "timezone": "America/Sao_Paulo", "hide_preview": false, "locale": "fr" }))
        .await
        .assert_invalid(&["locale"]);
    assert_eq!(fresh(&world.owner).await?.locale, Some(Locale::En));

    Ok(())
}

#[laravel::test]
async fn a_user_without_a_language_reads_portuguese_and_the_html_says_so(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let page = app.get("/workspaces/create").acting_as(&user).await;

    page.assert_inertia().equals("locale", "pt-BR");
    assert!(page.text().contains("<html lang=\"pt-BR\">"));

    Ok(())
}

#[laravel::test]
async fn the_same_validation_failure_reads_in_the_language_of_each_user(app: Application) -> laravel::Result<()> {
    let pt = User::factory()
        .state(|user, _| user.locale(Locale::PtBr))
        .create()
        .await?;
    let en = User::factory()
        .state(|user, _| user.locale(Locale::En))
        .create()
        .await?;
    let wrong = json!({ "timezone": "", "hide_preview": false });

    let in_pt = app
        .put("/notification-settings")
        .acting_as(&pt)
        .json(wrong.clone())
        .await;
    let in_en = app.put("/notification-settings").acting_as(&en).json(wrong).await;

    in_pt.assert_status(422);
    in_en.assert_status(422);
    assert_eq!(in_pt.json()["errors"]["timezone"][0], "Escolha o fuso.");
    assert_eq!(in_en.json()["errors"]["timezone"][0], "Choose the timezone.");

    Ok(())
}

#[laravel::test]
async fn the_errors_and_the_notice_that_a_redirect_carries_read_in_the_language_of_the_next_page(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let mut owner = world.owner.clone();
    update!(owner { locale: Locale::En }).await?;

    let owner = fresh(&owner).await?;
    let saved = app
        .put(format!("/workspaces/{}/timezone", world.workspace.id))
        .acting_as(&owner)
        .json(json!({ "timezone": "Asia/Tokyo" }))
        .await;
    saved.assert_redirect();
    app.get(world.channel_url(&world.general))
        .acting_as(&owner)
        .with_cookies_from(&saved)
        .await
        .assert_inertia()
        .flash("notice", "Workspace timezone: Asia/Tokyo.");

    let form = app
        .post(format!("/workspaces/{}/channels", world.workspace.id))
        .acting_as(&owner)
        .from(&world.channel_url(&world.general))
        .form([("name", "")])
        .await;
    app.get(world.channel_url(&world.general))
        .acting_as(&owner)
        .with_cookies_from(&form)
        .await
        .assert_inertia()
        .equals("errors.name", "Enter the name of the channel.");

    Ok(())
}

#[laravel::test]
async fn a_notice_of_the_budget_reads_in_each_language_and_keeps_the_portuguese_body_for_the_search(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let mut agent = world.agent("nora", "/r").await?;
    update!(agent {
        budget_tokens: 1_000,
        budget_window: BudgetWindow::Daily
    })
    .await?;
    Run::factory()
        .for_(Run::agent, &agent)
        .state(|run, _| {
            run.status(RunStatus::Completed)
                .input_tokens(1_200)
                .triggered_at(laravel::now().minus(1.seconds()))
        })
        .create()
        .await?;
    let en = User::factory()
        .state(|user, _| user.locale(Locale::En))
        .create()
        .await?;
    let pt = User::factory()
        .state(|user, _| user.locale(Locale::PtBr))
        .create()
        .await?;
    for user in [&en, &pt] {
        let member = Member::factory()
            .for_(Member::workspace, &world.workspace)
            .for_(Member::user, user)
            .state(|member, _| member.role(MemberRole::Member))
            .create()
            .await?;
        db::transaction(async |tx| join_channel(tx, &member, &world.general).await).await?;
    }

    world.say(&app, &world.general, "@nora oi").await.assert_status(201);

    let message = Message::query()
        .filter(Message::channel_id.eq(world.general.id) & Message::member_id.is_null() & Message::agent_id.is_null())
        .first_or_fail()
        .await?;
    assert!(
        message
            .body
            .starts_with("@nora não rodou: Budget diário esgotado (1.200 / 1.000)")
    );
    let stored = message.notice.expect("the kind and its values").0;
    assert!(matches!(stored, Notice::BudgetExhausted { ref agent, .. } if agent == "nora"));
    let read = |user: &User| {
        let (url, user) = (world.channel_url(&world.general), user.clone());
        let app = &app;
        async move {
            let page = app.get(url).acting_as(&user).await;
            let messages = page.assert_inertia().page().props["conversation"]["messages"].clone();

            messages
                .as_array()
                .and_then(|all| all.iter().find(|message| message["author"]["type"] == "system"))
                .map(|message| message["body"].as_str().unwrap_or_default().to_owned())
                .unwrap_or_default()
        }
    };

    let (in_pt, in_en) = (read(&pt).await, read(&en).await);

    assert!(
        in_pt.starts_with("@nora não rodou: Budget diário esgotado (1.200 / 1.000) · volta às "),
        "{in_pt}"
    );
    assert!(
        in_en.starts_with("@nora did not run: daily Budget exhausted (1,200 / 1,000) · back at "),
        "{in_en}"
    );

    Ok(())
}

#[laravel::test]
async fn the_stream_translates_the_notice_and_the_error_of_a_run_for_each_connection() -> laravel::Result<()> {
    let notice = Notice::TaskMoved {
        to: "Revisão".to_owned(),
    };
    let envelope = StreamEnvelope {
        workspace_id: 1,
        kind: "message.created".to_owned(),
        data: json!({
            "body": notice.text(Locale::PtBr),
            "notice": notice,
            "deleted_at": null,
            "run": { "error": "o Device recusou o Run" },
        }),
        user_ids: vec![1],
        open_channel_id: None,
    };

    let mut english = envelope.clone();
    english.localize(Locale::En);
    let mut portuguese = envelope.clone();
    portuguese.localize(Locale::PtBr);

    assert_eq!(english.data["body"], "Moved to **Revisão**.");
    assert_eq!(english.data["run"]["error"], "the Device refused the Run");
    assert_eq!(portuguese.data, envelope.data, "Portuguese is how it is written");

    let mut deleted = envelope;
    deleted.data["deleted_at"] = json!("2026-12-10T10:00:00Z");
    deleted.data["body"] = json!("");
    deleted.localize(Locale::En);
    assert_eq!(
        deleted.data["body"], "",
        "a deleted Message says nothing in any language"
    );

    Ok(())
}

#[laravel::test]
async fn the_run_failure_push_leaves_in_the_language_of_each_recipient(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let (en, _, en_browser) = reader(&world, "Bia", Locale::En).await?;
    let (pt, _, pt_browser) = reader(&world, "Caio", Locale::PtBr).await?;
    world.agent("revisor", "/r").await?;

    for (user, name, browser, title) in [
        (&en, "Bia", en_browser, "@revisor failed"),
        (&pt, "Caio", pt_browser, "@revisor falhou"),
    ] {
        world
            .say_as(&app, user, &world.general, "@revisor oi", str::uuid())
            .await
            .assert_status(201);
        let mut run = Run::query().order_by(Run::id.desc()).first_or_fail().await?;
        update!(run {
            status: RunStatus::Failed,
            finished_at: laravel::now()
        })
        .await?;

        notify_run_end(run.id).await?;

        let [request] = pushed_to(&http.sent(), name).try_into().expect("one push");
        let notice: Value = serde_json::from_str(&browser.read(request.body())).unwrap();
        assert_eq!(notice["title"], title);
    }

    Ok(())
}

#[laravel::test]
async fn the_message_push_leaves_in_english_for_an_english_user(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake().only::<PushMessage>();
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let (en, en_member, en_browser) = reader(&world, "Bia", Locale::En).await?;
    let (pt, pt_member, pt_browser) = reader(&world, "Caio", Locale::PtBr).await?;
    for member in [&en_member, &pt_member] {
        app::actions::notification_levels::choose(member, &world.general, app::models::NotificationLevel::All).await?;
    }
    let response = world.say(&app, &world.general, "bom dia").await;
    response.assert_status(201);
    let message_id = response.json()["message"]["id"].as_i64().expect("a message id");

    for member in [&en_member, &pt_member] {
        app.job(PushMessage {
            message_id,
            member_id: member.id,
        })
        .await
        .assert_succeeded();
    }

    let read = |name: &str, browser: Browser| {
        let [request] = pushed_to(&http.sent(), name).try_into().expect("one push");
        serde_json::from_str::<Value>(&browser.read(request.body())).unwrap()
    };
    let (english, portuguese) = (read("Bia", en_browser), read("Caio", pt_browser));
    assert_eq!(english["title"], format!("Ana in #{}", world.general.name));
    assert_eq!(portuguese["title"], format!("Ana em #{}", world.general.name));
    let _ = (en, pt);

    Ok(())
}

#[laravel::test]
async fn hidden_previews_and_the_first_push_also_follow_the_language(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake().only::<PushMessage>();
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let (mut en, en_member, en_browser) = reader(&world, "Bia", Locale::En).await?;
    update!(en { hide_preview: true }).await?;
    app::actions::notification_levels::choose(&en_member, &world.general, app::models::NotificationLevel::All).await?;
    let response = world.say(&app, &world.general, "segredo").await;
    let message_id = response.json()["message"]["id"].as_i64().expect("a message id");

    app.job(PushMessage {
        message_id,
        member_id: en_member.id,
    })
    .await
    .assert_succeeded();

    let [request] = pushed_to(&http.sent(), "Bia").try_into().expect("one push");
    let notice: Value = serde_json::from_str(&en_browser.read(request.body())).unwrap();
    assert_eq!(notice["title"], format!("New message in #{}", world.general.name));
    assert_eq!(notice["body"], "");

    let browser = Browser::new();
    let subscription = subscribe(
        &en,
        "https://push.test/send/first",
        &browser.p256dh,
        &browser.auth,
        "Chrome",
    )
    .await?;
    app::actions::push_notifications::confirm_subscription(subscription.id).await?;
    let [request] = pushed_to(&http.sent(), "first").try_into().expect("one push");
    let notice: Value = serde_json::from_str(&browser.read(request.body())).unwrap();
    assert_eq!(notice["body"], "Notifications are on in this browser.");

    Ok(())
}

#[laravel::test]
async fn a_refused_retry_says_its_reason_in_english(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (en, _, _) = reader(&world, "Bia", Locale::En).await?;
    let agent = world.agent("revisor", "/r").await?;
    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);
    let mut run = Run::query().order_by(Run::id.desc()).first_or_fail().await?;
    update!(run {
        status: RunStatus::Failed
    })
    .await?;
    let url = format!("{}/runs/{}/retries", world.channel_url(&world.general), run.id);

    let mut paused = agent.clone();
    update!(paused {
        paused_at: laravel::now()
    })
    .await?;
    app.post(url.clone())
        .acting_as(&en)
        .json(json!({}))
        .await
        .assert_status(409)
        .assert_json_path("error", "@revisor is paused.");

    let outsider = User::factory()
        .state(|user, _| user.name("Caio").locale(Locale::En))
        .create()
        .await?;
    Member::factory()
        .for_(Member::workspace, &world.workspace)
        .for_(Member::user, &outsider)
        .create()
        .await?;
    app.post(url)
        .acting_as(&outsider)
        .json(json!({}))
        .await
        .assert_status(403)
        .assert_json_path("error", "Only participants of the conversation can retry.");

    Ok(())
}

#[laravel::test]
async fn the_error_of_a_refused_run_reads_in_the_language_of_the_page(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (en, _, _) = reader(&world, "Bia", Locale::En).await?;
    world.agent("revisor", "/r").await?;
    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);
    let mut run = Run::query().order_by(Run::id.desc()).first_or_fail().await?;
    update!(run {
        status: RunStatus::Failed,
        error: "a pasta /x não existe no Device".to_owned()
    })
    .await?;

    let error = |user: &User| {
        let (url, user) = (world.channel_url(&world.general), user.clone());
        let app = &app;
        async move {
            let page = app.get(url).acting_as(&user).await;
            let messages = page.assert_inertia().page().props["conversation"]["messages"].clone();

            messages
                .as_array()
                .and_then(|all| {
                    all.iter()
                        .find_map(|message| message["run"]["error"].as_str().map(str::to_owned))
                })
                .unwrap_or_default()
        }
    };

    assert_eq!(error(&world.owner).await, "a pasta /x não existe no Device");
    assert_eq!(error(&en).await, "the folder /x does not exist on the Device");
    for (url, path) in [
        (
            format!("{}/runs/{}", world.channel_url(&world.general), run.id),
            "run.error",
        ),
        (
            format!("/workspaces/{}/agents/{}/runs", world.workspace.id, run.agent_id),
            "runs.0.error",
        ),
    ] {
        app.get(url)
            .acting_as(&en)
            .await
            .assert_ok()
            .assert_json_path(path, "the folder /x does not exist on the Device");
    }

    Ok(())
}

#[test]
fn every_text_the_code_shows_to_a_person_has_an_english_entry() {
    let (missing, checked) = missing_entries(std::path::Path::new("src"));

    assert!(
        checked > 100,
        "the scan found only {checked} texts: the openers no longer match the code"
    );
    assert!(
        missing.is_empty(),
        "texts without an entry in `support::i18n::TEXTS` (add them, or list them in UNTRANSLATED):\n{}",
        missing.join("\n")
    );
}

/// The literals that a person reads in a validation error, a flash notice or an `#[error]`, found by the shape of the
/// call that holds them.
fn missing_entries(dir: &std::path::Path) -> (Vec<String>, usize) {
    const OPENERS: [&str; 9] = [
        ".message(\"",
        "invalid = \"",
        "#[error(\"",
        "Access::deny(\"",
        ".with(\"title\", \"",
        "flash(\"notice\", \"",
        "flash(\"notice\", format!(\"",
        ".with(\"form\", \"",
        "Err(\"",
    ];
    const UNTRANSLATED: [&str; 14] = [
        "unknown invitation token",
        "the invitation is {0:?}",
        "unknown setup token",
        "the setup token is used, expired or superseded",
        "the email already has an account",
        "the subscription key is not a P-256 point or the auth secret is not 16 bytes",
        "the payload does not fit in one record",
        "the VAPID key is not valid",
        "{0}",
        "{}",
        "No Agent selected.",
        "only Agents run this tool",
        "{0:?}",
        "unknown",
    ];
    let (mut missing, mut checked) = (Vec::new(), 0);
    let mut files = vec![dir.to_path_buf()];
    while let Some(path) = files.pop() {
        if path.is_dir() {
            files.extend(std::fs::read_dir(&path).unwrap().map(|entry| entry.unwrap().path()));
            continue;
        }
        if path.extension().is_none_or(|extension| extension != "rs") {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap();
        let production = source.split("#[cfg(test)]").next().unwrap_or_default();
        for line in production.lines().filter(|line| !line.trim_start().starts_with("//")) {
            for opener in OPENERS {
                let mut rest = line;
                while let Some(start) = rest.find(opener) {
                    rest = &rest[start + opener.len()..];
                    let Some(end) = rest.find('"') else { break };
                    let text = &rest[..end];
                    let has_portuguese = text.chars().any(|letter| "áàâãéêíóôõúçÁÉÍÓÚÇ".contains(letter))
                        || [
                            "Informe",
                            "Escolha",
                            "Escreva",
                            "Dê um",
                            "Use ",
                            "Já existe",
                            "Recarregue",
                            "Anexe",
                        ]
                        .iter()
                        .any(|word| text.starts_with(word));
                    let normal = text
                        .replace("{timezone}", "{}")
                        .replace("{bytes}", "{}")
                        .replace("{MEMORY_LIMIT}", "{}");
                    checked += usize::from(has_portuguese);
                    if has_portuguese
                        && !UNTRANSLATED.contains(&text)
                        && !app::support::i18n::is_known(&normal)
                        && !app::support::i18n::is_known(text)
                    {
                        missing.push(format!("{}: {text}", path.display()));
                    }
                }
            }
        }
    }
    missing.sort();
    missing.dedup();

    (missing, checked)
}
