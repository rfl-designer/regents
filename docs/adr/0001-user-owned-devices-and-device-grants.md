# User-Owned Devices Shared via DeviceGrants

A **Device** belongs to the **User** who pairs it rather than to a **Workspace**, and is exposed to one or more **Workspaces** through explicit **DeviceGrants** that allowlist root directories and optionally restrict **ApprovalRequests** to the **Device** owner. We chose this over **Workspace**-owned **Devices** so a person can pair a personal machine once across multiple **Workspaces** (e.g., work and personal) without letting **Workspace** `Admins` point **Agents** at arbitrary paths on that machine.

## Considered Options

- **Workspace-owned Devices**: Simpler single-tenant ownership and natural for shared team servers, but forces re-pairing the same personal machine across **Workspaces** and grants **Workspace** `Admins` implicit authority over a **Member**'s personal filesystem.
- **Hybrid ownership (User-owned and ownerless Workspace-owned Devices)**: Covers both personal machines and shared servers natively, but doubles ownership, pairing, and revocation paths in v1; a shared server can instead be paired by the **User** who administers it.

## Consequences

- Every **Agent** binds to a root directory inside an authorized **DeviceGrant**, never directly to an unconstrained **Device** path.
- Revoking a **DeviceGrant** or removing its owning **User** from a **Workspace** pauses/detaches affected **Agents** without deleting their history, **Tasks**, or **AgentMemory**.
- A **DeviceGrant**'s approval restriction ("**Device** owner only") acts as a safety ceiling that overrides a more permissive **Agent** approval policy.
- Shared team servers in v1 require a designated custodian **User**; transferring a **Device** between **Users** is deferred past v1.
