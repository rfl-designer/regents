use laravel::config::filesystems::{Filesystems, LocalDisk};
use laravel::config::{self, Env};

/// Where the bytes of the `Attachment`s live: the volume in Docker, a folder elsewhere.
#[config::section]
fn filesystems(env: &Env) -> Filesystems {
    let mut filesystems = Filesystems::from_env(env);
    let path = env
        .get::<String>("ATTACHMENTS_PATH")
        .unwrap_or_else(|| "storage/app/attachments".to_owned());
    filesystems.add_disk("attachments", LocalDisk::new(path));

    filesystems
}
