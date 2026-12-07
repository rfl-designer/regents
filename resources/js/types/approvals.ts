import type { Kit } from '@/types/agents';
import type { ConversationKind } from '@/types/shell';

export type ApprovalKind = 'command' | 'edit' | 'tool';
export type ApprovalState = 'pending' | 'approved' | 'rejected' | 'expired' | 'cancelled';

/** `input` is a string when the daemon cut a JSON longer than 64 KB. */
export type ApprovalAction =
    | { kind: 'command'; command: string }
    | { kind: 'edit'; path: string; diff: string | null; input: unknown }
    | { kind: 'tool'; name: string; input: unknown };

/** The `approval.updated` event of the stream, and each item of `approvals` in a `Message` of an `Agent`. */
export type ApprovalPayload = {
    id: number;
    run_id: number;
    message_id: number;
    agent: { id: number; name: string; kit: Kit };
    part_index: number | null;
    kind: ApprovalKind;
    action: ApprovalAction;
    cli_reason: string | null;
    session_rules: string[];
    state: ApprovalState;
    scope: 'once' | 'run' | null;
    decided_by: string | null;
    decided_at: string | null;
    rejection_reason: string | null;
    expires_at: string;
    device_name: string;
    root: string;
    owner_name: string;
    channel: { id: number; name: string } | null;
    /** `#name`, `DirectMessage com @agent`, or `DirectMessage`/`Channel privado` for a viewer who does not participate. */
    conversation_label: string;
    conversation_kind: ConversationKind;
    /** Set when the `Run` is in a `Thread` and `channel` is not `null`; `channel` is then the root conversation. */
    thread_id: number | null;
    thread_parent_message_id: number | null;
    /** The conversation is the `Thread` of this `Task`. */
    task_id: number | null;
    can_decide: boolean;
};
