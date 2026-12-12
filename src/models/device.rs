use laravel::db::Json;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use regents_protocol::channel::Platform;
use regents_protocol::inventory::Inventory;
use serde::{Deserialize, Serialize};

use crate::models::User;
use crate::support::tokens::token_hash;

#[model]
pub struct Device {
    pub id: i64,
    pub user_id: i64,
    pub name: String,
    pub platform: DevicePlatform,
    #[default]
    pub state: DeviceState,
    #[default]
    pub outdated: bool,
    pub daemon_version: Option<String>,
    /// The `minor` of the protocol in the last `hello`; the major is always the server's.
    #[default]
    pub protocol_minor: i32,
    pub token_hash: Option<String>,
    #[default]
    pub roots: Json<Vec<String>>,
    pub inventory: Option<Json<Inventory>>,
    pub last_connected_at: Option<Timestamp>,
    pub offline_since: Option<Timestamp>,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl Device {
    /// The daemon speaks protocol 2.6 or more: it understands `task_id`, `session_root` and `worktree.remove`.
    pub fn knows_task_worktrees(&self) -> bool {
        self.protocol_minor >= 6
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum DevicePlatform {
    Macos,
    Linux,
}

impl From<DevicePlatform> for Platform {
    fn from(platform: DevicePlatform) -> Self {
        match platform {
            DevicePlatform::Macos => Platform::Macos,
            DevicePlatform::Linux => Platform::Linux,
        }
    }
}

impl TryFrom<Platform> for DevicePlatform {
    type Error = Platform;

    fn try_from(platform: Platform) -> Result<Self, Self::Error> {
        match platform {
            Platform::Macos => Ok(Self::Macos),
            Platform::Linux => Ok(Self::Linux),
            unknown => Err(unknown),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum DeviceState {
    Online,
    Offline,
    Revoked,
}

#[factory(Device)]
pub struct DeviceFactory;

impl DeviceFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Device> {
        create!(Device {
            user: User::factory(),
            name: fake.word(),
            platform: DevicePlatform::Macos,
        })
    }

    pub fn online(self) -> Self {
        self.state(|device, _| device.state(DeviceState::Online))
    }

    pub fn revoked(self) -> Self {
        self.state(|device, _| device.state(DeviceState::Revoked).revoked_at(laravel::now()))
    }

    pub fn with_token(self, token: &str) -> Self {
        let hash = token_hash(token);
        self.state(move |device, _| device.token_hash(hash.clone()))
    }

    pub fn with_roots(self, roots: &[&str]) -> Self {
        let roots = Json(roots.iter().map(|root| (*root).to_owned()).collect::<Vec<_>>());
        self.state(move |device, _| device.roots(roots.clone()))
    }
}
