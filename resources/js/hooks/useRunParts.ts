import { useCallback, useSyncExternalStore } from 'react';

import type { MessagePayload } from '@/types/messages';
import type { Part, ProjectedPart, RunDelta } from '@/types/runs';

/** What a tab knows about one `Run`: the parts it shows and the number of the last event they include. */
type Entry = {
    parts: ProjectedPart[];
    applied: number;
    /** Events that wait: they arrived while the props were pending, or ahead of a gap. */
    buffer: RunDelta[];
    /** The index of the open part that lost events in a reconnection, so its deltas are dropped. */
    gapPart: number | null;
};

const entries = new Map<number, Entry>();
const listeners = new Map<number, Set<() => void>>();
let rebasePending = false;

function set(runId: number, entry: Entry) {
    entries.set(runId, entry);
    for (const listener of listeners.get(runId) ?? []) {
        listener();
    }
}

function put(parts: ProjectedPart[], index: number, part: Part, open: boolean): ProjectedPart[] {
    const next = [...parts];
    while (next.length < index) {
        next.push({ type: 'unknown', open: false });
    }
    next[index] = { ...part, open };

    return next;
}

function applyEvent(entry: Entry, { sequence, event }: RunDelta): Entry {
    let { parts, gapPart } = entry;

    switch (event.kind) {
        case 'part.opened':
            parts = put(parts, event.index, event.part, true);
            break;
        case 'part.closed':
            parts = put(parts, event.index, event.part, false);
            gapPart = gapPart === event.index ? null : gapPart;
            break;
        case 'part.delta':
            if (event.index !== gapPart) {
                parts = parts.map((part, index) =>
                    index === event.index && (part.type === 'text' || part.type === 'reasoning')
                        ? { ...part, text: part.text + event.text }
                        : part,
                );
            }
            break;
        case 'plan.updated':
            parts = put(parts, event.index, { type: 'plan', items: event.items }, parts[event.index]?.open ?? true);
            break;
        case 'finished':
            parts = parts.map((part) => ({
                ...part,
                open: false,
                ...(part.type === 'tool' && part.state === 'running' ? { state: 'failed' as const } : {}),
            }));
            gapPart = null;
            break;
        default:
            break;
    }

    return { ...entry, parts, applied: sequence, gapPart };
}

/** Applies the buffered events that follow `applied` without a gap. */
function drain(entry: Entry): Entry {
    let current = entry;
    for (;;) {
        const next = current.buffer.find((delta) => delta.sequence === current.applied + 1);
        if (!next) {
            return current;
        }
        current = applyEvent({ ...current, buffer: current.buffer.filter((delta) => delta !== next) }, next);
    }
}

/** The open part of the projection shows "…": it lost events, and its `part.closed` brings the final content. */
function markGap(parts: ProjectedPart[]): { parts: ProjectedPart[]; gapPart: number | null } {
    const index = parts.findLastIndex((part) => part.open);
    if (index < 0) {
        return { parts, gapPart: null };
    }
    const part = parts[index];

    return {
        parts: parts.map((item, at) =>
            at === index && (part.type === 'text' || part.type === 'reasoning')
                ? { ...part, text: `${part.text}…` }
                : item,
        ),
        gapPart: index,
    };
}

export const runStore = {
    /** The stream just opened: until the props arrive, every event waits in its buffer. */
    beginRebase() {
        rebasePending = true;
    },

    endRebase() {
        rebasePending = false;
    },

    /** The props of the conversation arrived: the saved projection replaces what the tab held. */
    rebase(messages: MessagePayload[]) {
        for (const message of messages) {
            const runId = message.run?.id;
            if (runId === undefined || message.parts === null || message.last_event_sequence === null) {
                continue;
            }
            const local = entries.get(runId);
            const saved = message.last_event_sequence;
            // Without a reconnection, props older than what the tab already applied change nothing.
            if (!rebasePending && local && local.applied >= saved) {
                continue;
            }

            const waiting = (local?.buffer ?? [])
                .filter((delta) => delta.sequence > saved)
                .sort((a, b) => a.sequence - b.sequence);
            let entry: Entry = { parts: message.parts, applied: saved, buffer: waiting, gapPart: null };
            if (waiting.length > 0 && waiting[0].sequence > saved + 1) {
                entry = { ...entry, ...markGap(entry.parts), applied: waiting[0].sequence - 1 };
            }
            set(runId, drain(entry));
        }
        rebasePending = false;
    },

    receive(delta: RunDelta) {
        const entry = entries.get(delta.run_id) ?? { parts: [], applied: 0, buffer: [], gapPart: null };
        if (rebasePending || delta.sequence > entry.applied + 1) {
            if (!entry.buffer.some((waiting) => waiting.sequence === delta.sequence)) {
                set(delta.run_id, { ...entry, buffer: [...entry.buffer, delta] });
            }
        } else if (delta.sequence === entry.applied + 1) {
            set(delta.run_id, drain(applyEvent(entry, delta)));
        }
    },

    subscribe(runId: number, listener: () => void) {
        const registered = listeners.get(runId) ?? new Set<() => void>();
        listeners.set(runId, registered.add(listener));

        return () => {
            registered.delete(listener);
        };
    },

    get(runId: number) {
        return entries.get(runId);
    },
};

/** The parts of a `Run` as the stream keeps them; `fallback` (the props) until the stream has something newer. */
export function useRunParts(runId: number | undefined, fallback: ProjectedPart[]): ProjectedPart[] {
    const subscribe = useCallback(
        (listener: () => void) => (runId === undefined ? () => {} : runStore.subscribe(runId, listener)),
        [runId],
    );
    const entry = useSyncExternalStore(subscribe, () => (runId === undefined ? undefined : runStore.get(runId)));

    return entry && entry.applied > 0 ? entry.parts : fallback;
}
