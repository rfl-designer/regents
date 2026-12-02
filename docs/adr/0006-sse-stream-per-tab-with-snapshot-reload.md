# SSE Stream per Tab with Snapshot Reload

Each browser tab opens one Server-Sent Events stream per **Workspace**, fed by Redis Pub/Sub, and every write (posting a **Message**, moving a **Task**, stopping or approving a **Run**) goes through ordinary HTTP. While a **Run** streams, the server keeps only a projection of its **Message** in Postgres (written when a part closes and about once per second), and there is no event log and no replay: on (re)connect the tab opens the stream first, then reloads the visible props and drops deltas whose **Run** sequence number it already has. We chose this over Reverb because the traffic is one-way once writes are HTTP and presence is out of v1, and because Reverb would add a separate process, route every delta through a queued job and an HTTP API capped at 10 KB, and still need the same reload path, since it does not replay missed events.

## Considered Options

- **Reverb (Pusher protocol, `laravel reverb:start`)**: Brings client events and presence channels, but runs as a second process with its own port, keys and Tailscale Serve route, keeps state in memory in one process, and replays only the last event of `cache-*` channels.
- **Short replay buffer (Redis Streams + `Last-Event-ID`)**: Avoids a reload after brief drops, but adds a second recovery path that still needs the reload for longer gaps.
- **Append-only event log per Run**: Enables full audit and replay of tool calls, but that belongs to the observability decision, not to live delivery.

## Consequences

- A slow tab never blocks a **Run**: when its bounded buffer fills, the server closes the stream and the tab reconnects through the reload path.
- A membership change closes the stream so the tab reconnects with its new scope; the stream carries summary events for every visible conversation and content deltas only for the conversations the tab has open.
- Each server process holds one Redis subscriber and fans out in memory, because every `subscribe` in `laravel-rust` opens a dedicated Redis connection.
- Live co-editing of a **WikiPage** or **Member** presence, if ever needed, adds a bidirectional channel for that feature alone without changing this protocol.
