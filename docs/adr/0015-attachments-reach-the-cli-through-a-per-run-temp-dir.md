# Attachments Reach the CLI Through a Per-Run Temp Dir

**Attachments** are stored on a Docker volume of the Regents server (only their metadata is in Postgres), and when a **Run** needs one (in its trigger, its delta, its reseed, or through `fetch_attachment`), the daemon downloads it over its `wss` connection into a temporary directory of that **Run**, outside the **DeviceGrant** root, gives its path in the prompt, and deletes the directory when the **Run** ends. Images also go as native image input (`image` blocks in `claude` and `agy`, `localImage` in `codex`). We chose this because the three CLIs already read local files well and accept images natively, while the user's repository must stay clean and MCP support for binary content differs between the CLIs.

## Considered Options

- **Files written under `.regents/` inside the root**: No extra read permission needed, but it pollutes the user's repository and its `git status`, and an **Agent** can commit the files.
- **Only an MCP tool (`read_attachment`) that returns the content**: One path for all CLIs, but binary and image content over MCP is handled differently by `claude`, `codex` and `agy`, and large files would pass through the model's context.
- **Files stored in Postgres**: One thing to back up, but large blobs bloat the database and `pg_dump`.

## Consequences

- The daemon must grant read access to the temp dir on every start and resume: `--add-dir` in `claude` (it does not persist across `--resume`), `--add-dir` or `additionalDirectories` in `agy`; `codex` reads outside the root by default.
- `post_message(attachments: [path])` reads files through the `regents` bridge on the **Device**, and only from the **DeviceGrant** root or the **Run**'s temp dir, so an **Agent** cannot publish files such as `~/.ssh` through an **Attachment**.
- The server volume is part of the daily backup and of `regents upgrade` (ADR 0007), and `regents status` shows its usage, since v1 has no storage quota.
