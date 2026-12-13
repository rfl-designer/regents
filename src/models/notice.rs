use laravel::time::{Dates as _, Timestamp};
use serde::{Deserialize, Serialize};

use crate::models::{BudgetScope, BudgetWindow, Exhaustion, InterviewStyle, Locale, window_end};

/// What Regents itself says to people in a `Message`: stored as the kind and its values, read in the language of the
/// reader. `Message.body` keeps the Portuguese text, which the search and the CLI read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Notice {
    /// A trigger that found the `Budget` exhausted: no `Run` started. `routine` names the `Routine` of a `Firing`.
    BudgetExhausted {
        agent: String,
        exhaustion: Exhaustion,
        routine: Option<String>,
    },
    /// A `Firing` that found the `DeviceGrant` of the `Agent` revoked.
    FiringRevoked {
        agent: String,
        routine: String,
    },
    TaskCreated {
        to: String,
    },
    TaskMoved {
        to: String,
    },
    TaskApproved {
        to: String,
    },
    TaskReturned {
        to: String,
        instruction: String,
    },
    /// An `Agent` finished its step. `note` is its own text and goes after the notice untranslated.
    TaskStepDone {
        to: String,
        note: String,
    },
    TaskStepReturned {
        to: String,
        note: String,
    },
    TaskPaused,
    TaskResumed,
    TaskMoreRound,
    /// The `Device` kept the `TaskWorktrees` of the `Task` that `kept` lists, instead of removing them.
    TaskWorktreeKept {
        device: String,
        kept: Vec<KeptItem>,
    },
    /// The `Device` could not update the `origin` before it made the `TaskWorktree`.
    TaskWorktreeStaleBase {
        device: String,
    },
    /// A trigger of the `Maestro` while it has no `Device`: no `Run` started.
    MaestroUnbound,
    /// A `Member` changed the `InterviewStyle` of the `Quadro`.
    PlanStyleChanged {
        style: InterviewStyle,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptItem {
    pub repository: String,
    pub why: KeptWhy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeptWhy {
    Dirty,
    Unpushed,
    Unchecked,
    Nested,
}

impl KeptItem {
    fn line(&self, pt: bool) -> String {
        let folder = &self.repository;
        match (self.why, pt) {
            (KeptWhy::Dirty, true) => format!("{folder}: há mudanças fora de commit."),
            (KeptWhy::Dirty, false) => format!("{folder}: there are uncommitted changes."),
            (KeptWhy::Unpushed, true) => format!("{folder}: há commits que não estão no origin."),
            (KeptWhy::Unpushed, false) => format!("{folder}: there are commits that are not on origin."),
            (KeptWhy::Unchecked, true) => format!("{folder}: não consegui checar o worktree."),
            (KeptWhy::Unchecked, false) => format!("{folder}: the worktree couldn't be checked."),
            (KeptWhy::Nested, true) => format!(
                "{folder}: tem submódulo ou um repositório dentro de pasta ignorada, e o Regents não os apaga. Confira e remova à mão."
            ),
            (KeptWhy::Nested, false) => format!(
                "{folder}: it has a submodule or a repository inside an ignored folder, and Regents does not delete them. Check and remove it by hand."
            ),
        }
    }
}

impl Notice {
    pub fn text(&self, locale: Locale) -> String {
        let pt = locale == Locale::PtBr;
        match self {
            Self::BudgetExhausted {
                agent,
                exhaustion,
                routine,
            } => {
                let back = when(exhaustion, locale);
                let (used, limit) = (thousands(exhaustion.used, locale), thousands(exhaustion.limit, locale));
                let window = window_word(exhaustion.window, locale);
                let device = exhaustion.scope == BudgetScope::DeviceGrant;
                let text = match pt {
                    true => format!(
                        "@{agent} não rodou: Budget {window}{} esgotado ({used} / {limit}) · volta {back}",
                        if device { " do Device" } else { "" },
                    ),
                    false => format!(
                        "@{agent} did not run: {window} {}Budget exhausted ({used} / {limit}) · back {back}",
                        if device { "Device " } else { "" },
                    ),
                };

                match routine {
                    Some(routine) => format!("{text} (Routine {routine})"),
                    None => text,
                }
            }
            Self::FiringRevoked { agent, routine } => match pt {
                true => format!("@{agent} não rodou: o acesso do Device foi revogado (Routine {routine})"),
                false => format!("@{agent} did not run: the Device access was revoked (Routine {routine})"),
            },
            Self::TaskCreated { to } => match pt {
                true => format!("Criou a Task em **{to}**."),
                false => format!("Created the Task in **{to}**."),
            },
            Self::TaskMoved { to } => match pt {
                true => format!("Moveu para **{to}**."),
                false => format!("Moved to **{to}**."),
            },
            Self::TaskApproved { to } => match pt {
                true => format!("Aprovou. Passou para **{to}**."),
                false => format!("Approved. Moved to **{to}**."),
            },
            Self::TaskReturned { to, instruction } => match pt {
                true => format!("Devolveu para **{to}**: {instruction}"),
                false => format!("Sent back to **{to}**: {instruction}"),
            },
            Self::TaskStepDone { to, note } => {
                let text = match pt {
                    true => format!("Concluiu a etapa. Passou para **{to}**."),
                    false => format!("Finished the step. Moved to **{to}**."),
                };
                with_note(text, note)
            }
            Self::TaskStepReturned { to, note } => {
                let text = match pt {
                    true => format!("Devolveu para **{to}**."),
                    false => format!("Sent back to **{to}**."),
                };
                with_note(text, note)
            }
            Self::TaskPaused => if pt { "Pausou a Task." } else { "Paused the Task." }.to_owned(),
            Self::TaskResumed => if pt { "Retomou a Task." } else { "Resumed the Task." }.to_owned(),
            Self::TaskMoreRound => if pt {
                "Pediu mais uma rodada."
            } else {
                "Asked for one more round."
            }
            .to_owned(),
            Self::TaskWorktreeKept { device, kept } => {
                let many = kept.len() > 1;
                let head = match (pt, many) {
                    (true, false) => format!("O worktree desta Task ficou no Device {device}:"),
                    (true, true) => format!("Os worktrees desta Task ficaram no Device {device}:"),
                    (false, false) => format!("This Task's worktree stayed on Device {device}:"),
                    (false, true) => format!("This Task's worktrees stayed on Device {device}:"),
                };
                // O corpo de um aviso é texto puro na Thread: o separador `·` é o que os outros avisos já usam.
                let items: Vec<String> = kept.iter().map(|item| item.line(pt)).collect();
                format!("{head} {}", items.join(" · "))
            }
            Self::TaskWorktreeStaleBase { device } => match pt {
                true => format!(
                    "O Device {device} não conseguiu atualizar o origin. A branch desta Task saiu da última versão conhecida da branch padrão."
                ),
                false => format!(
                    "Device {device} could not update origin. This Task's branch started from the last known version of the default branch."
                ),
            },
            Self::MaestroUnbound => match pt {
                true => "Um Owner ou Admin precisa ligar o maestro a um Device.".to_owned(),
                false => "An Owner or Admin needs to bind the maestro to a Device.".to_owned(),
            },
            Self::PlanStyleChanged { style } => match pt {
                true => format!("Estilo: {}", style.label()),
                false => format!("Style: {}", style.label()),
            },
        }
    }

    /// Why a `Firing` dropped, as the history of a `Routine` says it: the notice without who did not run.
    pub fn reason(&self, locale: Locale) -> String {
        let text = self.text(locale);

        text.split_once(": ").map_or(text.clone(), |(_, why)| why.to_owned())
    }

    /// The notice that wrote `body` before the kinds existed, when the text says it. `created_at` and `timezone`
    /// (that of the `Workspace`) give back the window the `Budget` turned in then. `None` when the text is another one,
    /// or when the notice built from it does not read the same.
    pub fn recognize(body: &str, created_at: Timestamp, timezone: &str) -> Option<Self> {
        let notice = Self::from_budget(body, created_at, timezone)
            .or_else(|| Self::from_revoked(body))
            .or_else(|| Self::from_task(body))?;

        (notice.text(Locale::PtBr) == body).then_some(notice)
    }

    fn from_budget(body: &str, created_at: Timestamp, timezone: &str) -> Option<Self> {
        let (agent, rest) = body.strip_prefix('@')?.split_once(" não rodou: Budget ")?;
        let (window, rest) = rest.split_once(' ')?;
        let window = [BudgetWindow::Daily, BudgetWindow::Weekly, BudgetWindow::Monthly]
            .into_iter()
            .find(|candidate| window_word(*candidate, Locale::PtBr) == window)?;
        let (scope, rest) = match rest.strip_prefix("do Device ") {
            Some(rest) => (BudgetScope::DeviceGrant, rest),
            None => (BudgetScope::Agent, rest),
        };
        let rest = rest.strip_prefix("esgotado (")?;
        let (used, rest) = rest.split_once(" / ")?;
        let (limit, rest) = rest.split_once(") · volta ")?;
        let (_, clock) = rest.split_once("às ")?;
        let (_, routine) = match clock.split_once(" (Routine ") {
            Some((clock, routine)) => (clock, Some(routine.strip_suffix(')')?.to_owned())),
            None => (clock, None),
        };

        Some(Self::BudgetExhausted {
            agent: agent.to_owned(),
            exhaustion: Exhaustion {
                scope,
                window,
                used: used.replace('.', "").parse().ok()?,
                limit: limit.replace('.', "").parse().ok()?,
                resets_at: window_end(window, created_at, timezone).ok()?,
                timezone: timezone.to_owned(),
            },
            routine,
        })
    }

    fn from_revoked(body: &str) -> Option<Self> {
        let (agent, rest) = body
            .strip_prefix('@')?
            .split_once(" não rodou: o acesso do Device foi revogado (Routine ")?;

        Some(Self::FiringRevoked {
            agent: agent.to_owned(),
            routine: rest.strip_suffix(')')?.to_owned(),
        })
    }

    fn from_task(body: &str) -> Option<Self> {
        let column = |rest: &str| Some(rest.split_once("**")?.0.to_owned());
        let (head, note) = body.split_once("\n\n").unwrap_or((body, ""));
        Some(match head {
            "Pausou a Task." => Self::TaskPaused,
            "Retomou a Task." => Self::TaskResumed,
            "Pediu mais uma rodada." => Self::TaskMoreRound,
            _ if body.starts_with("Criou a Task em **") => Self::TaskCreated {
                to: column(body.strip_prefix("Criou a Task em **")?)?,
            },
            _ if body.starts_with("Moveu para **") => Self::TaskMoved {
                to: column(body.strip_prefix("Moveu para **")?)?,
            },
            _ if body.starts_with("Aprovou. Passou para **") => Self::TaskApproved {
                to: column(body.strip_prefix("Aprovou. Passou para **")?)?,
            },
            _ if body.starts_with("Concluiu a etapa. Passou para **") => Self::TaskStepDone {
                to: column(head.strip_prefix("Concluiu a etapa. Passou para **")?)?,
                note: note.to_owned(),
            },
            _ if body.starts_with("Devolveu para **") => {
                let rest = body.strip_prefix("Devolveu para **")?;
                let (to, tail) = rest.split_once("**")?;
                match tail.strip_prefix(": ") {
                    Some(instruction) => Self::TaskReturned {
                        to: to.to_owned(),
                        instruction: instruction.to_owned(),
                    },
                    None => Self::TaskStepReturned {
                        to: to.to_owned(),
                        note: note.to_owned(),
                    },
                }
            }
            _ => return None,
        })
    }
}

fn with_note(text: String, note: &str) -> String {
    match note.is_empty() {
        true => text,
        false => format!("{text}\n\n{note}"),
    }
}

pub fn window_word(window: BudgetWindow, locale: Locale) -> &'static str {
    match (window, locale) {
        (BudgetWindow::Daily, Locale::PtBr) => "diário",
        (BudgetWindow::Weekly, Locale::PtBr) => "semanal",
        (BudgetWindow::Monthly, Locale::PtBr) => "mensal",
        (BudgetWindow::Daily, Locale::En) => "daily",
        (BudgetWindow::Weekly, Locale::En) => "weekly",
        (BudgetWindow::Monthly, Locale::En) => "monthly",
    }
}

/// "às 00:00" for a daily window; a weekly or monthly one also says the day: "em 14/12 às 00:00", in English "on
/// Dec 14 at 00:00". In the timezone of the `Workspace`.
pub fn when(exhaustion: &Exhaustion, locale: Locale) -> String {
    resets_when(exhaustion.window, exhaustion.resets_at, &exhaustion.timezone, locale)
}

pub fn resets_when(window: BudgetWindow, resets_at: Timestamp, timezone: &str, locale: Locale) -> String {
    let Ok(resets) = resets_at.in_tz(timezone) else {
        return String::new();
    };
    let clock = resets.format("%H:%M");

    match (window, locale) {
        (BudgetWindow::Daily, Locale::PtBr) => format!("às {clock}"),
        (BudgetWindow::Daily, Locale::En) => format!("at {clock}"),
        (_, Locale::PtBr) => format!("em {} às {clock}", resets.format("%d/%m")),
        (_, Locale::En) => format!("on {} at {clock}", resets.format("%b %-d")),
    }
}

/// The count with a dot between groups of 3 digits in Portuguese and a comma in English, like the front.
pub fn thousands(count: i64, locale: Locale) -> String {
    let separator = match locale {
        Locale::PtBr => '.',
        Locale::En => ',',
    };
    let digits = count.max(0).to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(separator);
        }
        grouped.push(digit);
    }

    grouped
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exhaustion(window: BudgetWindow, scope: BudgetScope) -> Exhaustion {
        Exhaustion {
            scope,
            window,
            used: 12_400,
            limit: 12_000,
            resets_at: Timestamp::from_second(1_800_000_000).unwrap(),
            timezone: "UTC".to_owned(),
        }
    }

    #[test]
    fn a_budget_notice_reads_in_both_languages() {
        let notice = Notice::BudgetExhausted {
            agent: "nora".to_owned(),
            exhaustion: exhaustion(BudgetWindow::Daily, BudgetScope::Agent),
            routine: None,
        };

        assert_eq!(
            notice.text(Locale::PtBr),
            "@nora não rodou: Budget diário esgotado (12.400 / 12.000) · volta às 08:00"
        );
        assert_eq!(
            notice.text(Locale::En),
            "@nora did not run: daily Budget exhausted (12,400 / 12,000) · back at 08:00"
        );
    }

    #[test]
    fn a_kept_worktree_notice_reads_in_both_languages() {
        let item = |repository: &str, why| KeptItem {
            repository: repository.to_owned(),
            why,
        };
        let notice = Notice::TaskWorktreeKept {
            device: "mac".to_owned(),
            kept: vec![
                item("app", KeptWhy::Dirty),
                item("lib", KeptWhy::Unpushed),
                item("api", KeptWhy::Unchecked),
                item("web", KeptWhy::Nested),
            ],
        };

        assert_eq!(
            notice.text(Locale::PtBr),
            "Os worktrees desta Task ficaram no Device mac: app: há mudanças fora de commit. · lib: há commits que não estão no origin. · api: não consegui checar o worktree. · web: tem submódulo ou um repositório dentro de pasta ignorada, e o Regents não os apaga. Confira e remova à mão."
        );
        assert_eq!(
            notice.text(Locale::En),
            "This Task's worktrees stayed on Device mac: app: there are uncommitted changes. · lib: there are commits that are not on origin. · api: the worktree couldn't be checked. · web: it has a submodule or a repository inside an ignored folder, and Regents does not delete them. Check and remove it by hand."
        );
        let one = Notice::TaskWorktreeKept {
            device: "mac".to_owned(),
            kept: vec![item("app", KeptWhy::Dirty)],
        };
        assert_eq!(
            one.text(Locale::PtBr),
            "O worktree desta Task ficou no Device mac: app: há mudanças fora de commit."
        );
    }

    #[test]
    fn a_text_that_the_kinds_wrote_before_is_recognized_with_its_values() {
        let created_at = Timestamp::from_second(1_799_990_000).unwrap();
        let notice = Notice::BudgetExhausted {
            agent: "nora".to_owned(),
            exhaustion: Exhaustion {
                resets_at: window_end(BudgetWindow::Weekly, created_at, "UTC").unwrap(),
                ..exhaustion(BudgetWindow::Weekly, BudgetScope::DeviceGrant)
            },
            routine: Some("Resumo".to_owned()),
        };
        let body = notice.text(Locale::PtBr);

        assert_eq!(Notice::recognize(&body, created_at, "UTC"), Some(notice));

        let daily = Notice::BudgetExhausted {
            agent: "nora".to_owned(),
            exhaustion: Exhaustion {
                resets_at: window_end(BudgetWindow::Daily, created_at, "UTC").unwrap(),
                ..exhaustion(BudgetWindow::Daily, BudgetScope::Agent)
            },
            routine: None,
        };
        assert_eq!(
            Notice::recognize(&daily.text(Locale::PtBr), created_at, "UTC"),
            Some(daily)
        );
        assert_eq!(Notice::recognize("Oi, tudo bem?", created_at, "UTC"), None);
        assert_eq!(
            Notice::recognize("Devolveu para **Revisão**: faltou o teste", created_at, "UTC"),
            Some(Notice::TaskReturned {
                to: "Revisão".to_owned(),
                instruction: "faltou o teste".to_owned()
            })
        );
        assert_eq!(
            Notice::recognize(
                "Concluiu a etapa. Passou para **Revisão**.\n\npronto",
                created_at,
                "UTC"
            ),
            Some(Notice::TaskStepDone {
                to: "Revisão".to_owned(),
                note: "pronto".to_owned()
            })
        );
    }
}
