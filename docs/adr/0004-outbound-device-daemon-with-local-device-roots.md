# Outbound Device Daemon with Local DeviceRoots

Each **Device** runs the `regents-device` daemon, which opens an outbound `wss://<node>.ts.net` connection to the Regents server with its own revocable token, obtained through a device authorization flow approved by the owning **User** in the browser. Pairing a **Device** gives the server code execution as that **User**, so the daemon keeps a local allowlist of **DeviceRoots**, set by the owner on the machine itself, and refuses any working directory outside it (after `realpath`), whatever the server asks. We chose this over a server-side allowlist alone because the server lives on a VPS, and a compromised server must not be able to point **Agents** at arbitrary paths on a personal machine.

## Considered Options

- **SSH from the server to the Device**: No daemon to ship, but it needs inbound access, SSH keys held by the server, and gives no place to buffer streams, report CLI inventory, or enforce **DeviceRoots** locally.
- **Server-side DeviceGrant allowlist only**: One place to configure folders, but the only barrier between a compromised server and the owner's home directory.
- **A daemon inside the Regents container**: Would let the Docker host act as a **Device** without setup, but puts CLIs and their logins inside the image. The VPS becomes a **Device** by running the same daemon on the host instead.

## Consequences

- A **DeviceRoot** is not a sandbox: the CLI can still run shell commands outside it. Containment beyond the working directory is the job of **ApprovalRequests**.
- The CLIs use the **Device**'s local logins. **AgentSecrets** cannot carry CLI credentials or override `PATH`, `HOME`, `SHELL`, `LD_*`, `DYLD_*`, `NODE_OPTIONS` or `*_PROXY`, so a `Workspace` `Admin` cannot swap the credential or the loader on another **User**'s machine.
- A CLI process survives a network drop: the daemon buffers numbered events and resends them after reconnecting. A **Run** whose process is gone, or whose **Device** stays away for 10 minutes, becomes `Interrupted` and is never retried automatically.
