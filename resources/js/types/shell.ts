import type { WaitingTask } from '@/types/board';
import type { AgentItem, Kit } from '@/types/agents';
import type { ApprovalPayload } from '@/types/approvals';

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
        device_name: string;
        owner_name: string;
    } | null;
};

/** `timezone`: the zone the schedules and the `Budget` windows turn in. */
export type WorkspaceItem = { id: number; name: string; timezone: string };

export type NotificationLevel = 'all' | 'mentions' | 'nothing';

/** The level that counts for the `Member` in a conversation, and whether it is the default or their choice. */
export type EffectiveLevel = { level: NotificationLevel; is_default: boolean };

/** `mention_count`: the unread `Message`s that mention the `Member`. */
export type ChannelItem = {
    id: number;
    name: string;
    visibility: ChannelVisibility;
    unread_count: number;
    mention_count: number;
    notification_level: NotificationLevel;
};

export type DirectItem = {
    id: number;
    direct: DirectInfo;
    unread_count: number;
    mention_count: number;
    notification_level: NotificationLevel;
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
    /** The active `Routine`s whose destination this `Member` sees. */
    routine_count: number;
    /** Whether the `DoNotDisturb` of the `User` holds now. */
    do_not_disturb: boolean;
};
