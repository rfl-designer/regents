use laravel::model::{Faker, HasMany, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{Channel, Member};

#[model]
pub struct Workspace {
    pub id: i64,
    pub name: String,
    pub default_channel_id: Option<i64>,
    /// The IANA timezone where the calendar windows of a `Budget` turn.
    #[default]
    pub timezone: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many]
    pub channels: HasMany<Channel>,
    #[has_many]
    pub members: HasMany<Member>,
}

#[factory(Workspace)]
pub struct WorkspaceFactory;

impl WorkspaceFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Workspace> {
        create!(Workspace { name: fake.company() })
    }
}
