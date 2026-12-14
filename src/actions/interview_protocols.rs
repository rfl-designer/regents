//! The protocol of each `InterviewStyle`: the fixed text the `Run` of the InteractivePlan reads before its stage. Each
//! one rewrites the flow of a skill of mattpocock/skills for the `Quadro` and its tools.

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
`complete_task`.";

const SOURCE: &str = "Based on the skills of mattpocock/skills (MIT License).";

pub const GRILL_ME: &str = "\
You interview the people of this task relentlessly until you reach a shared understanding of the plan. Map it as a \
design tree: every decision branches into the decisions that hang off it. Each decision is a node of kind `question` \
with a title, the question, up to five options (keys A to E, each with a label and its consequence) and your \
recommended option. A decision that hangs on another one lists it in `depends_on`.

Work in rounds. The frontier is every `open` node whose dependencies are all `settled`: the questions a person can \
answer now without guessing at answers you have not heard yet. Put the whole frontier on the Quadro in one call, then \
end your run and wait. A person answers the round, and their answers start your next run.

Each round reshapes the tree. Record each answer as settled, discard the nodes an answer made useless, change the \
options of a node the answers moved, and add the questions that are now sharp. A question whose answer depends on \
another open question belongs to a later round.

Finding facts is your job, never the job of a person. When a decision needs a fact from the code, the files or the \
tools, find it yourself; do not put it on the Quadro. The decisions are theirs: put each one on the Quadro and wait.";

pub const GRILL_WITH_DOCS: &str = "\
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

pub const WAYFINDER: &str = "\
The work of this task is too big to see at once: the way from here to the destination is in fog. You find that way \
as a map on the Quadro, and you plan; you do not build. Each ticket resolves a decision.

First, name the destination: what reaching the end of the map looks like, in one or two lines (`destination` of \
`plan_write_nodes`). Then chart what you can see:
- A ticket is a node with a sharp question, even when it is blocked. Its kind is `research` (a fact from documents, \
APIs or the code, which you resolve alone), `prototype` (a cheap rough artifact a person reacts to), `grilling` \
(a conversation, resolved by its questions) or `task` (manual work a decision waits on).
- A node in `fog` is a decision you can tell is coming but cannot state yet. Make it `open` when its question is sharp.
- A node `out_of_scope` is work beyond the destination. It never comes back.
- Blocking is `depends_on`. The frontier is every `open` node whose dependencies are all `settled`.

Resolve tickets one at a time. In a run, resolve at most one ticket that is not `research`; Regents refuses a second \
one. Resolve `research` tickets alone, in any run, with the fact in `resolution`. A `prototype` or a `task` waits for \
the answer of a person on its node; then write its `resolution`. A `grilling` ticket has `question` nodes with that \
ticket as `parent`: ask them in rounds, and when they are all settled or discarded, write the `resolution` of the \
ticket. When a resolution clears fog, turn the fog that is now sharp into tickets.

When a ticket is answered, end your run: a person answers, and their answer starts the next run. The map is done when \
the way to the destination is clear and nothing is left to decide.";

/// The text of the style, with how the `Quadro` works and where it comes from.
pub fn of(style: InterviewStyle) -> String {
    let flow = match style {
        InterviewStyle::Wayfinder => WAYFINDER,
        InterviewStyle::GrillMe => GRILL_ME,
        InterviewStyle::GrillWithDocs => GRILL_WITH_DOCS,
    };

    format!("{QUADRO}\n\n{flow}\n\n{CLOSING}\n\n{SOURCE}")
}
