import type { Kit } from '@/types/agents';
import type { ApprovalPayload } from '@/types/approvals';
import type { ProjectedPart, RunPayload } from '@/types/runs';
import type { ConversationKind, DirectInfo } from '@/types/shell';

export type MemberAuthor = { type: 'member'; member_id: number; name: string };
export type AgentAuthor = {
    type: 'agent';
    agent_id: number;
    name: string;
    kit: Kit;
    archived: boolean;
};

/** The root `Message` of a `Firing`: `body` is the instruction. */
/** `routine_id` and `creator_name` are null once the `Routine` is deleted. */
export type RoutineAuthor = { type: 'routine'; routine_id: number | null; name: string; creator_name: string | null };

/** A notice of the system: a `Message` that no one wrote. */
export type SystemAuthor = { type: 'system' };

export type ConversationRef = {
    id: number;
    root_id: number;
    kind: ConversationKind;
    direct: DirectInfo | null;
    thread_parent_message_id: number | null;
};

/** The `Thread` link under a root `Message`. `unread_count` is `null` without a `ReadMarker` in the `Thread`. */
export type ThreadSummary = {
    id: number;
    parent_message_id: number;
    reply_count: number;
    last_reply_at: string;
    /** The authors of the 5 latest replies, each once, the latest first. */
    authors: (MemberAuthor | AgentAuthor)[];
    unread_count: number | null;
};

/** A file of a `Message`. `url` is the authenticated route that serves the bytes. */
export type AttachmentPayload = {
    id: number;
    name: string;
    size: number;
    content_type: string;
    width: number | null;
    height: number | null;
    url: string;
};

export type MessagePayload = {
    id: number;
    channel_id: number;
    sequence: number;
    author: MemberAuthor | AgentAuthor | SystemAuthor | RoutineAuthor;
    body: string;
    attachments: AttachmentPayload[];
    client_id: string | null;
    created_at: string;
    /** When the author last changed the text: the `Message` shows "(editada)". */
    edited_at: string | null;
    /** With a value, the `Message` shows only "Mensagem apagada", with its author and this date. */
    deleted_at: string | null;
    run: RunPayload | null;
    /** The projection of the `Run`, only in a `Message` of an `Agent`. */
    parts: ProjectedPart[] | null;
    last_event_sequence: number | null;
    /** The `ApprovalRequest`s of the `Run`, only in a `Message` of an `Agent`. */
    approvals: ApprovalPayload[] | null;
    conversation: ConversationRef;
    thread: ThreadSummary | null;
};

/** What `message.updated` carries after an edit or a deletion: the page merges it into the `Message` it holds. */
export type MessageChange = Pick<
    MessagePayload,
    'id' | 'channel_id' | 'body' | 'edited_at' | 'deleted_at' | 'attachments'
>;

/** What the `Composer` hands over to publish: `attachment_ids` are uploads already on the server. */
export type OutgoingMessage = { client_id: string; body: string; attachment_ids: number[] };

/** A `Message` the server hasn't confirmed yet. */
export type PendingMessage = OutgoingMessage & {
    failed: boolean;
};
