use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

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

/// "  Projeto Novo " → `projeto-novo`: trimmed, lowercase, without accents, spaces as `-`.
pub fn normalize_name(raw: &str) -> String {
    let unaccented: String = raw
        .trim()
        .to_lowercase()
        .nfd()
        .filter(|char| !is_combining_mark(*char))
        .collect();

    unaccented.split_whitespace().collect::<Vec<_>>().join("-")
}

/// 1–80 characters matching `^[a-z0-9]+(-[a-z0-9]+)*$`.
pub fn is_valid_name(name: &str) -> bool {
    name.len() <= 80
        && name.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}
