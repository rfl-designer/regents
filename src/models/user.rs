use laravel::auth::{Authenticatable, RememberToken};
use laravel::hash::PasswordHash;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{DoNotDisturb, Member, Recurring, Weekdays, Workspace};

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub email_verified_at: Option<Timestamp>,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    pub last_workspace_id: Option<i64>,
    pub timezone: Option<String>,
    /// The language the `User` reads Regents in; `None` until they choose or the browser says.
    pub locale: Option<Locale>,
    #[default]
    pub hide_preview: bool,
    pub dnd_until: Option<Timestamp>,
    pub dnd_from: Option<i32>,
    pub dnd_to: Option<i32>,
    #[default]
    pub dnd_days: i32,
    /// The Tailscale login that signs this `User` in: they linked it themselves.
    #[serde(skip)]
    pub tailscale_login: Option<String>,
    /// The host CLI took the password, the link and the `Device`s of this `User` away.
    pub disabled_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// The languages of the interface. The domain terms (`Agent`, `Run`, `Channel`...) stay as they are in both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
pub enum Locale {
    #[default]
    #[serde(rename = "pt-BR")]
    PtBr,
    #[serde(rename = "en")]
    En,
}

impl Locale {
    pub fn tag(self) -> &'static str {
        match self {
            Self::PtBr => "pt-BR",
            Self::En => "en",
        }
    }
}

impl User {
    /// What the `User` reads: their choice, else Portuguese.
    pub fn language(&self) -> Locale {
        self.locale.unwrap_or_default()
    }

    /// The zone of the `DoNotDisturb`: the one the `User` chose, else the first `Workspace` they joined.
    pub async fn effective_timezone(&self) -> laravel::Result<String> {
        if let Some(timezone) = &self.timezone {
            return Ok(timezone.clone());
        }
        let first = Workspace::query()
            .has_where(
                Workspace::members,
                Member::user_id.eq(self.id) & Member::removed_at.is_null(),
            )
            .order_by(Workspace::id)
            .first()
            .await?;

        Ok(first.map_or_else(|| "UTC".to_owned(), |workspace| workspace.timezone))
    }

    pub fn do_not_disturb(&self, timezone: String) -> DoNotDisturb {
        let recurring = match (self.dnd_from, self.dnd_to) {
            (Some(from), Some(to)) => Some(Recurring {
                from,
                to,
                days: Weekdays(self.dnd_days as u8),
            }),
            _ => None,
        };

        DoNotDisturb {
            manual_until: self.dnd_until,
            recurring,
            timezone,
        }
    }
}

#[factory(User)]
pub struct UserFactory;

impl UserFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<User> {
        create!(User {
            name: fake.name(),
            email: fake.unique().email(),
            email_verified_at: laravel::now(),
            password: "password",
        })
    }

    pub fn unverified(self) -> Self {
        self.state(|user, _| user.email_verified_at(None::<Timestamp>))
    }
}
