# Host CLI Instance Administration and Explicit Tailscale Linking

A Regents instance has no instance-wide administrator role: the first `Owner` and first **Workspace** are created through a single-use setup token printed by the installer, every later **User** joins only by accepting an **Invitation**, any **User** may create a **Workspace**, and the actions that span every **Workspace** (password reset, disabling a **User**, a new setup link) exist only as `regents` commands on the host. A `Tailscale-User-Login` header signs a **User** in only after that **User**, already signed in with a password, explicitly links the login they are currently connected with; Regents never creates a **User** from the header and never links by matching email. We chose this because a **User** can be `Owner` in one **Workspace** and plain `Member` in another, so any in-app reset or takeover power held by a workspace `Admin` would reach across **Workspaces**, while whoever controls the host already controls the database and gains nothing from the CLI.

## Considered Options

- **In-app password reset by `Owner`/`Admin`**: Convenient without SMTP, but an `Admin` of one **Workspace** could take over the account of an `Owner` of another.
- **Instance operator role**: One more role and one more term, with no gain over the host CLI for a private instance inside a Tailnet.
- **First visitor becomes `Owner`**: Opens a race to any Tailnet peer between install and first visit.
- **JIT provisioning from `Tailscale-User-*`**: Anyone the node is shared with through Tailscale Sharing would get an account.
- **Auto-link when the Tailscale login equals a User's email**: Turns an email match into a credential.

## Consequences

- Every **User** has a password, so access never depends on the Tailscale node a person is using; a **User** with a linked Tailscale login can still sign in through the header and set a new password without the old one.
- A request whose header carries a login linked to a different **User** ends the current session; a header with no link is ignored.
- Regents needs no SMTP: **Invitations** and setup links are copied by hand, and changing a password signs out every other device.
