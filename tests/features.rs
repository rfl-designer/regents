use app::features::Features;
use laravel::config::Env;
use laravel::testing::prelude::*;

#[test]
fn the_workspace_flag_is_off_by_default() {
    let env = Env::from_iter::<[(&str, &str); 0]>([]);

    assert!(!Features::from_env(&env).workspace);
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
