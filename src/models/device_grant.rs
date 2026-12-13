use laravel::db::Json;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{AutonomyLevel, BudgetWindow, Device, Workspace};

#[model]
pub struct DeviceGrant {
    pub id: i64,
    pub device_id: i64,
    pub workspace_id: i64,
    pub folders: Json<Vec<String>>,
    #[default]
    pub autonomy_cap: AutonomyLevel,
    #[default]
    pub approvals_locked: bool,
    pub budget_tokens: Option<i64>,
    pub budget_window: Option<BudgetWindow>,
    pub run_cap: Option<i32>,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub device: BelongsTo<Device>,
    #[belongs_to]
    pub workspace: BelongsTo<Workspace>,
}

#[factory(DeviceGrant)]
pub struct DeviceGrantFactory;

impl DeviceGrantFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<DeviceGrant> {
        create!(DeviceGrant {
            device: Device::factory(),
            workspace: Workspace::factory(),
            folders: Json(vec!["/work".to_owned()]),
        })
    }

    pub fn with_folders(self, folders: &[&str]) -> Self {
        let folders = Json(folders.iter().map(|folder| (*folder).to_owned()).collect::<Vec<_>>());
        self.state(move |grant, _| grant.folders(folders.clone()))
    }
}
