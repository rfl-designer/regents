# ChannelRoot per Device Prevails over the Agent Root

A **Channel** can have one **ChannelRoot** for each **Device** with **Agents** in it, set by an `Owner` or `Admin`. Each **Run** of that **Channel** (its main timeline, its **Threads**, and the **Tasks** of its **Board**) works in the **ChannelRoot** of its **Device** instead of the **Agent**'s root directory, whichever **Agent** runs it: the same **Agent** works in the **ChannelRoot** of each **Channel** whose work it does. Its ceiling is the root directories of the **DeviceGrant** of that **Device**, not the **Agent**'s root directory, because one **Agent** is reused in many **Channels** and its root directory is only its default. Users bound **Agents** directly to a **DeviceRoot** such as `~/Projects`, which is not a git repository, to use one **Agent** on many projects. So their **Tasks** got no **TaskWorktree** (ADR 0017), and the lock of ADR 0005 made all the **Agents** on that **Device** wait in one queue. The **ChannelRoot** lets the **Channel** say which project, so **Agents** in different **Channels** run in parallel, and the **Tasks** of one **Channel** get a **TaskWorktree** each.

## Considered Options

- **Keep one fixed root per Agent and steer users to one Agent per repository**: No new data, but it pushes users to clone the same **Agent** for each project, with its **AgentInstructions**, **AgentMemory** and **Budget** copied.
- **Choose the directory per Session, at the Mention**: The most flexible, but every **Message** must carry a path, and a **Task** handed across **Columns** could change folders between **Agents**.
- **One ChannelRoot per Channel**: One field, but a path is valid on one **Device** only, and one **Channel** can hold **Agents** on several **Devices**.
- **One root per Channel and Agent**: Works across **Devices**, but three **Agents** of the same **Device** in one **Channel** need three settings for the same project.
- **A path relative to each Agent's root**: One field for all **Devices**, but it works only when every **Device** uses the same folder names.
- **The origin URL, resolved by the daemon**: The server sends no path, but the daemon must scan folders and choose between two clones of the same repository.
- **The Agent's root as the ceiling of the ChannelRoot**: Keeps the folder an `Admin` gave to an **Agent** as a limit, but an **Agent** reused in many **Channels** needs a broad root anyway, and an **Agent** with a narrow root would ignore the **ChannelRoot** without notice.

## Consequences

- The root directory of an **Agent** no longer limits where it works in a **Channel** with a **ChannelRoot**: the limit is the **DeviceGrant**, and the **AutonomyLevel** still decides what needs an **ApprovalRequest**.
- A **ChannelRoot** that falls outside the **DeviceGrant** later does not stop the **Run**: the **Agent** works in its own root directory, and the **Channel** settings show a warning. The **ChannelRoot** stays stored, also when the last **Agent** of its **Device** leaves the **Channel**.
- **DirectMessages**, and **Channels** with no **ChannelRoot** for a **Device**, use the **Agent**'s root directory.
- Conversation **Sessions** of one **Channel** still wait for each other under ADR 0005. Parallel work inside one **Channel** goes through the **Tasks** of its **Board**. A **ChannelRoot** without git is allowed; the settings warn that its **Tasks** get no **TaskWorktree**.
- The lock of ADR 0005 still covers ancestors: an **Agent** that runs in a **DeviceRoot**, outside a **Channel** with a **ChannelRoot**, blocks every **Run** below it on that **Device**.
- A change of **ChannelRoot** opens a new native session in the next **Runs**, as in ADR 0003; a **Run** in progress keeps its folder. The change is an **AuditEvent**.
- The daemon still receives one root per **Run** and checks it against the **DeviceRoots**, so the protocol does not change.
