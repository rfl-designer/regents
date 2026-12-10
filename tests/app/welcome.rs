use laravel::testing::prelude::*;

#[laravel::test(app = app::testing::without_workspace)]
async fn the_welcome_page_renders(app: Application) {
    app.get("/").await.assert_ok();
}
