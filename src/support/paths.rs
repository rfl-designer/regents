/// `raw` as an absolute path with no `.` or `..` component, no `//` and no trailing `/` (the root `/` itself is fine).
pub fn normalize_absolute(raw: &str) -> Option<String> {
    let path = raw.trim();
    let components = path.strip_prefix('/')?;
    let clean = !path.chars().any(char::is_control)
        && (components.is_empty()
            || components
                .split('/')
                .all(|component| !matches!(component, "" | "." | "..")));

    clean.then(|| path.to_owned())
}

/// Whether `path` is `ancestor` or below it, comparing whole components: `/a/b` contains `/a/b/c`, not `/a/bc`.
/// Both paths must come from `normalize_absolute`.
pub fn contains(ancestor: &str, path: &str) -> bool {
    ancestor == "/" || path == ancestor || path.strip_prefix(ancestor).is_some_and(|rest| rest.starts_with('/'))
}

pub fn overlaps(a: &str, b: &str) -> bool {
    contains(a, b) || contains(b, a)
}
