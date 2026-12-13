import type { Onboarding } from '@/lib/onboarding';
import type { WaitingTask } from '@/types/board';
import type { AgentItem, Kit } from '@/types/agents';
import type { ApprovalPayload } from '@/types/approvals';
import type { RunCause, RunStatus } from '@/types/runs';

export type MemberRole = 'owner' | 'admin' | 'member';

export type ChannelVisibility = 'public' | 'private';

export type ConversationKind = 'channel' | 'direct' | 'thread';

export type DirectInfo = {
    members: { id: number; name: string; removed: boolean }[];
    agent: {
        id: number;
        name: string;
        kit: Kit;
        paused: boolean;
        /** `null` for the `Maestro` before it is bound to a `Device`. */
        device_name: string | null;
        owner_name: string | null;
    } | null;
};

/** `timezone`: the zone the schedules and the `Budget` windows turn in. */
export type WorkspaceItem = { id: number; name: string; timezone: string };

export type NotificationLevel = 'all' | 'mentions' | 'nothing';

/** The level that counts for the `Member` in a conversation, and whether it is the default or their choice. */
/** `until`: when a silence ends; null for the default and for a silence that lasts until the `Member` turns it off. */
export type EffectiveLevel = { level: NotificationLevel; is_default: boolean; until: string | null };

/** `mention_count`: the unread `Message`s that mention the `Member`. */
export type ChannelItem = {
    id: number;
    name: string;
    visibility: ChannelVisibility;
    unread_count: number;
    mention_count: number;
    notification_level: NotificationLevel;
    muted_until: string | null;
};

export type DirectItem = {
    id: number;
    direct: DirectInfo;
    unread_count: number;
    mention_count: number;
    notification_level: NotificationLevel;
    muted_until: string | null;
};

/** An entry of "Atenção imediata" that is not an `ApprovalRequest` or a waiting `Task`. */
export type AttentionItem =
    | { kind: 'mention' | 'direct'; channel_id: number; label: string; count: number; url: string }
    | {
          kind: 'run_end';
          run_id: number;
          channel_id: number;
          agent: string;
          status: RunStatus;
          cause: RunCause | null;
          label: string;
          url: string;
      }
    | {
          kind: 'budget';
          scope: 'agent' | 'device_grant';
          /** The `Agent` (with `@`) or the `Device`. */
          name: string;
          used: number;
          limit: number;
          percent: number;
          exhausted: boolean;
          window: 'daily' | 'weekly' | 'monthly';
          resets_when: string;
          url: string;
      };

export type Shell = {
    workspace: WorkspaceItem;
    workspaces: WorkspaceItem[];
    member: { id: number; name: string; handle: string; role: MemberRole };
    channels: ChannelItem[];
    /** The `DirectMessage`s of this `Member` with a `Message`, the most recently active first. */
    direct_messages: DirectItem[];
    agents: AgentItem[];
    /** The `Pending` requests that this `Member` may decide, soonest deadline first. */
    attention: ApprovalPayload[];
    /** The `Task`s of the `Channel`s of the `Member` that wait for a person. */
    waiting_tasks: WaitingTask[];
    /** Mentions, `DirectMessage`s, `Run`s that ended badly and `Budget`s that wait for this `Member`. */
    attention_items: AttentionItem[];
    /** The entries of "Atenção imediata" in every `Workspace` of the `User`, as the server counted them. */
    attention_total: number;
    attention_by_workspace: { workspace_id: number; count: number }[];
    /** The `User` owns a `Device` and no browser of theirs takes push. */
    enable_notifications: boolean;
    /** The active `Routine`s whose destination this `Member` sees. */
    routine_count: number;
    /** Whether the `DoNotDisturb` of the `User` holds now. */
    do_not_disturb: boolean;
    /** A manual period holds now; "Desligar" ends it. */
    do_not_disturb_manual: boolean;
    /** The sidebar offers "Silenciar" for a time. */
    channel_mute: boolean;
    channel_files: boolean;
    recent_searches: boolean;
    /** The "Detalhes do Run" panel offers "Copiar detalhes". */
    run_copy: boolean;
    /** The first-use guide: null for whoever is not an `Owner`, and once every step is done and it is hidden. */
    onboarding: Onboarding | null;
    /** What arrived while the last `DoNotDisturb` period held; null when no period ended in 24 h or nothing came. */
    dnd_summary: DndSummary | null;
};

export type DndSummaryCounts = {
    approvals: number;
    approvals_pending: number;
    approvals_expired: number;
    approvals_decided: number;
    mentions: number;
    direct_messages: number;
    run_failures: number;
    budgets: number;
};

export type DndSummary = {
    /** Null for a manual period: only its end is known. */
    from: string | null;
    to: string;
    timezone: string;
    totals: DndSummaryCounts;
    workspaces: ({ workspace_id: number; name: string } & DndSummaryCounts)[];
};
