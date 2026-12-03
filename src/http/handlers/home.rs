use laravel::prelude::*;

pub async fn show() -> Redirect {
    Redirect::to("/workspaces/create")
}
