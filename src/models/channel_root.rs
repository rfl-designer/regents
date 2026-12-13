use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{Channel, Device};

/// The folder where the `Runs` of a `Channel` start on one `Device`, in place of the root of each `Agent`.
#[model]
pub struct ChannelRoot {
    pub id: i64,
    pub channel_id: i64,
    pub device_id: i64,
    pub folder: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub channel: BelongsTo<Channel>,
    #[belongs_to]
    pub device: BelongsTo<Device>,
}

#[factory(ChannelRoot)]
pub struct ChannelRootFactory;

impl ChannelRootFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<ChannelRoot> {
        create!(ChannelRoot {
            channel: Channel::factory(),
            device: Device::factory(),
            folder: "/work",
        })
    }
}
