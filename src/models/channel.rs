use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{Member, Workspace};

#[model]
pub struct Channel {
    pub id: i64,
    pub workspace_id: i64,
    pub name: String,
    pub visibility: ChannelVisibility,
    #[default]
    pub last_sequence: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub workspace: BelongsTo<Workspace>,
    #[has_many]
    pub participants: HasMany<ChannelParticipant>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum ChannelVisibility {
    Public,
    Private,
}

#[model]
pub struct ChannelParticipant {
    pub id: i64,
    pub channel_id: i64,
    pub member_id: i64,
    pub created_at: Timestamp,

    #[belongs_to]
    pub channel: BelongsTo<Channel>,
    #[belongs_to]
    pub member: BelongsTo<Member>,
}

#[factory(Channel)]
pub struct ChannelFactory;

impl ChannelFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Channel> {
        create!(Channel {
            workspace: Workspace::factory(),
            name: fake.unique().slug(),
            visibility: ChannelVisibility::Public,
        })
    }

    pub fn private(self) -> Self {
        self.state(|channel, _| channel.visibility(ChannelVisibility::Private))
    }
}
