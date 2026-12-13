import type { Cli } from '@/lib/clis';

export type RunStatus = 'queued' | 'running' | 'completed' | 'failed' | 'interrupted' | 'stopped';
export type WaitReason = 'session_busy' | 'cap_reached' | 'device_offline' | 'root_busy';
/** How the native session of a `Run` began. */
export type SessionStart = 'resumed' | 'fresh' | 'reseeded';
export type RunCause =
    | 'member'
    | 'device_away'
    | 'process_lost'
    | 'task_moved'
    | 'task_paused'
    | 'column_changed'
    | 'budget';

/** The `Budget` that cut a `Run`, with its numbers at the moment of the cut. */
export type RunBudget = {
    scope: 'agent' | 'device_grant';
    window: 'daily' | 'weekly' | 'monthly';
    used: number;
    limit: number;
    resets_at: string;
    /** The `Workspace` zone; empty on a cut recorded before it was kept. */
    timezone: string;
};

/** An `Agent` the final text of a `Run` mentioned, which the chain limit kept from running. */
export type BlockedMention = { agent_id: number; name: string };

export type RunTokens = { input: number; cache_write: number; cache_read: number; output: number };

/** Why a `Run` that did not complete can never retry. `not_participant` comes only with the panel. */
export type RetryBlock = 'not_participant' | 'archived' | 'not_present' | 'task_left' | 'trigger_deleted';

/** The `run.updated` event of the stream, and the `run` of a `Message` of an `Agent`. */
export type RunPayload = {
    id: number;
    message_id: number;
    channel_id: number;
    agent_id: number;
    /** The CLI that wrote the reply. */
    cli: Cli;
    status: RunStatus;
    wait_reason: WaitReason | null;
    stopping: boolean;
    cause: RunCause | null;
    error: string | null;
    /** Only in a terminal status. */
    tokens: RunTokens | null;
    /** Only in a `Run` that a `Budget` cut. */
    budget: RunBudget | null;
    triggered_at: string;
    started_at: string | null;
    finished_at: string | null;
    /** The `Run` that this one retries, and its `Message`. */
    retry_of_id: number | null;
    retry_of_message_id: number | null;
    retry_block: RetryBlock | null;
    pending_approvals: number;
    blocked_mentions: BlockedMention[];
    /** The `McpServer`s that did not answer when the `Run` started. */
    warnings: string[];
    session_start: SessionStart | null;
    /** The first `Run` of its `Session`: no "Session nova" seal, because there is nothing to renew. */
    first_in_session: boolean;
};

/** What started a `Run`: a `Message`, a `Task` notice that moved it, or a `Firing` of a `Routine`. */
export type RunTriggerKind = 'message' | 'task' | 'firing';

/** The `Run` as the "Detalhes do `Run`" panel reads it. Only a reader of the conversation gets it. */
export type RunDetails = {
    id: number;
    trigger: RunTriggerKind;
    agent_name: string;
    device_name: string;
    cli: Cli;
    model: string | null;
    status: RunStatus;
    cause: RunCause | null;
    error: string | null;
    /** The end of the CLI's `stderr`, already without the `AgentSecret` values; `null` or empty when there was none. */
    stderr: string | null;
    exit_code: number | null;
    tokens: RunTokens;
    triggered_at: string;
    started_at: string | null;
    finished_at: string | null;
    retry_block: RetryBlock | null;
    last_retry: LastRetry | null;
};

/** The newest `Run` that came from "Reexecutar" on a `Run`, a retry of a retry included. `href` is its `Message`. */
export type LastRetry = { message_id: number; status: RunStatus; finished_at: string | null; href: string };

export type ToolState = 'running' | 'completed' | 'failed';
export type PlanState = 'pending' | 'in_progress' | 'completed';
export type PlanItem = { text: string; state: PlanState };

export type Part =
    | { type: 'text'; text: string }
    | { type: 'reasoning'; text: string }
    | { type: 'tool'; name: string; input: unknown; state: ToolState; output: string | null }
    | { type: 'plan'; items: PlanItem[] }
    | { type: 'unknown' };

/** A part of the `Message` of an `Agent`, as the server projects it. `open` is `true` while the part still grows. */
export type ProjectedPart = Part & { open: boolean };

export type RunEvent =
    | { kind: 'started'; native_session_id: string }
    | { kind: 'part.opened'; index: number; part: Part }
    | { kind: 'part.delta'; index: number; text: string }
    | { kind: 'part.closed'; index: number; part: Part }
    | { kind: 'plan.updated'; index: number; items: PlanItem[] }
    | { kind: 'approval.requested'; key: string }
    | { kind: 'finished'; result: 'completed' | 'failed' | 'stopped'; exit_code: number | null; error: string | null }
    | { kind: 'unknown' };

/** The `run.delta` event of the stream: the event with the number the daemon gave it. */
export type RunDelta = { run_id: number; message_id: number; sequence: number; event: RunEvent };

/** A `Run` in the "Runs" tab of an `Agent` or of a `Device`. Only a reader of the conversation gets `href` (its `Message`),
 * `details_url` (its panel), `error`, `asked` (the start of the request) and `last_retry`. */
export type RunRow = {
    id: number;
    agent_name: string;
    status: RunStatus;
    trigger: RunTriggerKind;
    scope: string;
    created_at: string;
    triggered_at: string;
    retry: boolean;
    started_at: string | null;
    finished_at: string | null;
    /** Input, cache write and output, as the `Budget` counts them; only in a terminal status. */
    tokens: number | null;
    href: string | null;
    details_url: string | null;
    error: string | null;
    asked: string | null;
    last_retry: LastRetry | null;
};

/** What the "Runs" tab sums over its window: every `Run` it lists, whatever the filter and the page. */
export type RunTotals = {
    window: 'daily' | 'weekly' | 'monthly';
    /** Only the statuses with a `Run` in the window. */
    statuses: { status: RunStatus; count: number }[];
    /** Input, cache write and output of those `Run`s. */
    tokens: number;
};

export type RunsPage = { runs: RunRow[]; has_more: boolean; totals: RunTotals | null };
