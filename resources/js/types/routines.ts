import type { Kit } from '@/types/agents';
import type { BudgetUsage } from '@/types/budgets';
import type { ChannelVisibility, ConversationKind } from '@/types/shell';

export type FiringStatus =
    | 'pending'
    | 'running'
    | 'completed'
    | 'failed'
    | 'stopped'
    | 'stopped_by_budget'
    | 'skipped'
    | 'dropped';

export type RoutineDestination = {
    id: number;
    kind: ConversationKind;
    visibility: ChannelVisibility;
    /** "#produto", or "DirectMessage com @nora". */
    label: string;
};

/** A row of the list, and the head of the detail. */
export type RoutineItem = {
    id: number;
    name: string;
    cron: string;
    /** "A cada hora", "Todo dia às 09:00", "Dias úteis às 09:00", "Toda segunda às 09:00", or the cron itself. */
    schedule: string;
    paused: boolean;
    pause_reason: string | null;
    /** ISO; null while paused. */
    next_at: string | null;
    agent: { id: number; name: string; kit: Kit };
    destination: RoutineDestination;
    last_status: FiringStatus | null;
    last_firing_at: string | null;
    can_edit: boolean;
};

/** An `Agent` the viewer may pick as the target. */
export type RoutineAgentOption = {
    id: number;
    name: string;
    kit: Kit;
    paused: boolean;
    /** The effective level; `supervised` asks for the warning. */
    autonomy: 'supervised' | 'edits_allowed' | 'autonomous';
    budget: BudgetUsage | null;
};

/** A conversation the viewer sees, where these `Agent`s take part. */
export type RoutineDestinationOption = RoutineDestination & { agent_ids: number[] };

export type RoutineDetail = RoutineItem & {
    instruction: string;
    created_at: string;
    creator: { id: number; name: string };
    /** The target `Agent` with its autonomy and `Budget`, for the warning and the bar of the form. */
    target: RoutineAgentOption;
};

export type RoutineFiring = {
    id: number;
    scheduled_at: string;
    manual: boolean;
    status: FiringStatus;
    /** Why a `Firing` was skipped or dropped. */
    reason: string | null;
    /** `input + cache_write + output` of the `Run`. */
    tokens: number | null;
    thread_url: string | null;
};

/** The Laravel paginator, 50 per page, on `?page=`. */
export type Paginated<T> = {
    data: T[];
    current_page: number;
    last_page: number;
    per_page: number;
    total: number;
    prev_page_url: string | null;
    next_page_url: string | null;
};

/** `GET /workspaces/{w}/routines/schedule?cron=...`: the answer while the person types a cron. */
export type SchedulePreview = { schedule: string; upcoming: string[]; error: string | null };
