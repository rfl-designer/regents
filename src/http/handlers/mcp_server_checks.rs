use laravel::prelude::*;

use crate::actions::mcp_servers::refresh;
use crate::http::current_member::CurrentMember;
use crate::http::handlers::mcp_servers::{own, redirect};

/// Reads the tools of the server again.
pub async fn store(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Redirect> {
    refresh(&mut own(&current, id).await?).await?;

    Ok(redirect(&current))
}
