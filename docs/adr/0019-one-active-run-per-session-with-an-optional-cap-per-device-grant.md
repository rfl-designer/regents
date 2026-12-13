# One Active Run per Session, with an Optional Cap per DeviceGrant

Each **Session** executes at most one **Run** at a time, and an **Agent** can have **Runs** of different **Sessions** running in parallel. We chose this because an **Agent** is reused in many **Channels**, and each **Channel** has its own **ChannelRoot** (ADR 0018): one queue per **Agent** made a reused **Agent** do the work of one **Channel** at a time, although the work of each **Channel** is in a different folder. The **Session** is the smallest unit that keeps the guarantee of ADR 0003: no two CLI processes resume the same native session. The lock of ADR 0005 still makes **Runs** in the same folder wait, so parallel work in one repository goes through the **TaskWorktrees** of ADR 0017. The owning **User** of a **Device** can set a cap on the **Runs** that run at the same time through a **DeviceGrant**. It is empty by default.

## Considered Options

- **One active Run per Agent** (the old ADR 0002): Simple, and safe while an **Agent** had one fixed root, but with **ChannelRoots** it makes **Channels** wait for each other for no reason.
- **One active Run per Agent and Channel**: Parallel between **Channels** only, but the **Tasks** of one **Column** still wait for each other although each has its own **TaskWorktree**.
- **One active Run per Agent and folder**: Repeats the lock of ADR 0005 and does not protect the native session.
- **A cap per Agent, set by an Owner or Admin**: Close to the **Agent** settings, but the machine and the login of the CLI belong to the owning **User** of the **Device**, who also sets the **Budget** of the **DeviceGrant**.
- **A cap with a fixed default**: Needs no setting, but a **DeviceGrant** that runs several **Agents** together today would start to wait.

## Consequences

- A **Run** that waits (its **Session** is busy, its folder is busy, or the cap is reached) does not block the other **Runs** of its **Agent**. FIFO order stays between the **Runs** that wait for the same thing. Each reason has its own label.
- Without a cap, a **Column** with ten **Tasks** can start ten CLI processes and ten **TaskWorktrees** on one **Device** at once.
- When a **Budget** of the **Agent** or of the **DeviceGrant** runs out, every running **Run** it covers stops at once. The tokens spent past the ceiling in that interval count, and they can be more than with one **Run**.
- Two **Runs** can write the **AgentMemory** at the same time; its base revision refuses the second write, which must read it again.
- A **Task** that enters a **Column** while its **Agent**, its **Device** or the cap is not available waits in the queue instead of failing or skipping the **Column**. Moving or pausing a **Task** cancels its active **Run** and removes it from the queue.
