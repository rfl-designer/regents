import { useCallback, useSyncExternalStore } from 'react';

import type { ApprovalPayload } from '@/types/approvals';
import type { MessagePayload } from '@/types/messages';

/** What a tab knows about the `ApprovalRequest`s of each `Message` of an `Agent`, in order of creation. */
const entries = new Map<number, ApprovalPayload[]>();
const listeners = new Map<number, Set<() => void>>();

function set(messageId: number, approvals: ApprovalPayload[]) {
    entries.set(messageId, approvals);
    for (const listener of listeners.get(messageId) ?? []) {
        listener();
    }
}

export const approvalStore = {
    /** The props arrived: they replace what the tab held for each `Message` of an `Agent`. */
    rebase(messages: MessagePayload[]) {
        for (const message of messages) {
            if (message.approvals !== null) {
                set(message.id, message.approvals);
            }
        }
    },

    /** Swaps the request by its `id`, or adds it to its `Message`. A request that ended never goes back to `pending`. */
    apply(payload: ApprovalPayload) {
        const current = entries.get(payload.message_id) ?? [];
        const known = current.find((approval) => approval.id === payload.id);
        if (known && known.state !== 'pending' && payload.state === 'pending') {
            return;
        }

        set(
            payload.message_id,
            known
                ? current.map((approval) => (approval.id === payload.id ? payload : approval))
                : [...current, payload].sort((a, b) => a.id - b.id),
        );
    },

    subscribe(messageId: number, listener: () => void) {
        const registered = listeners.get(messageId) ?? new Set<() => void>();
        listeners.set(messageId, registered.add(listener));

        return () => {
            registered.delete(listener);
        };
    },

    get(messageId: number) {
        return entries.get(messageId);
    },
};

/** The requests of a `Message` as the stream keeps them; `fallback` (the props) until the store has the `Message`. */
export function useApprovals(messageId: number, fallback: ApprovalPayload[]): ApprovalPayload[] {
    const subscribe = useCallback((listener: () => void) => approvalStore.subscribe(messageId, listener), [messageId]);

    return useSyncExternalStore(subscribe, () => approvalStore.get(messageId)) ?? fallback;
}
