use laravel::config::session::Session;
use laravel::config::{self, Env};

use crate::features::Features;

#[config::section]
fn session(env: &Env) -> Session {
    if !Features::from_env(env).workspace {
        return Session::from_env(env);
    }

    Session {
        expire_on_close: true,
        ..Session::from_env(env)
    }
}
