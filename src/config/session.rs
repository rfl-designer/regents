use laravel::config::session::Session;
use laravel::config::{self, Env};

#[config::section]
fn session(env: &Env) -> Session {
    Session {
        expire_on_close: true,
        ..Session::from_env(env)
    }
}
