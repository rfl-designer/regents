use app::actions::workspaces::create_workspace;
use app::models::{
    Agent, AgentChannelParticipant, Channel, Device, DeviceGrant, Member, MemberRole, Routine, Run, RunStatus, User,
    Workspace,
};
use laravel::db;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

/// A `Workspace` of one `Owner`, with its default `Channel` and one `Device` with a `DeviceGrant`. The `Device` is `Offline`.
pub struct World {
    pub owner: User,
    pub member: Member,
    pub workspace: Workspace,
    pub general: Channel,
    pub device: Device,
    pub grant: DeviceGrant,
}

pub async fn world() -> laravel::Result<World> {
    let owner = User::factory().state(|user, _| user.name("Ana")).create().await?;
    let workspace = db::transaction(async |tx| create_workspace(tx, &owner, "Orquestra").await).await?;
    let member = Member::query()
        .filter(Member::workspace_id.eq(workspace.id) & Member::user_id.eq(owner.id))
        .first_or_fail()
        .await?;
    let general = Channel::find_or_fail(workspace.default_channel_id.expect("a default channel")).await?;
    let device = Device::factory()
        .for_(Device::user, &owner)
        .state(|device, _| device.name("mac-da-ana"))
        .create()
        .await?;
    let grant = DeviceGrant::factory()
        .for_(DeviceGrant::device, &device)
        .for_(DeviceGrant::workspace, &workspace)
        .with_folders(&["/r"])
        .create()
        .await?;

    Ok(World {
        owner,
        member,
        workspace,
        general,
        device,
        grant,
    })
}

impl World {
    /// An active `Agent` of the `Workspace` that is already in `general`.
    pub async fn agent(&self, name: &'static str, root: &'static str) -> laravel::Result<Agent> {
        let agent = self.agent_outside(name, root).await?;
        self.enroll(&self.general, &agent).await?;

        Ok(agent)
    }

    pub async fn agent_outside(&self, name: &'static str, root: &'static str) -> laravel::Result<Agent> {
        Agent::factory()
            .for_(Agent::workspace, &self.workspace)
            .for_(Agent::device_grant, &self.grant)
            .state(move |agent, _| agent.name(name).root(root))
            .create()
            .await
    }

    /// The `Maestro` of the `Workspace`, as `create_workspace` made it: without a `Device`.
    pub async fn maestro(&self) -> laravel::Result<Agent> {
        app::actions::maestro::of_workspace(self.workspace.id).await
    }

    /// The `Maestro` bound to `grant` with the root `/work`, written straight to the database.
    pub async fn bind_maestro(&self) -> laravel::Result<Agent> {
        let mut maestro = self.maestro().await?;
        laravel::model::update!(maestro {
            device_grant_id: Some(self.grant.id),
            root: "/work",
        })
        .await?;

        Ok(maestro)
    }

    pub async fn enroll(&self, channel: &Channel, agent: &Agent) -> laravel::Result<()> {
        create!(AgentChannelParticipant {
            channel_id: channel.id,
            agent_id: agent.id,
        })
        .await?;

        Ok(())
    }

    /// A `Routine` of `agent` in `general` that every day at 09:00 (São Paulo) says `instruction`. It is due since a minute.
    pub async fn routine(&self, agent: &Agent, instruction: &str) -> laravel::Result<Routine> {
        create!(Routine {
            workspace_id: self.workspace.id,
            name: "Resumo da manhã",
            instruction: instruction,
            agent_id: agent.id,
            channel_id: self.general.id,
            cron: "0 9 * * *",
            creator_member_id: self.member.id,
            next_at: laravel::now().timestamp() - 1.minutes(),
        })
        .await
    }

    pub async fn channel(&self) -> laravel::Result<Channel> {
        let channel = Channel::factory()
            .for_(Channel::workspace, &self.workspace)
            .create()
            .await?;
        db::transaction(async |tx| app::actions::channels::join_channel(tx, &self.member, &channel).await).await?;

        Ok(channel)
    }

    /// A `Member` of the `Workspace` who participates in `general`, and one who doesn't.
    pub async fn other_members(&self) -> laravel::Result<(User, User)> {
        let inside = Member::factory()
            .for_(Member::workspace, &self.workspace)
            .state(|member, _| member.role(MemberRole::Member))
            .create()
            .await?;
        db::transaction(async |tx| app::actions::channels::join_channel(tx, &inside, &self.general).await).await?;
        let outside = Member::factory()
            .for_(Member::workspace, &self.workspace)
            .state(|member, _| member.role(MemberRole::Member))
            .create()
            .await?;

        Ok((
            User::find_or_fail(inside.user_id).await?,
            User::find_or_fail(outside.user_id).await?,
        ))
    }

    pub fn channel_url(&self, channel: &Channel) -> String {
        format!("/workspaces/{}/channels/{}", self.workspace.id, channel.id)
    }

    pub async fn say(&self, app: &Application, channel: &Channel, body: &str) -> TestResponse {
        self.say_as(app, &self.owner, channel, body, laravel::str::uuid()).await
    }

    pub async fn say_as(
        &self,
        app: &Application,
        user: &User,
        channel: &Channel,
        body: &str,
        client_id: laravel::str::Uuid,
    ) -> TestResponse {
        app.post(format!("{}/messages", self.channel_url(channel)))
            .acting_as(user)
            .json(json!({ "body": body, "client_id": client_id }))
            .await
    }
}

pub async fn runs_of(agent: &Agent) -> laravel::Result<Vec<Run>> {
    Run::query()
        .filter(Run::agent_id.eq(agent.id))
        .order_by(Run::id)
        .get()
        .await
}

pub async fn run_count(status: RunStatus) -> laravel::Result<u64> {
    Run::query().filter(Run::status.eq(status)).count().await
}
