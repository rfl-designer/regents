use app::features::Features;
use laravel::config::Env;
use laravel::testing::prelude::*;

#[test]
fn the_workspace_flag_is_on_by_default() {
    let env = Env::from_iter::<[(&str, &str); 0]>([]);

    assert!(Features::from_env(&env).workspace);
}

#[test]
fn the_push_actions_flag_is_on_by_default_and_reads_its_env() {
    assert!(Features::from_env(&Env::from_iter::<[(&str, &str); 0]>([])).push_actions);
    assert!(!Features::from_env(&Env::from_iter([("FEATURE_PUSH_ACTIONS", "false")])).push_actions);
}

#[laravel::test]
async fn tests_run_with_the_workspace_flag_on(_app: Application) {
    assert!(laravel::config().section::<Features>().workspace);
}

#[laravel::test(app = app::testing::without_workspace)]
async fn the_welcome_page_renders_with_the_workspace_flag_off(app: Application) {
    assert!(!laravel::config().section::<Features>().workspace);

    app.get("/").await.assert_ok();
    app.get("/workspaces").await.assert_not_found();
}

#[test]
fn the_dnd_summary_flag_is_on_by_default_and_reads_its_env() {
    assert!(Features::from_env(&Env::from_iter::<[(&str, &str); 0]>([])).dnd_summary);
    assert!(!Features::from_env(&Env::from_iter([("FEATURE_DND_SUMMARY", "false")])).dnd_summary);
}

#[test]
fn the_channel_files_and_recent_searches_flags_are_on_by_default_and_read_their_env() {
    let defaults = Features::from_env(&Env::from_iter::<[(&str, &str); 0]>([]));
    assert!(defaults.channel_files && defaults.recent_searches);
    let off = Features::from_env(&Env::from_iter([
        ("FEATURE_CHANNEL_FILES", "false"),
        ("FEATURE_RECENT_SEARCHES", "false"),
    ]));
    assert!(!off.channel_files && !off.recent_searches);
}

#[test]
fn the_run_copy_flag_is_on_by_default_and_reads_its_env() {
    assert!(Features::from_env(&Env::from_iter::<[(&str, &str); 0]>([])).run_copy);
    assert!(!Features::from_env(&Env::from_iter([("FEATURE_RUN_COPY", "false")])).run_copy);
}

#[test]
fn the_run_totals_flag_is_on_by_default_and_reads_its_env() {
    assert!(Features::from_env(&Env::from_iter::<[(&str, &str); 0]>([])).run_totals);
    assert!(!Features::from_env(&Env::from_iter([("FEATURE_RUN_TOTALS", "false")])).run_totals);
}

#[test]
fn the_audit_links_flag_is_on_by_default_and_reads_its_env() {
    assert!(Features::from_env(&Env::from_iter::<[(&str, &str); 0]>([])).audit_links);
    assert!(!Features::from_env(&Env::from_iter([("FEATURE_AUDIT_LINKS", "false")])).audit_links);
}
