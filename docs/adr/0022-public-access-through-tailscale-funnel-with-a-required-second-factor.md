# Public Access Through Tailscale Funnel With a Required Second Factor

A Regents instance stays private to its Tailnet by default, but its host can switch on **PublicAccess**: `tailscale serve` then also answers on the public internet through Tailscale Funnel, at the same `ts.net` address, so a **User** without Tailscale reaches the web app with no open port on the host, no own domain and no second `APP_URL`. A request that arrives through Funnel carries no `Tailscale-User-*` identity, so it signs in only with a password and a TOTP code; a session that never passed TOTP asks for the code before it serves a Funnel request, and every `/device/*` route still refuses Funnel. We chose this because an account taken over from the internet can make **Agents** run commands on **Devices**, so a password alone is too little on the public path, while a **User** who never leaves the Tailnet should not pay for a risk that only the public path brings.

## Considered Options

- **Refuse every Funnel request with `403`**: What Regents did since ADR 0007, when the Tailnet was the only access control and a second factor had no reason to exist. Dropped because a **User** without Tailscale could not reach the instance at all.
- **Own domain behind a reverse proxy on the host**: Free choice of address, but it opens a port, needs DNS and a certificate, and gives the instance two addresses.
- **Tailscale Sharing of the node**: No change to the app, but every outside person still installs Tailscale.
- **Password only on the public path**: The smallest scope, but one leaked password opens the account from anywhere.
- **TOTP for every User**: Safest, but it burdens every instance, including those that never switch on **PublicAccess**.
- **Devices through Funnel too**: Frees a **Device** from the Tailnet, but puts pairing and the command channel on the internet; left for a separate decision.

## Consequences

- The login rate limit keys on the client address that `serve` forwards, because `serve` is the only peer the app sees.
- An **Invitation** or setup link accepted through Funnel enrolls TOTP in the same flow, or the new **User** could not sign in.
- A **User** who loses the TOTP device gets it removed only through a `regents` command on the host, like a password reset (ADR 0007); the command prints a single-use link, valid for 24 hours, where that **User** types the password and enrolls a new TOTP, so a **User** without Tailscale gets back in without a password-only door on the internet.
- Every password has at least 12 characters.
