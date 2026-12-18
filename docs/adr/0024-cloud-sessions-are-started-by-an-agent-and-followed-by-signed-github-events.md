# Cloud Sessions Are Started by an Agent and Followed Through Signed GitHub Events

For one **Task**, the **Agent** of a **Column** pushes the branch `regents/task-<id>` to the origin and starts a **CloudSession** with `claude --cloud` through its shell, under its **AutonomyLevel** and **ApprovalRequests**. Its **Run** ends with no `complete` signal, so the **Task** stays in the **Column** (Handoff held for `NoSignal`). From then on Regents does not watch the session: a GitHub App installed on the repositories Regents follows sends signed webhooks, and a push to the branch whose last commit message ends with `Regents-Etapa: <stage>` moves the **Task** to the next **Column**, where the local **Agents** continue and fetch and fast-forward the branch first, by instruction of their **Column**. The webhook route is public through Funnel and outside login and TOTP: it accepts only a body whose `X-Hub-Signature-256` matches (compared in constant time), ignores a repeated `X-GitHub-Delivery`, answers at once and processes the event in a queue. The **Task** is found by the branch name, and the event counts only if its repository is the one the **Task**'s **Channel** stores. The deadline clock starts when the **Run** of an **Agent** ends with no `complete` signal, in a **Channel** that stores a repository, and every accepted push renews it; a **Task** with no event for 6 hours (set by the host) is paused and its **Thread** gets a notice. We chose this over a Stop hook on the session (it needs the Regents domain open in the cloud network and a token of its own) and over polling the GitHub API (slower and spends its rate limit), because Regents then holds no credential in the cloud and learns of the event at once.

## Considered Options

- **The daemon starts the session by order of the server**: Regents would pick the branch and the prompt, not the model, but the server would send a command that is not a **Run**, which ADR 0004 keeps out of the protocol.
- **A `regents` MCP tool that records the session on the **Task****: The most control, and the most work; left for later.
- **The cloud covers every **Column** up to delivery**: Needs a silent move that does not start the **Agent** of the next **Column** while the session still writes.
- **Only the branch name, with no repository check**: Any repository with the App installed could move any **Task** with a signed push.

## Consequences

- ADR 0022 changes: with **PublicAccess** on, one route accepts a request with no login and no code, authenticated only by the signature. A secret that leaks lets anyone move **Tasks**, so the secret lives only in the host configuration and in the App.
- **PublicAccess** must stay on for the webhook to arrive, so every **User** needs a strong password and TOTP.
- A lost webhook is not recovered by Regents: the deadline pauses the **Task**, and a person checks GitHub.
- ADR 0011 does not cover a **CloudSession**: it spends the plan limit of the claude.ai account on the **Device**, which Regents does not see, so there is no cap on how many run at once in v1.
- ADR 0017 stays: Regents never pushes; the **Agent** pushes before starting the session. A local branch that is behind is fixed by the next **Agent**'s fetch and fast-forward.
- Dependencies between **Tasks**, metrics and the shadow mode of the orchestrator are separate **Tasks**.
