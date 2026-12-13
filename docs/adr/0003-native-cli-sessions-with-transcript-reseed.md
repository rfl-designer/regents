# Native CLI Sessions with Transcript Reseed

Each **Session** points to a native session of the **Agent**'s CLI (`claude` session id, `codex` thread id, `agy` conversation id), and every **Run** resumes it by that id. The CLI keeps the history and does its own compaction. On each **Run**, Regents sends only the triggering **Message**s and the delta of other participants' **Message**s since that **Agent**'s last **Run** in the scope. We chose this over rebuilding the context from **Message**s on every **Run**, because native sessions keep prompt caching, tool-call history and CLI compaction, which a rebuilt transcript loses.

Native sessions cannot move across CLIs, and they live on one **Device**. When the **Agent**'s CLI or root directory changes, or the **Device** can no longer find the native session, the **Session** gets a new native session that is seeded with the scope's transcript (the last 50 **Message**s). A model change within the same CLI keeps the native session. A reset by a **Member** starts a new native session without a transcript.

## Considered Options

- **Context rebuilt by Regents on every Run**: Portable across CLIs and **Device**s, but loses caching and tool history, and duplicates the CLI's compaction.

## Consequences

- One CLI process per **Run**, closed when the **Run** ends. Together with one active **Run** per **Session** (ADR 0019), this means no two processes ever resume the same native session, which would lose messages in `claude`.
- Mid-turn steering is not used in v1. **Message**s that arrive during a **Run** are grouped into the next **Run**'s input, so the three CLIs behave the same way.
