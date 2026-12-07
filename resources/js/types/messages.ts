import type { Kit } from '@/types/agents';
import type { ApprovalPayload } from '@/types/approvals';
import type { ProjectedPart, RunPayload } from '@/types/runs';
import type { ConversationKind, DirectInfo } from '@/types/shell';

export type MemberAuthor = { type: 'member'; member_id: number; name: string };
export type AgentAuthor = { type: 'agent'; agent_id: number; name: string; kit: Kit };

export type ConversationRef = {
    id: number;
    root_id: number;
    kind: ConversationKind;
    direct: DirectInfo | null;
    thread_parent_message_id: number | null;
};

export type MessagePayload = {
    id: number;
    channel_id: number;
    sequence: number;
    author: MemberAuthor | AgentAuthor;
    body: string;
    client_id: string | null;
    created_at: string;
    run: RunPayload | null;
    /** The projection of the `Run`, only in a `Message` of an `Agent`. */
    parts: ProjectedPart[] | null;
    last_event_sequence: number | null;
    /** The `ApprovalRequest`s of the `Run`, only in a `Message` of an `Agent`. */
    approvals: ApprovalPayload[] | null;
    conversation: ConversationRef;
};

/** A `Message` the server hasn't confirmed yet. */
export type PendingMessage = { client_id: string; body: string; failed: boolean };
