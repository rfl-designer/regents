# HTTP LLM Providers Run as Device Daemon Adapters

When direct HTTP LLM providers (OpenAI, Anthropic, Gemini, Ollama) arrive in v2, each one runs as one more adapter of the `regents-device` daemon, next to `claude`, `codex` and `agy`, and never on the server. The API key lives in the daemon's local config on the **Device**, set by its owning **User** on the machine like the **DeviceRoots**, and the daemon reports only which providers are available, as it reports its CLI inventory. We chose this because every v1 invariant then holds unchanged: the **Agent** stays bound to a root directory of a **DeviceGrant**, the **Device**'s owner pays and caps it with a **Budget** (ADR 0011), and **AutonomyLevel**, **ApprovalRequests** and the `regents` MCP bridge (ADR 0008) work the same way. v1 reserves nothing for it: the **Agent**'s CLI choice is already its runtime kind, and v2 adds a value to it.

## Considered Options

- **Provider on the server, with no folder**: Fits conversational **Agents** (a **Wiki** curator, a lint **Routine**) without a **Device**, but needs an **Agent** without a **DeviceGrant**, a **Workspace**-owned key, and a **Workspace**-level **Budget**, which ADR 0011 rejects. A conversational **Agent** can bind to any folder instead, for example on the VPS **Device**.
- **Conversation history kept on the server**: Survives a **Device** change, but adds a second record beside the **Message** projection (ADR 0006) and makes the server own compaction.

## Consequences

- The adapter keeps the conversation history on the **Device** under an opaque id, which the **Session** stores like a native CLI session id; the reseed rules of ADR 0003 apply unchanged, and the adapter does its own compaction.
- **Run** statuses keep their meaning: `Failed` is a provider error after the adapter's retries, `Interrupted` is a daemon restart or a **Device** away for 10 minutes. An **ApprovalRequest** holds the adapter's loop in memory with the 30-minute expiry of ADR 0009.
- The **Budget** token count (ADR 0011) and the part schema of ADR 0006 do not change; the adapter never emits `plan`, and a new part kind is an additive schema version.
- The API key is never an **AgentSecret**, as ADR 0004 already forbids runtime credentials there.
- The harness that gives the provider file and shell tools is a v2 decision: a Regents-owned loop, or a third-party harness that speaks ACP added as one more CLI.
