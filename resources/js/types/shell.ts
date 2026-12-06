import type { AgentItem } from '@/types/agents';
import type { ApprovalPayload } from '@/types/approvals';

export type MemberRole = 'owner' | 'admin' | 'member';

export type ChannelVisibility = 'public' | 'private';

export type WorkspaceItem = { id: number; name: string };

export type ChannelItem = { id: number; name: string; visibility: ChannelVisibility; unread_count: number };

export type Shell = {
    workspace: WorkspaceItem;
    workspaces: WorkspaceItem[];
    member: { id: number; name: string; role: MemberRole };
    channels: ChannelItem[];
    agents: AgentItem[];
    /** The `Pending` requests that this `Member` may decide, soonest deadline first. */
    attention: ApprovalPayload[];
};
