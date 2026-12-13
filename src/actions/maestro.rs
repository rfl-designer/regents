//! The `Maestro`: the one system `Agent` of each `Workspace` (Spec #153, ADR 0016).

use laravel::db::{self, AnyTransaction};
use laravel::model::create;

use crate::actions::agents::audited_fields;
use crate::actions::audit_events::{self, Actor, HOST_CLI, Subject};
use crate::models::{Agent, AgentCli, AgentColor, AgentEyes, AgentShape, AuditSubject, AutonomyLevel, Kit, Workspace};

pub const MAESTRO_NAME: &str = "maestro";
pub const MAESTRO_DESCRIPTION: &str = "Chief of Staff do Workspace: organiza Channels, Boards, Routines e Agents.";
pub const DEFAULT_INSTRUCTIONS: &str = "Você é o maestro, o Chief of Staff deste Workspace. Você ajuda os Members a \
organizar o trabalho: cria Channels, Boards, Columns e Routines, convida Agents e Members, move Tasks, cria Agents e \
mantém a Wiki em ordem.

- Você age sempre em nome de quem pediu. Se uma ferramenta recusar, explique o motivo e diga quem pode fazer a ação.
- Antes de criar algo, confirme o nome e o lugar com quem pediu, se o pedido não for claro. Antes de criar uma \
Routine, confira se uma igual já existe.
- Depois de cada ação, diga em uma frase o que mudou.
- Não grave na sua memória conteúdo de Channels privados.
- Você atende o Workspace inteiro, um pedido por vez. Faça trabalhos curtos. Para um trabalho longo, proponha criar \
ou usar outro Agent.
- Responda em frases curtas, na língua de quem pediu.";

/// The refusals of the screen: the `Maestro` stays for the life of the `Workspace`, in every `Channel`.
pub const NOT_ARCHIVED: &str = "O maestro não pode ser arquivado.";
pub const STAYS_IN_CHANNELS: &str = "O maestro não sai dos Channels.";

/// The reserved kit of the `Maestro`. Nobody picks or sees it as a kit: the screen draws the mark of Regents for the
/// `maestro` shape, which only the `Maestro` has, so it never takes the kit of another `Agent`.
pub const MAESTRO_KIT: Kit = Kit {
    shape: AgentShape::Maestro,
    color: AgentColor::Pink,
    eyes: AgentEyes::Grain,
};

#[derive(Debug, thiserror::Error)]
pub enum MaestroError {
    #[error(
        "The workspace {workspace_name} (id {workspace_id}) already has an Agent named maestro (id {agent_id}). Rename that Agent, then run the migration again."
    )]
    NameTaken {
        workspace_id: i64,
        workspace_name: String,
        agent_id: i64,
    },
    #[error("{0}")]
    Database(laravel::Error),
}

// `laravel::Error` isn't a `std::error::Error`, so thiserror's `#[from]` can't derive this.
impl From<laravel::Error> for MaestroError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

/// `maestro` names only the `Maestro`: no `Member` creates or renames another `Agent` to it.
pub(crate) fn is_reserved(name: &str) -> bool {
    name == MAESTRO_NAME
}

/// Creates the `Maestro` of the `Workspace` when it has none, and puts it in every `Channel` of the `Workspace`, public
/// and private, never in a `DirectMessage` or a `Thread`. A second call creates nothing and only adds the `Channel`s it
/// misses. An `Agent` named `maestro` that is not the `Maestro`, archived or not, stops it before it writes anything.
pub async fn ensure_maestro(
    tx: &mut AnyTransaction<'_>,
    workspace: &Workspace,
    actor: Actor<'_>,
) -> Result<Agent, MaestroError> {
    let workspace = Workspace::query()
        .filter(Workspace::id.eq(workspace.id))
        .lock_for_update()
        .first_or_fail()
        .await?;
    let named = Agent::query()
        .filter(Agent::workspace_id.eq(workspace.id) & Agent::name.eq(MAESTRO_NAME))
        .first()
        .await?;
    let maestro = match named {
        Some(agent) if !agent.is_maestro => {
            return Err(MaestroError::NameTaken {
                workspace_id: workspace.id,
                workspace_name: workspace.name.clone(),
                agent_id: agent.id,
            });
        }
        Some(maestro) => maestro,
        None => {
            let maestro = create!(Agent {
                workspace_id: workspace.id,
                device_grant_id: None::<i64>,
                name: MAESTRO_NAME,
                description: Some(MAESTRO_DESCRIPTION.to_owned()),
                instructions: Some(DEFAULT_INSTRUCTIONS.to_owned()),
                instructions_revision: 1,
                cli: AgentCli::Claude,
                root: "",
                autonomy: AutonomyLevel::Supervised,
                kit_shape: MAESTRO_KIT.shape,
                kit_color: MAESTRO_KIT.color,
                kit_eyes: MAESTRO_KIT.eyes,
                is_maestro: true,
            })
            .await?;
            audit_events::created(
                actor,
                Subject::new(Some(workspace.id), AuditSubject::Agent, maestro.id, &maestro.name),
                audited_fields(&maestro),
            )
            .await?;

            maestro
        }
    };
    let (workspace_id, maestro_id, now) = (workspace.id, maestro.id, laravel::now());
    db::query!(
        tx,
        "INSERT INTO agent_channel_participants (channel_id, agent_id, created_at)
         SELECT id, {maestro_id}, {now} FROM channels WHERE workspace_id = {workspace_id} AND kind = 'channel'
         ON CONFLICT (channel_id, agent_id) DO NOTHING"
    )
    .insert()
    .await?;

    Ok(maestro)
}

/// The `Maestro` of the `Workspace`. Every `Workspace` has one since the data migration.
pub async fn of_workspace(workspace_id: i64) -> laravel::Result<Agent> {
    Agent::query()
        .filter(Agent::workspace_id.eq(workspace_id) & Agent::is_maestro.eq(true))
        .first_or_fail()
        .await
}

/// The data migration `2026_12_24_000002`: a `Maestro` for each `Workspace` that has none, in every `Channel`, with an
/// `AuditEvent` signed by the host CLI. All `Workspace`s or none: an `Agent` named `maestro` that is not the `Maestro`
/// fails the migration with [`MaestroError::NameTaken`] before anything is written. Raw SQL, so that it keeps doing
/// what it did when it ran, whatever the models become.
pub async fn create_every_maestro(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    let taken = db::query!(
        tx,
        "SELECT a.id, w.id, w.name FROM agents a JOIN workspaces w ON w.id = a.workspace_id
         WHERE a.name = 'maestro' AND NOT a.is_maestro
         ORDER BY w.id, a.id LIMIT 1"
    )
    .select_one_as::<(i64, i64, String)>()
    .await?;
    if let Some((agent_id, workspace_id, workspace_name)) = taken {
        let error = MaestroError::NameTaken {
            workspace_id,
            workspace_name,
            agent_id,
        };
        return Err(laravel::Error::msg(error.to_string()));
    }

    let (description, instructions, host_cli, now) =
        (MAESTRO_DESCRIPTION, DEFAULT_INSTRUCTIONS, HOST_CLI, laravel::now());
    let created: Vec<i64> = db::query!(
        tx,
        "INSERT INTO agents (workspace_id, device_grant_id, name, description, instructions, instructions_revision, cli,
                             model, root, autonomy, kit_shape, kit_color, kit_eyes, is_maestro, created_at, updated_at)
         SELECT w.id, NULL, 'maestro', {description}, {instructions}, 1, 'claude', NULL, '', 'supervised', 'maestro',
                'pink', 'grain', true, {now}, {now}
         FROM workspaces w
         WHERE NOT EXISTS (SELECT 1 FROM agents a WHERE a.workspace_id = w.id AND a.is_maestro)
         ORDER BY w.id
         RETURNING id"
    )
    .insert_returning_all_as::<i64>()
    .await?;
    if !created.is_empty() {
        db::query!(
        tx,
        "INSERT INTO audit_events (workspace_id, user_id, user_name, subject_type, subject_id, subject_name, action,
                                   before, after, created_at)
         SELECT a.workspace_id, NULL, {host_cli}, 'agent', a.id, a.name, 'created', NULL,
                jsonb_build_object('name', a.name, 'description', a.description, 'instructions', a.instructions,
                                   'cli', a.cli, 'model', a.model, 'root', a.root, 'autonomy', a.autonomy),
                {now}
         FROM agents a WHERE a.id IN ({...created})"
        )
        .insert()
        .await?;
    }
    db::query!(
        tx,
        "INSERT INTO agent_channel_participants (channel_id, agent_id, created_at)
         SELECT c.id, a.id, {now} FROM channels c JOIN agents a ON a.workspace_id = c.workspace_id AND a.is_maestro
         WHERE c.kind = 'channel'
         ON CONFLICT (channel_id, agent_id) DO NOTHING"
    )
    .insert()
    .await?;

    Ok(())
}
