# One Git Worktree per Task Replaces the Root Lock Between Tasks

Each **Task** gets, in every git repository with an `origin` where it works, a **TaskWorktree** in a folder managed by the daemon, on the branch `regents/task-<id>`. On first creation, the daemon runs `fetch` and creates the branch from the default branch of the origin; if the branch of the **Task** already exists, locally or on the origin, it reuses it. Every **Run** of the **Task** works in it, and the exclusive lock of ADR 0005 applies to the working folder inside the **TaskWorktree**, not to the root. So **Agents** of different **Tasks** in the same repository run in parallel, and the **Agents** of one **Task** on the same **Device** hand the work from one **Column** to the next without a commit. Regents never merges and never pushes. When the **Task** is in the last **Column** (on entering it, or when one of its **Runs** ends there), the daemon removes the **TaskWorktree** if no work is missing from the origin; the branch stays. The server sends the **Task**, never a path: the daemon creates the **TaskWorktree** only from a root inside the **DeviceRoots**, with git hooks turned off.

## Considered Options

- **One worktree per Session**: Ends every `RootBusy`, but the reviewer sees the work of the implementer only after a commit, and each chat conversation creates a worktree.
- **One worktree per Agent and Task**: More worktrees and no extra parallelism, because the **Columns** of a **Task** run in sequence.
- **Base on the HEAD of the root**: The **Task** inherits the branch the person has open in the root, which belongs to another **Task**.
- **Removal on PR merge**: Squash merge and rebase merge do not look like a merge to git, so the worktree would never leave.
- **Copying ignored files or running a setup script**: The script runs repository code outside a **Run**, with no **AutonomyLevel** and no **ApprovalRequest**.

## Consequences

- ADR 0005 stays for the **Sessions** of **Channels**, **DirectMessages** and **Threads**, and for roots without git. It gains the line "Amended by ADR 0017 for the Runs of a Task."
- An **Agent** runs one **Run** per **Session** at a time (ADR 0019), so the **Tasks** of one **Column** run in parallel, each in its **TaskWorktree**.
- A change of working folder opens a new native session, like the change of root in ADR 0003.
- The **TaskWorktree** starts without `.env`, `node_modules` and other ignored files. Setting up the environment is the work of the **Agent**.
- The **TaskWorktree** does not isolate the database, ports or caches.
- Disk use grows with the open **Tasks** and with those that reach the end holding work missing from the origin.

Amended by ADR 0018: the root of a Run of a Channel is its ChannelRoot when one applies.
