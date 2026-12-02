# One Active Run per Agent

Each **Agent** executes at most one **Run** at a time; every trigger (**Column** entry, mention, **DirectMessage**, **Routine**) waits in a single FIFO queue for that **Agent**. We chose this over parallel **Runs** because an **Agent** is bound to one fixed root directory, and concurrent CLI processes writing to the same working tree corrupt each other's changes. Teams that need parallelism in v1 create several **Agents** bound to different directories.

## Considered Options

- **One git worktree per Task**: True parallelism for the same **Agent**, but adds worktree creation, cleanup, merge-back, and disk management to v1; deferred to v2.
- **Unisolated parallel Runs**: No extra machinery, but silently produces conflicting edits in the shared directory.

## Consequences

- A **Task** entering an **Agent**'s **Column** while that **Agent** is busy, paused, or its **Device** is offline waits in the queue instead of failing or skipping the **Column**.
- Moving or pausing a **Task** cancels its active **Run** and removes it from the queue.
