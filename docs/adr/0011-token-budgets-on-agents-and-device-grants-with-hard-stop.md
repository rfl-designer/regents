# Token Budgets on Agents and DeviceGrants with a Hard Stop

A **Budget** counts only tokens (uncached input, cache writes, output and reasoning; cache reads are excluded because they dominate `claude`'s counts and hide real consumption), in a daily, weekly or monthly calendar window in the **Workspace**'s timezone. It is set on an **Agent** by an `Owner` or `Admin`, or on a **DeviceGrant** by the **Device**'s owning **User**, because the CLI credential lives on the **Device**, so whoever owns the **Device** pays the subscription quota or the API bill, not the **Workspace**. When a **Budget** is reached, the server tells the daemon to cancel the running **Run** at once, and new triggers are dropped with a visible system notice instead of being queued. Only `claude` reports USD and has a native cap (`--max-budget-usd`); `codex` and `agy` report tokens only, so a single Regents-side token count is the one measure that works the same for all three CLIs.

## Considered Options

- **USD as the unit, with a Regents-maintained price table per model**: Comparable across providers, but the table goes stale, and on subscriptions (the common case) USD is a list-price fiction that nobody pays.
- **A Workspace-level Budget**: Sums the credentials of different people, so it protects nobody in particular.
- **Pause with an ApprovalRequest to continue past the ceiling**: ADR 0009 limits `ApprovalRequest` to tool actions, and an unattended Run at night would hold the process for 30 minutes for nothing.
- **Let the current Run finish and block only the next ones**: A single runaway Run has no upper bound.
- **Queue blocked triggers until the window resets**: Releases a burst of stale Runs at the start of the next window.
- **Read the subscription's own quota (`account/rateLimits/read`)**: Only `codex` exposes it; when the quota ends, the CLI fails and the **Run** shows its error.

## Consequences

- Each **Run** stores its own token totals; a **Budget**'s consumption is the sum over the **Runs** of its window, with no separate ledger.
- A **Run** counts toward both its **Agent**'s and its **DeviceGrant**'s **Budget**; the first one reached stops it, overshoot included.
- A **Routine** has no **Budget** of its own: it uses its target **Agent**'s, and loses a firing when that **Budget** is exhausted.
- There is no active 80% alert in v1: a usage bar turns amber, and alerts wait for the notifications work.
