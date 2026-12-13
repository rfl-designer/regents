# The Maestro Acts and Reads on Behalf of the Origin Member

The **Maestro** has management tools, any **Member** can mention it, and it takes part in every **Channel**, private ones included. So that nobody gains through the **Maestro** a power or a read that the screen refuses them, each tool of the **Maestro** checks the permission of the origin **Member** of the **Run** (who wrote the first **Message** of the chain, who created the **Routine**, or the last **Member** who moved or created the **Task**), and not a permission of its own. A chain of **Agents** never goes beyond the permission of whoever started it. Without an origin **Member**, the **Maestro** does not use the management tools. The **AuditEvent** names that **Member** as its author and the **Maestro** as "via". The **Maestro** keeps one **Session** per scope and per origin **Member**, so that what it read for one **Member** does not stay in the native session that another **Member** resumes. We accept one risk: the single **AgentMemory** of the **Maestro** can carry content from a private **Channel** into another.

This ADR amends ADR 0008 for the **Maestro** only: the bridge still acts as the **Agent** and never as the **Member**, but each tool of the **Maestro** limits what it does and what it reads to the permission of the origin **Member**.

## Considered Options

- **Admin power with an ApprovalRequest**: Each request of a plain **Member** waits for an `Admin`, and the **ApprovalRequest**, today a tool gate per **Device**, takes on a new role.
- **Admin power with no gate**: Any **Member** creates `Autonomous` **Agents** through the **Maestro**.
- **Maestro only in public Channels, and in private ones by invitation**: Removes the **AgentMemory** risk, but the owner wants the **Maestro** in every **Channel**.
- **No management tools when an Agent asks**: Simpler, but an **Agent** of a **Column** cannot ask the **Maestro** for help.
- **Permission of the creator of the Board's Channel**: The **Board** does not record who created it, and old **Channels** such as #geral have no creator.
- **One Session per scope, with the risk accepted**: Simpler, but the text of a private **Channel** stays in the native session that another **Member** resumes.
- **A new native session on every Run**: Closes the leak, but each **Run** pays the whole reseed (ADR 0003) in tokens and in time.

## Consequences

- ADR 0008 gains the line "Amended by ADR 0016 for the Maestro."
- ADR 0014 stays: the **Maestro** runs only on a **Device** of a **DeviceGrant**; an unbound **Maestro** does not run.
- ADR 0002 stays: the **Maestro** runs one **Run** at a time, in one queue for the whole **Workspace**, also with one **Session** per origin **Member**.
- Management tools go through the MCP gateway and ask for no **ApprovalRequest**; the **AutonomyLevel** of the **Maestro** applies only to the native actions of the CLI on the **Device**.
- The default instructions ask the **Maestro** not to write the content of private **Channels** into its **AgentMemory**; nothing in the code prevents it.
