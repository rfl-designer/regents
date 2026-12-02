# One Pending Firing per Routine, Each in a Fresh Thread

A **Routine** has at most one **Firing** pending or running at a time: a **Firing** due while another one waits (target **Agent** busy or paused, **Device** offline) or runs is recorded as skipped, and **Firings** missed while the server was down or the **Routine** was paused are never caught up. Each **Firing** posts a root **Message** authored by the **Routine** and runs its target **Agent** in a new **Thread** with an empty **Session**, instead of the continuous **Session** of the **Channel**'s or **DirectMessage**'s main timeline. ADR 0002 and ADR 0004 queue every trigger without a TTL, which is right for **Mentions** and **Column** entries, because each one carries distinct work; repeated **Firings** of one **Routine** carry the same work, so a backlog only replays stale copies of it, and an hourly **Routine** on a laptop asleep overnight would release eight **Runs** at once on wake. A fresh **Thread** keeps each **Firing** isolated and navigable, and keeps unattended output out of the human conversation on the main timeline.

## Considered Options

- **Queue every Firing (FIFO without TTL, like other triggers)**: Simple and uniform, but builds bursts of stale **Runs** that spend the **Budget** on outdated work.
- **Catch up missed Firings after downtime or a pause**: Same burst, triggered by a restart.
- **Run in the main timeline's continuous Session**: The native CLI session grows without bound with repeated **Firings**, and mixes them with the human conversation.

## Consequences

- Continuity between **Firings** comes from **AgentMemory**, the **Wiki**, and an automatic header in each **Run** with the scheduled time and the time and **Thread** of the last completed **Firing**; the instruction has no template variables.
- "Run now" creates a manual **Firing** under the same rule, so it is unavailable while one is pending or running.
- A **Firing** is dropped with a system notice, not queued, when the target **Agent**'s **Budget** is exhausted (ADR 0011) or the **Agent** has no valid **DeviceGrant**.
- Every **Firing** leaves a visible root **Message**; there is no silent mode in v1, because a hidden **Run** still spends **Budget**.
