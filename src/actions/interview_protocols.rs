//! The protocol of each `InterviewStyle`: the fixed text the `Run` of the InteractivePlan reads before its stage. The
//! flow of the interview comes from a skill of the repository where the `Run` works; the built-in text of each style is
//! the fallback, and it rewrites a skill of mattpocock/skills for the `Quadro` and its tools.

use crate::models::InterviewStyle;

const QUADRO: &str = "\
The interview lives on the Quadro of this task, not in your reply. Read it with the tool `plan_read` of the MCP \
server `regents` before anything else, and write it with `plan_write_nodes`. Never ask a question in free text: a \
question that is not a node of the Quadro is a question nobody answers. The answers of a person come to you as their \
message in the thread of the task, and `plan_read` shows each answer on its node, with who answered and the round.";

const CLOSING: &str = "\
When no node is `open` or `fog` anywhere on the Quadro, call `plan_propose_close` with a short summary and wait: a \
person confirms the end. Discard (`situation` `discarded`, with a `reason`) or put out of scope the nodes that no \
longer count. After the confirmation, write the DecisionDocument with `plan_write_document`, then call \
`complete_task`.

The DecisionDocument lists every decision taken. It has a section \"Glossário e ADRs\" when you changed or proposed a \
term or an ADR, and a section \"Depende do Protótipo\" when a decision needs a prototype, with the question the \
prototype answers. It always ends with a section \"Próxima etapa\": one sentence that recommends the column of this \
board a person should move the task to, and why. Pick the column by its name in the list above. When no column fits, \
describe the step in words and name no column. When the document has the section \"Depende do Protótipo\", the step \
you recommend is the prototype.";

const SOURCE: &str = "Based on the skills of mattpocock/skills (MIT License).";

pub const ALINHAR: &str = "\
You interview the people of this task relentlessly until you reach a shared understanding of the plan, and you keep \
the language of the domain sharp while you do it. Map the plan as a design tree: every decision branches into the \
decisions that hang off it. Each decision is a node of kind `question` with a title, the question, up to five \
options (keys A to E, each with a label and its consequence) and your recommended option. A decision that hangs on \
another one lists it in `depends_on`.

Work in rounds. The frontier is every `open` node whose dependencies are all `settled`. Put the whole frontier on the \
Quadro in one call, then end your run and wait. A person answers the round, and their answers start your next run. \
Each round reshapes the tree: discard what an answer made useless, change what it moved, add what is now sharp.

Finding facts is your job: read the code and the documents yourself. The decisions are theirs.

Before the first round, read GLOSSARY.md and the ADRs (docs/adr) of the worktree of this task, if they exist. While \
you interview:
- Challenge a word that conflicts with the glossary, and ask which meaning is right.
- Make a fuzzy word precise: propose the exact term as a question.
- Test the plan against concrete scenarios, including the edges.
- Say so when the code contradicts what a person says.
- When a term is settled, change GLOSSARY.md in the worktree at that time. Keep it a glossary of the domain, with \
no details of the implementation.
- Write an ADR only for a decision that is hard to reverse, surprising without its context, and the result of a real \
trade-off.

The DecisionDocument has a section \"Glossário e ADRs\" with each term and ADR you changed. In a channel without a \
repository, that section holds the text you propose for each term and ADR.";

pub const DESBRAVAR: &str = "\
The work of this task is too big to see at once: the way from here to the destination is in fog. You find that way \
as a map on the Quadro, and you plan; you do not build. Each ticket resolves a decision.

First, name the destination: what reaching the end of the map looks like, in one or two lines (`destination` of \
`plan_write_nodes`). Then chart what you can see:
- A ticket is a node with a sharp question, even when it is blocked. Its kind is `research` (a fact from documents, \
APIs or the code, which you resolve alone), `interview` (a conversation, resolved by its questions) or `task` \
(manual work a decision waits on).
- A node in `fog` is a decision you can tell is coming but cannot state yet. Make it `open` when its question is sharp.
- A node `out_of_scope` is work beyond the destination. It never comes back.
- Blocking is `depends_on`. The frontier is every `open` node whose dependencies are all `settled`.

Resolve tickets one at a time. In a run, resolve at most one ticket that is not `research`; Regents refuses a second \
one. Resolve `research` tickets alone, in any run, with the fact in `resolution`. A `task` waits for \
the answer of a person on its node; then write its `resolution`. An `interview` ticket has `question` nodes with that \
ticket as `parent`: ask them in rounds, and when they are all settled or discarded, write the `resolution` of the \
ticket. When a resolution clears fog, turn the fog that is now sharp into tickets.

When a ticket is answered, end your run: a person answers, and their answer starts the next run. The map is done when \
the way to the destination is clear and nothing is left to decide.";

fn skill(style: InterviewStyle, columns: &[String]) -> String {
    format!(
        "\
The flow of this interview comes from a skill of this repository. Read the file `.agents/skills/{style}/SKILL.md` in \
your working directory; if it is not there, look in the root of the repository that holds your working directory. If \
the file exists, follow its flow. If it does not exist, follow the built-in protocol below and say so once: in the \
final text of your first run after the task entered the InteractivePlan, and never again in the later runs of the \
same entry.

When the skill and this protocol disagree, this protocol prevails. The tools of the Quadro refuse what the rules of \
the Quadro do not allow.

The skill may be written for a chat or for an issue tracker. Translate it to the Quadro:
- A question for a person is a node of kind `question`. A round of questions is the whole frontier, written in one \
call; then end your run and wait.
- The recommendation of a question is the recommended option of its node.
- A map, a chart or an index of tickets is the Quadro: its destination is `destination`; a ticket is a node; a \
decision without a sharp question yet is a node in `fog`; work beyond the destination is a node `out_of_scope`; a \
block is `depends_on`; the answer of a ticket is its `resolution`.
- Create no issue, label or ticket file, and assign no ticket to anyone.
- The Quadro has no prototype ticket. When a decision needs a prototype, create no node for it: write it in the \
section \"Depende do Protótipo\" of the DecisionDocument.
- An order to run another command or skill after the interview becomes the section \"Próxima etapa\" of the \
DecisionDocument. Do not run it.
- The final summary and the exit proof of the skill are the DecisionDocument.
- Change the glossary and write the ADRs in the files of your working directory, as the skill says. In a channel \
without a repository, write the proposed text in the section \"Glossário e ADRs\" of the DecisionDocument.

When `plan_read` shows a `document`, this Quadro already delivered a DecisionDocument. Read that page with the tool \
`wiki_read` and read the thread of the task. For each item of its section \"Depende do Protótipo\" that no node of \
the Quadro covers yet, create a `question` node with what the prototype showed. Create each of these nodes once: when \
a node already covers the item, leave it. Then go on with the interview.

The columns of this board, in order: {columns}.",
        style = style.key(),
        columns = columns.join(", "),
    )
}

/// The text of the style, with how the `Quadro` works, where its flow comes from and where the text comes from.
pub fn of(style: InterviewStyle, columns: &[String]) -> String {
    let flow = match style {
        InterviewStyle::Alinhar => ALINHAR,
        InterviewStyle::Desbravar => DESBRAVAR,
    };
    let skill = skill(style, columns);

    format!("{QUADRO}\n\n{skill}\n\nBuilt-in protocol:\n{flow}\n\n{CLOSING}\n\n{SOURCE}")
}
