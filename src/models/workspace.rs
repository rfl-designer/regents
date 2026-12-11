use laravel::db::Json;
use laravel::model::{Faker, HasMany, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{Channel, Member};

#[model]
pub struct Workspace {
    pub id: i64,
    pub name: String,
    pub default_channel_id: Option<i64>,
    /// The IANA timezone where the calendar windows of a `Budget` turn.
    #[default]
    pub timezone: String,
    /// The steps of the first-use guide that the `Owner` left for later.
    #[default]
    pub onboarding_deferred: Json<Vec<OnboardingStep>>,
    pub onboarding_hidden_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many]
    pub channels: HasMany<Channel>,
    #[has_many]
    pub members: HasMany<Member>,
}

/// The steps of the first-use guide, in its order. The first `User` and the `Workspace` exist before the guide does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum OnboardingStep {
    Vps,
    Device,
    Grant,
    Agent,
    Invitation,
    Run,
}

#[factory(Workspace)]
pub struct WorkspaceFactory;

impl WorkspaceFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Workspace> {
        create!(Workspace { name: fake.company() })
    }
}

/// Whether `name` is an IANA zone every browser can format dates with.
pub fn is_known_timezone(name: &str) -> bool {
    // `Etc/Unknown` is in the tz database, but no browser can format a date with it.
    name != "Etc/Unknown" && laravel::now().timestamp().in_tz(name).is_ok()
}
