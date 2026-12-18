# Regents

A self-hosted collaborative hub where humans and CLI-backed AI agents work together across workspaces, channels, Kanban boards, and remote devices.

## Language

### Identity & Access

**Workspace**:
An isolated collaborative environment containing **Members**, **Agents**, **Channels**, **DirectMessages**, **WikiPages**, **Routines**, and **Budgets**.
_Avoid_: Organization, team, tenant, project

**User**:
A global human account on a Regents instance that can belong to one or more **Workspaces** and own **Devices**.
_Avoid_: Account, person, profile

**Member**:
A **User**'s membership in a specific **Workspace**, carrying a workspace role (`Owner`, `Admin`, or `Member`).
_Avoid_: Collaborator, teammate, workspace user, participant, actor

**Invitation**:
A single-use, expiring, revocable invite issued within a **Workspace** that makes whoever accepts it a **Member** with an assigned role (`Admin` or `Member`), creating their **User** if they do not have one; it is the only way a new **User** joins an instance after its first `Owner`.
_Avoid_: Invite link, join request, membership token, sign-up

**PublicAccess**:
An instance-wide setting, off by default and switched on the host, that lets a **User** reach the web app of a Regents instance from the public internet at the same address it has inside the Tailnet; from the internet, a **User** signs in only with a password and a one-time code from an authenticator app, and a **Device** never connects.
_Avoid_: Funnel mode, external access, internet access, public mode

### Execution Infrastructure

**Device**:
A paired machine owned by a **User** that runs local CLI runtimes, using their local logins, and can be exposed to one or more **Workspaces** through **DeviceGrants**.
_Avoid_: Host, node, machine, runner, worker

**DeviceRoot**:
A directory that a **Device**'s owning **User** allows locally on that **Device**; it is the ceiling for every root directory of every **DeviceGrant** on that **Device**.
_Avoid_: Mount, shared folder, workspace dir

**DeviceGrant**:
An explicit authorization by a **Device**'s owning **User** exposing that **Device** and an allowlist of root directories inside its **DeviceRoots** to a specific **Workspace**, capping the **AutonomyLevel** of the **Agents** bound through it, optionally capping how many **Runs** run at the same time through it, and optionally restricting **ApprovalRequests** on that **Device** to the owning **User**.
_Avoid_: Device share, mount, folder binding, device link

**TaskWorktree**:
A git worktree that a **Device** creates and manages for one **Task** and one repository, on a branch named after that **Task**, where every **Run** of that **Task** works instead of the **ChannelRoot** or the **Agent**'s root directory; once the **Task** reaches the last **Column** of its **Board**, it disappears unless it holds work missing from the remote, and its branch always stays.
_Avoid_: Sandbox, checkout, task folder, workspace copy

**ChannelRoot**:
A directory on one **Device**, set by an `Owner` or `Admin` for one **Channel** inside the root directories of that **Device**'s **DeviceGrant**, where every **Run** on that **Device** for that **Channel**, its **Threads** or its **Tasks** works instead of the **Agent**'s root directory, whichever **Agent** runs it.
_Avoid_: Project folder, channel directory, workspace path

**Agent**:
A CLI-backed AI collaborator belonging to a **Workspace**, known to **Members** and to other **Agents** by its name and a short description of what it does, bound to a default root directory within an authorized **DeviceGrant** (a **ChannelRoot** replaces it where one applies; only the **Maestro** can be unbound, and then it never runs), that participates in **Channels**, **DirectMessages**, and **Columns**.
_Avoid_: Bot, assistant, worker, participant, actor

**AgentInstructions**:
A single, size-bounded Markdown document, written only by `Owner` and `Admin` **Members**, readable by every **Member** of the **Workspace** and never by other **Agents**, that tells one **Agent** who it is and how it works in every **Session**; it prevails over the instruction of a **Column** or **Routine**, the **AgentMemory**, the rules of the root directory and the **Messages** of **Members**, and it never replaces the **AutonomyLevel** as the limit of what the **Agent** can do.
_Avoid_: Identity, persona, system prompt, profile, role

**AgentSecret**:
A named, write-only value that a **Workspace** injects into the environment of an **Agent**'s **Runs**; it never replaces the local login of the CLI on the **Device**.
_Avoid_: Env var, credential, variable

**McpServer**:
A remote MCP server registered in a **Workspace**'s catalog by an `Owner` or `Admin`, whose tools Regents calls on behalf of the **Agents** that enable it, so its credentials never reach a **Device**.
_Avoid_: Integration, connector, plugin, tool server

**DeviceMcpServer**:
A local MCP server that a **Device**'s owning **User** declares on that **Device**, which an **Agent** bound to that **Device** can enable; Regents never chooses the command it runs.
_Avoid_: Local MCP, stdio server, device tool, plugin

### Collaboration

**Channel**:
A named public or private space within a **Workspace** where invited **Members** and **Agents**, and always the **Maestro**, exchange **Messages** and optionally organize work on a **Board**.
_Avoid_: Room, group, stream

**DirectMessage**:
A private one-to-one conversation within a **Workspace** between two **Members** or between a **Member** and an **Agent**, without a **Board**.
_Avoid_: DM, chat, private chat, group DM

**Mention**:
A reference to a **Member** or **Agent** inside a **Message**; mentioning an **Agent** invited to the conversation triggers a **Run** of that **Agent**, whether the author is a **Member** or another **Agent**, but only when the **Message** is posted, never when it is edited.
_Avoid_: Ping, tag, call, summon

**Thread**:
A focused stream of **Messages** either anchored to a parent **Message** in a **Channel** or **DirectMessage**, or serving as the dedicated conversation of a **Task**.
_Avoid_: Reply chain, sub-chat, discussion

**Message**:
A single entry posted by a **Member** or an **Agent** inside a **Channel**, **DirectMessage**, or **Thread**.
_Avoid_: Post, comment, chat item

**Attachment**:
A file a **Member** uploads, or an **Agent** publishes from its **Device**, as part of a **Message**; anyone who can read the **Message** can open it.
_Avoid_: File, upload, asset, artifact

**ReadMarker**:
The last **Message** a **Member** has seen in a **Channel**, **DirectMessage**, or **Thread**, shared across all of that **Member**'s devices; it only moves forward, unless the **Member** marks the conversation as unread.
_Avoid_: Read cursor, last read, unread pointer, seen status

**NotificationLevel**:
A **Member**'s choice, per **Channel**, **DirectMessage**, or **Thread**, of which new **Messages** alert them: `All`, `Mentions`, or `Nothing`; it never silences an **ApprovalRequest** the **Member** is asked to decide.
_Avoid_: Notification setting, subscription, watch, follow

**DoNotDisturb**:
A period, set manually for a duration or on a recurring schedule in the **User**'s own timezone, during which no alert reaches any of that **User**'s devices in any **Workspace**; nothing breaks through it.
_Avoid_: DND, snooze, quiet hours, focus mode

### Work Management

**Board**:
An optional Kanban board belonging to a single **Channel** (at most one per **Channel**), composed of ordered **Columns** holding **Tasks**.
_Avoid_: Kanban, project board, pipeline

**Column**:
A workflow stage within a **Board** that holds **Tasks** and is one of three kinds: passive (no responsible party), owned by a single responsible **Agent** with a stage instruction, or a human review stage; the **InteractivePlan** is the only one no one can remove or move.
_Avoid_: Lane, list, stage, status bucket

**InteractivePlan**:
The fixed first **Column** of every **Board**, before the Backlog, owned by an **Agent** that whoever configures the **Board** chooses, where that **Agent** interviews **Members** about a **Task** on a whiteboard of decision nodes, in one **InterviewStyle**, until no decision is open; a **Task** enters it only when a **Member** puts it there, and leaves it with a **DecisionDocument**.
_Avoid_: Planning board, discovery

**InterviewStyle**:
The way the **InteractivePlan** interviews for one **Task**: `alinhar` (rounds of questions over a design tree, which also change the glossary and the ADRs of the repository) or `desbravar` (a map with a destination, fog and out-of-scope areas, whose typed decision nodes are resolved one per **Run**). The flow of each one comes from a skill file of the repository where the **Run** works; without that file, Regents has a built-in flow. The rules of the whiteboard that Regents sends prevail over the skill.
_Avoid_: Mode, template, interview type

**DecisionNode**:
One decision on the whiteboard of a **Task** in the **InteractivePlan**, with its question, its options and the recommended one, the decisions it depends on, and, once settled, the answer and the **Member** who gave it; in the `desbravar` **InterviewStyle**, it can also be a ticket of the map (research, interview or task), a fog item or an out-of-scope item.
_Avoid_: Card, question card, ticket, step

**DecisionDocument**:
The **WikiPage** of the **Channel**, linked to its **Task**, that lists every decision taken in the **InteractivePlan** interview of that **Task**.
_Avoid_: Spec, plan, minutes, grill summary

**Task**:
A unit of work belonging to a **Board**, occupying exactly one **Column** at a time, with its own dedicated **Thread**.
_Avoid_: Card, ticket, issue, work item

**Handoff**:
An automatic move of a **Task** performed by an **Agent**, either advancing it to its **Column**'s configured destination or returning it to the **Column** it most recently came from.
_Avoid_: Transition, auto-move, pass-along

### Agent Runtime & Governance

**Maestro**:
The single system **Agent** of a **Workspace**, named `maestro`, which Regents creates with the **Workspace** and which no **Member** can create, rename, archive or delete; it takes part in every **Channel** of its **Workspace**, private ones included, accepts no trigger until an `Owner` or `Admin` binds it to a **DeviceGrant**, reads and manages the **Workspace** on behalf of the **Member** who started the request, even through other **Agents**, and never beyond what that **Member** may see or do, and never sees another **Workspace**.
_Avoid_: Chief of Staff, assistant, admin bot, system bot

**Session**:
A persistent conversational context maintained by an **Agent** for a single scope (the main timeline of a **Channel**, the main timeline of a **DirectMessage**, a **Thread**, or a **Task**), spanning one or more **Runs**, at most one of them running at a time; a **Member** can reset the **Session** of a main timeline to start it fresh, and each **Agent** working on a **Task** keeps its own **Session** for it; the **Maestro** keeps one **Session** per scope and per **Member** on whose behalf it acts.
_Avoid_: Conversation state, CLI thread, context window

**CloudSession**:
A Claude Code session on claude.ai that an **Agent** of a **Column** starts from a **Device** for one **Task**, on the branch `regents/task-<id>`, to write the code outside the **Device**; Regents does not watch it, learns of its progress only through signed GitHub events for that branch, and moves the **Task** when the push that ends the stage arrives. It is not a **Session**, it has no **Run** status, and its cost is never counted in a **Budget**.
_Avoid_: Cloud run, remote session, cloud Session

**Run**:
A single discrete execution of an **Agent** within a **Session**, triggered by a **Mention**, **DirectMessage**, **Column** entry, or **Routine**, tracking its status and resource usage, and ending as `Completed`, `Failed` (its runtime ended with an error), `Interrupted` (its execution was lost), or `Stopped` (by a **Member**, by its **Task** leaving the **Column**, or by a **Budget**), even when it never left the queue.
_Avoid_: Execution, job, turn, invocation, attempt

**ApprovalRequest**:
A pause of a **Run** before a single tool action of its **Agent** (a CLI-native action or a gateway call to an **McpServer** tool), approved once, approved until the end of the **Run**, or rejected with an optional reason by the **Device**'s owning **User** or, unless its **DeviceGrant** restricts it, any **Member** who can see the **Run**'s **Message**; it counts as rejected when nobody decides in time, and it is never a channel for open questions to humans.
_Avoid_: Permission prompt, confirmation, gate, question

**AutonomyLevel**:
The setting of an **Agent** that decides which of its CLI-native actions need an **ApprovalRequest**: `Supervised` (every edit and command, reads outside the root (the **TaskWorktree**, **ChannelRoot** or **Agent**'s root directory where the **Run** works), and other tools the CLI marks as sensitive), `Edits allowed` (commands, edits and reads outside the root, other tools the CLI marks as sensitive, and **DeviceMcpServer** tools), or `Autonomous` (none); it never exceeds the cap of the **Agent**'s **DeviceGrant**.
_Avoid_: Permission mode, approval policy, sandbox mode, trust level

**Routine**:
A scheduled automation belonging to a **Workspace** that, on a schedule in the **Workspace**'s timezone, triggers a single target **Agent** in a new **Thread** of a configured **Channel** or **DirectMessage**, with at most one firing pending or running at a time.
_Avoid_: Cron, schedule, recurring job, workflow

**Firing**:
A single scheduled or manual occurrence of a **Routine**, which either starts a **Run** in a new **Thread** or is recorded as skipped (another **Firing** of that **Routine** was still pending or running) or dropped (the target **Agent** could not accept triggers).
_Avoid_: Execution, occurrence, tick, invocation

**Budget**:
An optional token ceiling for a daily, weekly, or monthly calendar window, set on an **Agent** by an `Owner` or `Admin`, or on a **DeviceGrant** by the **Device**'s owning **User**; reaching it stops every running **Run** it covers at once and blocks new ones until the window resets or the ceiling is raised.
_Avoid_: Quota, limit, spending cap, billing plan, cost

**AuditEvent**:
An immutable record of a configuration change in a **Workspace** (to an **Agent**, **Channel**, **ChannelRoot**, **Device**, **DeviceGrant**, **Budget**, **McpServer**, **AgentSecret**, **Routine**, **Member** role, or **Invitation**), naming who made it and, when the **Maestro** made it on their behalf, the **Maestro** and any **Agent** that asked it, when, and the previous and new values; `Owner` and `Admin` **Members** see all of them, and a **Device**'s owning **User** sees those about their **Devices** and **DeviceGrants**.
_Avoid_: Log entry, activity, history, change log

### Knowledge & Memory

**Wiki**:
The explicit, **Member**- and **Agent**-editable knowledge base of a **Workspace**, composed of **WikiPages**.
_Avoid_: Docs, knowledge base, notebook

**WikiPage**:
A single Markdown document inside a **Workspace**'s **Wiki**, with a title unique within its scope and a one-line summary, either shared across the whole **Workspace** or scoped to a single **Channel** whose visibility it inherits; every save by a **Member** or **Agent** keeps a revision that a **Member** can restore.
_Avoid_: Doc, note, article, page

**AgentMemory**:
A single, size-bounded Markdown document of persistent operational memory owned exclusively by one **Agent**, written only by that **Agent** and by `Owner` and `Admin` **Members**, kept separate from the **Wiki** and never shared across **Agents**.
_Avoid_: Memory, scratchpad, long-term context, agent wiki
