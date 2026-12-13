import type { Key } from '@/lib/i18n';
import type { MessagePayload } from '@/types/messages';
import type { EffectiveLevel } from '@/types/shell';

export type ColumnKind = 'passive' | 'agent' | 'review' | 'interactive_plan';

/** Starts a `Run` of its `Agent` on entry, as the server's `ColumnKind::runs_agent`. */
export function runsAgent(kind: ColumnKind | undefined): boolean {
    return kind === 'agent' || kind === 'interactive_plan';
}

export type TaskState =
    | 'idle'
    | 'paused'
    | 'review'
    | 'queued'
    | 'blocked'
    | 'running'
    | 'approval'
    | 'no_signal'
    | 'no_destination'
    | 'limit'
    | 'held'
    | 'rejected'
    | 'failed'
    | 'stopped'
    | 'not_started';

export const TASK_STATES: Record<TaskState, Key | null> = {
    idle: null,
    paused: 'task_state.paused',
    review: 'task_state.review',
    queued: 'task_state.queued',
    blocked: 'task_state.blocked',
    running: 'task_state.running',
    approval: 'task_state.approval',
    no_signal: 'task_state.no_signal',
    no_destination: 'task_state.no_destination',
    limit: 'task_state.limit',
    held: 'task_state.held',
    rejected: 'task_state.rejected',
    failed: 'task_state.failed',
    stopped: 'task_state.stopped',
    not_started: 'task_state.not_started',
};

/** A person has to act for the `Task` to move again. */
export function waitsForAPerson(state: TaskState): boolean {
    return !['idle', 'queued', 'blocked', 'running', 'approval', 'paused'].includes(state);
}

export type BoardColumn = {
    id: number;
    name: string;
    kind: ColumnKind;
    agent_id: number | null;
    instruction: string | null;
    next_column_id: number | null;
};

export type BoardTask = {
    id: number;
    column_id: number;
    title: string;
    description: string;
    state: TaskState;
    paused: boolean;
    handoffs: number;
    thread_id: number;
    /** The `Column`s it came through, the latest origin first. */
    path: number[];
};

export type Board = {
    id: number;
    channel_id: number;
    handoff_limit: number;
    can_configure: boolean;
    columns: BoardColumn[];
    tasks: BoardTask[];
};

/** The open drawer of a `Task`, from `?task=<id>`. */
export type OpenTask = {
    id: number;
    thread_id: number;
    messages: MessagePayload[];
    has_older: boolean;
    read_marker: { sequence: number | null; message_id: number | null } | null;
    notification_level: EffectiveLevel;
};

export type WaitingTask = {
    id: number;
    channel_id: number;
    channel_name: string;
    column: string;
    title: string;
    state: TaskState;
};
