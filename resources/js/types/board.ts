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

export type InterviewStyle = 'wayfinder' | 'grill_me' | 'grill_with_docs';
export type PlanState = 'open' | 'closing' | 'confirmed' | 'closed';
export type NodeKind = 'question' | 'research' | 'prototype' | 'grilling' | 'task';
export type NodeSituation = 'open' | 'settled' | 'fog' | 'out_of_scope' | 'discarded';

/** How the interface writes each `InterviewStyle`. */
export const STYLE_LABELS: Record<InterviewStyle, string> = {
    wayfinder: 'wayfinder',
    grill_me: 'grill-me',
    grill_with_docs: 'grill-with-docs',
};

export type NamedMember = { id: number; name: string };

export type NodeOption = { key: string; label: string; consequence: string };

/** A `Dúvida` of a `Member` on a node, or the answer of the `Agent` to one. */
export type NodeDoubt = {
    id: number;
    text: string;
    author: string;
    /** The `Dúvida` of a `Member` the `Agent` answered. */
    answered: boolean;
    /** An answer of the `Agent`: it follows the `Dúvida` it answers. */
    from_agent: boolean;
};

export type DecisionNode = {
    id: number;
    kind: NodeKind;
    situation: NodeSituation;
    parent_id: number | null;
    depends_on: number[];
    title: string;
    question: string;
    options: NodeOption[];
    recommended: string | null;
    reason: string | null;
    resolution: string | null;
    answer_option: string | null;
    answer_text: string | null;
    answered_by: NamedMember | null;
    answered_round: number | null;
    draft: { option: string | null; text: string | null; member: NamedMember } | null;
    doubts?: NodeDoubt[];
};

/** The `Quadro` of a `Task`, as `GET .../tasks/{task}/plan` gives it. */
export type Plan = {
    id: number;
    task_id: number;
    style: InterviewStyle;
    state: PlanState;
    round: number;
    destination: string | null;
    /** The `Task` is in the InteractivePlan and the `Quadro` takes answers. */
    editable: boolean;
    /** The `Task` is in the InteractivePlan. */
    here: boolean;
    closing_summary?: string | null;
    wiki_page: { id: number; title: string } | null;
    nodes: DecisionNode[];
};
