# Exclusive Lock on Overlapping Roots

A **Run** holds an exclusive lock on its **Agent**'s root directory on the **Device**, and any other **Run**, from any **Agent**, whose root is the same directory, an ancestor, or a descendant waits in FIFO order by trigger time. ADR 0019 serializes the **Runs** of one **Session**, but a central **Board** pattern has two **Agents** on the same repository (one implementing, one reviewing different **Tasks**), and their concurrent writes would corrupt the working tree for the same reason.

## Considered Options

- **Forbid overlapping roots between Agents**: No waiting, but blocks the implementer-plus-reviewer pattern on one repository.
- **Allow overlap with a warning**: No machinery, but silently produces conflicting edits.

## Consequences

- A read-only reviewer also waits; parallel work on one repository waits for git worktrees in v2.
- A **Run** waiting for a busy root does not hold the other **Runs** of its **Agent** (ADR 0019). The server enforces the lock when scheduling and the daemon checks it again.

Amended by ADR 0017 for the Runs of a Task.

Amended by ADR 0018: the root of a Run of a Channel is its ChannelRoot when one applies.
