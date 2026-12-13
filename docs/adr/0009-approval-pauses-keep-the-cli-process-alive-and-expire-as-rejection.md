# Approval Pauses Keep the CLI Process Alive and Expire as Rejection

An **ApprovalRequest** pauses the CLI inside its bidirectional protocol (`control_request` in `claude`, `item/*/requestApproval` in `codex app-server`, `session/request_permission` in `agy acp`) while the daemon keeps the process, the power assertion and the root lock of ADR 0005. A gateway call to an **McpServer** tool at risk level `approval` pauses the same way: the gateway holds the MCP call open, and the daemon raises the `regents` server's tool timeout in each CLI above the expiry. After 30 minutes without a decision, the request counts as rejected ("expired without an answer"), and the **Run** continues with that denial. We chose this because the three CLIs support an indefinite in-process pause, so one mechanism covers all of them, and a fixed expiry stops an unanswered request from holding the **Session**'s queue (ADR 0019) and a shared root (ADR 0005) without limit.

Because an **ApprovalRequest** is the only containment beyond the working directory (ADR 0004), the **AutonomyLevel** that decides which CLI-native actions ask for approval is capped by the **DeviceGrant**. Only the **Device**'s owning **User** sets the cap, and the default is `Edits allowed`. Without the cap, a `Workspace` `Admin` could set an **Agent** to `Autonomous` and get an unsupervised shell as another **User** on that **User**'s machine.

## Considered Options

- **`PreToolUse` `defer` in `claude`**: Frees the process during long waits and resumes with `--resume`, but only `claude` has it, and only for one tool call per turn.
- **No expiry**: No decision is ever lost, but an unanswered request at night holds the queue and the lock of every **Agent** on an overlapping root until a human wakes up.
- **Expiry interrupts the Run**: Simpler to reason about, but throws away the work of the **Run**; a denial lets the **Agent** finish or explain instead.
- **Gateway answers "pending, retry later"**: No long MCP call, but depends on the **Agent** retrying the call correctly.

## Consequences

- A process that dies while an **ApprovalRequest** is pending (sleep, reboot) cancels the request and leaves the **Run** `Interrupted` (ADR 0004).
- Stopping the **Run** or moving its **Task** cancels every pending **ApprovalRequest** of that **Run**.
- "Approve until the end of the Run" uses each CLI's native session-scope grant and is not stored by Regents, so it never survives into the next **Run**.
- Editing the parameters of an action is not offered, because only `claude` supports it; a rejection reason redirects the **Agent** instead.
- If `agy acp` cannot take a tool timeout for servers passed in `session/new`, an `agy` **Agent** treats `approval` tools as `blocked`, with a warning on the **Message**.
- Lowering a **DeviceGrant**'s cap lowers the **AutonomyLevel** of its **Agents** from their next **Run**.
