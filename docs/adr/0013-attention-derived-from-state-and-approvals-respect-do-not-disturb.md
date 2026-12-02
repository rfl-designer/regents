# Attention Derived from State, and Approval Alerts Respect DoNotDisturb

The "Atenção imediata" inbox, the app badge and the Web Push alerts carry no state of their own: they are computed from what already exists (pending **ApprovalRequests** a **Member** can decide, **Mentions**, **DirectMessages** and **Run** failures past the **ReadMarker**, and **Budgets** at 80% or 100%), so "seen" always means the **ReadMarker** moved, and a push is only a side effect of an event. A push for an **ApprovalRequest** ignores the **NotificationLevel** of the conversation and leaves at once, but it never breaks through **DoNotDisturb**: an approval nobody answers expires as a rejection (ADR 0009), which is the safe outcome, and **DoNotDisturb** is an explicit choice of the **User**.

## Considered Options

- **A `Notification` entity with its own feed and read state (GitHub style)**: A second "unread" next to the **ReadMarker** that drifts from it, needs its own sync across devices, and duplicates what the conversation already shows.
- **ApprovalRequests break through DoNotDisturb**: Wakes the **Device** owner at night for a **Routine** that the expiry already rejects safely; a per-**User** toggle adds a setting for a case the default already covers.

## Consequences

- Pushes from **Messages** wait about 60 seconds and are cancelled when the **ReadMarker** passes the **Message**; only **ApprovalRequest** pushes leave at once, with one reminder 10 minutes before expiry.
- A **Run** that ends `Failed`, `Interrupted` or `Stopped` by `budget` alerts the human at the origin of its trigger chain; a **Routine** has no owner, so its **Firings** alert only through each **Member**'s **NotificationLevel**.
- A **Budget** at 80% is an inbox item without push for whoever set it; at 100% it also sends one push per window. This replaces the "no 80% alert" consequence of ADR 0011.
- Web Push travels through the browser vendors' push services, encrypted end to end, so the server needs outbound internet access for alerts to arrive.
