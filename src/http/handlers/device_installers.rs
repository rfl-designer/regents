use std::path::Path;

use laravel::prelude::*;

const INSTALLER: &str = include_str!("../../../device/install.sh");

/// The installer of the `regents-device`, with the address of this instance. The binaries are static files next to it.
pub async fn show() -> Response {
    (
        [("content-type", "text/x-shellscript; charset=utf-8")],
        INSTALLER.replace("__INSTANCE_URL__", laravel::config().app.url.trim_end_matches('/')),
    )
        .into_response()
}

/// What a person runs on the machine that becomes a `Device`. Only the Docker image carries the binaries, so a
/// development server can only pair a daemon built from the source.
pub fn command() -> String {
    let config = laravel::config();
    let url = config.app.url.trim_end_matches('/');
    if Path::new("public/device/SHA256SUMS").exists() {
        format!("curl -fsSL {url}/device/install.sh | sh")
    } else {
        format!("regents-device pair {url}")
    }
}
