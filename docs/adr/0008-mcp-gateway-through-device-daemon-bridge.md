# MCP Gateway Through the Device Daemon Bridge

Every **Run** gets exactly one MCP server, `regents`, a `stdio` bridge (`regents-device mcp --run <id>`) that the daemon spawns next to the CLI and that forwards calls over the daemon's existing `wss` connection. Behind it, the Regents server answers its native tools and proxies every **McpServer** of the **Workspace**, exposing their tools under a namespace (e.g. `github__create_issue`). We chose this because the CLI can run shell commands and read its own environment: any token or **McpServer** credential handed to the CLI is readable by the **Agent** and sits on another **User**'s machine. With the gateway, credentials stay on the server, and risk levels (`allowed`, `approval`, `blocked`) are enforced in one place, the same way for `claude`, `codex` and `agy`.

## Considered Options

- **HTTP MCP endpoint on the server with a Run token**: Less work in the daemon, but the token lives in the CLI's environment, and `agy acp` needs `--process-per-session` for HTTP MCP.
- **McpServers configured directly in each CLI**: No proxy to build, but credentials reach every **Device**, and each CLI has its own approval model, so the policy would exist three times.

## Consequences

- The daemon always passes a strict MCP config (`--strict-mcp-config`, `--ignore-user-config`, explicit `mcpServers` in `agy acp`), so a repository's `.mcp.json` and the user's global CLI config never load in a **Run**.
- The daemon pre-allows `mcp__regents__*` in each CLI's permissions, because the gateway already applies the policy.
- **DeviceMcpServers** go straight to the CLI and bypass the gateway. They stay under the CLI's own permission controls and **ApprovalRequests**, not under the gateway's risk levels.
- The bridge's authority ends with its **Run**, and it acts as the **Agent** itself, never as the **Member** who triggered it.
- An **McpServer** that is down when a **Run** starts leaves the **Run** running without its tools, with a visible warning on the **Message**.

Amended by ADR 0016 for the Maestro.
