use laravel::http::File;

/// The browser checks the worker on every load; `no-cache` makes each deploy reach it at once.
pub async fn show() -> File {
    File::new("public/sw.js").with_header("cache-control", "no-cache")
}
