//! The configuration of a `Board`. Every change holds the lock of the `Channel`, the same one that moves its `Task`s.

use laravel::db;
use laravel::model::{create, update};

use crate::actions::messages::lock;
use crate::actions::runs::{stop_for_task, stop_in_daemons};
use crate::actions::tasks::publish;
use crate::models::{AgentChannelParticipant, Board, BoardColumn, Channel, ColumnKind, RunCause, Task};

const COLUMN_LIMIT: u64 = 20;
const INTERACTIVE_PLAN: &str = "InteractivePlan";

#[derive(Debug, thiserror::Error)]
pub enum BoardError {
    #[error("Já existe uma coluna com este nome.")]
    NameTaken,
    #[error("Escolha um Agent convidado para este canal.")]
    AgentOutside,
    #[error("O destino precisa ser outra coluna deste Board.")]
    BadDestination,
    #[error("Mova as Tasks desta coluna antes de removê-la.")]
    HasTasks,
    #[error("O Board precisa de pelo menos uma coluna.")]
    LastColumn,
    #[error("Um Board tem no máximo 20 colunas.")]
    TooManyColumns,
    #[error("A esteira pronta é para um Board que ainda não tem essas colunas.")]
    LineTaken,
    #[error("O InteractivePlan é fixo: ele fica na primeira posição, com este nome e este tipo.")]
    FixedColumn,
    #[error("{0}")]
    Database(laravel::Error),
}

// `laravel::Error` isn't a `std::error::Error`, so thiserror's `#[from]` can't derive this.
impl From<laravel::Error> for BoardError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

pub struct ColumnInput {
    pub name: String,
    pub kind: ColumnKind,
    pub agent_id: Option<i64>,
    pub instruction: Option<String>,
    pub next_column_id: Option<i64>,
    /// The place in the `Board`, from 0. `None` keeps it, and puts a new `Column` before the last one.
    pub position: Option<i32>,
    /// A `Column` whose destination becomes this one.
    pub after_column_id: Option<i64>,
}

/// The `Board` of `channel`, created with InteractivePlan, Backlog and Done by the first call.
pub async fn create_board(channel: &Channel) -> laravel::Result<Board> {
    db::transaction(async |_| {
        let channel = lock(channel.id).await?;
        if let Some(board) = Board::query().filter(Board::channel_id.eq(channel.id)).first().await? {
            return Ok(board);
        }
        let board = create!(Board { channel_id: channel.id }).await?;
        let mut plan = create!(BoardColumn {
            board_id: board.id,
            name: INTERACTIVE_PLAN,
            kind: ColumnKind::InteractivePlan,
            position: 0,
        })
        .await?;
        let mut backlog = None;
        for (position, name) in [(1, "Backlog"), (2, "Done")] {
            let column = create!(BoardColumn {
                board_id: board.id,
                name: name,
                kind: ColumnKind::Passive,
                position: position,
            })
            .await?;
            backlog.get_or_insert(column.id);
        }
        update!(plan {
            next_column_id: backlog
        })
        .await?;
        publish(&channel).await?;

        Ok(board)
    })
    .await
}

pub async fn set_limit(channel: &Channel, board: &Board, limit: i32) -> laravel::Result<()> {
    db::transaction(async |_| {
        let channel = lock(channel.id).await?;
        let mut board = Board::find_or_fail(board.id).await?;
        update!(board { handoff_limit: limit }).await?;
        publish(&channel).await
    })
    .await
}

/// Creates a `Column`, or changes `current`.
pub async fn save_column(
    channel: &Channel,
    board: &Board,
    current: Option<&BoardColumn>,
    input: ColumnInput,
) -> Result<(), BoardError> {
    db::transaction(async |tx| {
        let channel = lock(channel.id).await?;
        let mut columns = columns_of(board.id).await?;
        let own_id = current.map(|column| column.id);
        let name = input.name.trim().to_owned();
        let plan_id = columns
            .iter()
            .find(|column| column.kind == ColumnKind::InteractivePlan)
            .map(|column| column.id);
        let fixed = match current {
            Some(column) if column.kind == ColumnKind::InteractivePlan => {
                name != column.name
                    || input.kind != ColumnKind::InteractivePlan
                    || input.position.is_some_and(|position| position != 0)
            }
            _ => input.kind == ColumnKind::InteractivePlan || (plan_id.is_some() && input.position == Some(0)),
        };
        if fixed {
            return Ok(Err(BoardError::FixedColumn));
        }
        if columns
            .iter()
            .any(|column| Some(column.id) != own_id && column.name.to_lowercase() == name.to_lowercase())
        {
            return Ok(Err(BoardError::NameTaken));
        }
        let agent_id = match (input.kind, input.agent_id) {
            (ColumnKind::Passive | ColumnKind::Review, _) => None,
            (ColumnKind::InteractivePlan, None) => None,
            (ColumnKind::Agent | ColumnKind::InteractivePlan, Some(id))
                if AgentChannelParticipant::query()
                    .filter(
                        AgentChannelParticipant::channel_id.eq(channel.id) & AgentChannelParticipant::agent_id.eq(id),
                    )
                    .exists()
                    .await? =>
            {
                Some(id)
            }
            (ColumnKind::Agent | ColumnKind::InteractivePlan, _) => return Ok(Err(BoardError::AgentOutside)),
        };
        let next = match input.kind {
            ColumnKind::Passive => None,
            _ => input.next_column_id,
        };
        // Only a `Member` puts a `Task` in the InteractivePlan, so no `Column` hands a `Task` to it.
        if next.is_some_and(|next| {
            Some(next) == own_id || Some(next) == plan_id || !columns.iter().any(|column| column.id == next)
        }) {
            return Ok(Err(BoardError::BadDestination));
        }
        let instruction = input
            .instruction
            .filter(|text| input.kind.runs_agent() && !text.trim().is_empty());

        let mut column = match own_id {
            Some(id) => columns.remove(
                columns
                    .iter()
                    .position(|column| column.id == id)
                    .expect("of this Board"),
            ),
            None if columns.iter().filter(|column| Some(column.id) != plan_id).count() as u64 >= COLUMN_LIMIT => {
                return Ok(Err(BoardError::TooManyColumns));
            }
            None => {
                create!(BoardColumn {
                    board_id: board.id,
                    name: name.as_str(),
                    kind: input.kind,
                    position: columns.len() as i32,
                })
                .await?
            }
        };
        // Whoever was working here no longer answers for the stage: stop them instead of discarding their result later.
        if own_id.is_some() && (column.kind != input.kind || column.agent_id != agent_id) {
            for task in Task::query()
                .filter(Task::column_id.eq(column.id))
                .order_by(Task::id)
                .get()
                .await?
            {
                lock(task.channel_id).await?;
                let stopped = stop_for_task(task.channel_id, RunCause::ColumnChanged).await?;
                stop_in_daemons(tx, &stopped).await?;
            }
        }
        update!(column {
            name: name,
            kind: input.kind,
            agent_id: agent_id,
            instruction: instruction,
            next_column_id: next,
        })
        .await?;
        let default = match own_id {
            Some(_) => column.position,
            None => columns.len() as i32 - 1,
        };
        let first = i32::from(plan_id.is_some_and(|id| Some(id) != own_id));
        let place = input.position.unwrap_or(default).clamp(first, columns.len() as i32) as usize;
        if let Some(before) = columns
            .iter_mut()
            .find(|other| Some(other.id) == input.after_column_id && other.kind != ColumnKind::Passive)
        {
            update!(before {
                next_column_id: column.id
            })
            .await?;
        }
        columns.insert(place, column);
        renumber(columns).await?;
        publish(&channel).await?;

        Ok(Ok(()))
    })
    .await?
}

const IMPLEMENT: &str = "Implementação";
const REVIEW: &str = "Revisão";
const APPROVAL: &str = "Aprovação";

/// The ready line before the last `Column`: an implementer, a reviewer and the approval of a person, chained.
pub async fn create_line(
    channel: &Channel,
    board: &Board,
    implementer_id: i64,
    reviewer_id: i64,
) -> Result<(), BoardError> {
    db::transaction(async |_| {
        // Every refusal comes before the first write: a refusal commits the transaction.
        let channel = lock(channel.id).await?;
        let columns = columns_of(board.id).await?;
        if columns.iter().any(|column| {
            !matches!(column.kind, ColumnKind::Passive | ColumnKind::InteractivePlan)
                || [IMPLEMENT, REVIEW, APPROVAL].contains(&&*column.name)
        }) {
            return Ok(Err(BoardError::LineTaken));
        }
        for agent_id in [implementer_id, reviewer_id] {
            let invited = AgentChannelParticipant::query()
                .filter(
                    AgentChannelParticipant::channel_id.eq(channel.id)
                        & AgentChannelParticipant::agent_id.eq(agent_id),
                )
                .exists()
                .await?;
            if !invited {
                return Ok(Err(BoardError::AgentOutside));
            }
        }
        let Some(mut next) = columns.last().map(|column| column.id) else {
            return Ok(Err(BoardError::LastColumn));
        };
        // From the end, so each `Column` already has its destination.
        for (name, kind, agent_id, instruction) in [
            (APPROVAL, ColumnKind::Review, None, None),
            (
                REVIEW,
                ColumnKind::Agent,
                Some(reviewer_id),
                Some("Confira se o que foi feito atende à Task, lendo com as ferramentas de arquivo; rode um comando só se for preciso. Se atender, conclua a etapa; se não, rejeite com o motivo."),
            ),
            (
                IMPLEMENT,
                ColumnKind::Agent,
                Some(implementer_id),
                Some("Faça o que a Task pede. Para ler e escrever, prefira as ferramentas de arquivo a comandos. Ao terminar, conclua a etapa com um resumo curto."),
            ),
        ] {
            let input = ColumnInput {
                name: name.to_owned(),
                kind,
                agent_id,
                instruction: instruction.map(str::to_owned),
                next_column_id: Some(next),
                position: Some(columns.len() as i32 - 1),
                after_column_id: None,
            };
            if let Err(refusal) = save_column(&channel, board, None, input).await {
                return Err(laravel::Error::msg(refusal.to_string()));
            }
            next = BoardColumn::query()
                .filter(BoardColumn::board_id.eq(board.id) & BoardColumn::name.eq(name))
                .first_or_fail()
                .await?
                .id;
        }

        Ok(Ok(()))
    })
    .await?
}

pub async fn remove_column(channel: &Channel, column: &BoardColumn) -> Result<(), BoardError> {
    db::transaction(async |_| {
        let channel = lock(channel.id).await?;
        if column.kind == ColumnKind::InteractivePlan {
            return Ok(Err(BoardError::FixedColumn));
        }
        if Task::query().filter(Task::column_id.eq(column.id)).exists().await? {
            return Ok(Err(BoardError::HasTasks));
        }
        let mut columns = columns_of(column.board_id).await?;
        // The InteractivePlan never is the last `Column`: the last one removes the TaskWorktree on entry.
        if columns
            .iter()
            .filter(|other| other.kind != ColumnKind::InteractivePlan)
            .count()
            == 1
        {
            return Ok(Err(BoardError::LastColumn));
        }
        columns.retain(|other| other.id != column.id);
        BoardColumn::query()
            .filter(BoardColumn::id.eq(column.id))
            .delete()
            .await?;
        renumber(columns).await?;
        publish(&channel).await?;

        Ok(Ok(()))
    })
    .await?
}

/// Gives every `Board` without one the InteractivePlan at position 0, handing on to the `Column` that was first.
pub async fn add_interactive_plan_to_every_board() -> laravel::Result<()> {
    db::transaction(async |_| {
        for board in Board::query().order_by(Board::id).get().await? {
            let columns = columns_of(board.id).await?;
            if columns.iter().any(|column| column.kind == ColumnKind::InteractivePlan) {
                continue;
            }
            let first = columns.first().map(|column| column.id);
            let taken: Vec<String> = columns.iter().map(|column| column.name.to_lowercase()).collect();
            let old_name = (1..)
                .map(|at| match at {
                    1 => format!("{INTERACTIVE_PLAN} (antiga)"),
                    _ => format!("{INTERACTIVE_PLAN} (antiga {at})"),
                })
                .find(|name| !taken.contains(&name.to_lowercase()))
                .expect("a free name");
            for mut column in columns {
                let name = match column.name.to_lowercase() == INTERACTIVE_PLAN.to_lowercase() {
                    true => old_name.clone(),
                    false => column.name.clone(),
                };
                let position = column.position + 1;
                update!(column {
                    name: name,
                    position: position
                })
                .await?;
            }
            create!(BoardColumn {
                board_id: board.id,
                name: INTERACTIVE_PLAN,
                kind: ColumnKind::InteractivePlan,
                position: 0,
                next_column_id: first,
            })
            .await?;
        }

        Ok(())
    })
    .await
}

pub(crate) async fn columns_of(board_id: i64) -> laravel::Result<Vec<BoardColumn>> {
    BoardColumn::query()
        .filter(BoardColumn::board_id.eq(board_id))
        .order_by(BoardColumn::position)
        .order_by(BoardColumn::id)
        .get()
        .await
}

async fn renumber(columns: Vec<BoardColumn>) -> laravel::Result<()> {
    for (position, mut column) in columns.into_iter().enumerate() {
        let position = position as i32;
        if column.position != position {
            update!(column { position: position }).await?;
        }
    }

    Ok(())
}
