import { useCallback, useEffect, useState, useSyncExternalStore } from 'react';

import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import type { DecisionNode, NodeKind, Plan } from '@/types/board';

const headers = { Accept: 'application/json', 'Content-Type': 'application/json' };

/**
 * The `Quadro` of a `Task`, read again on every `board.updated`. `null` while it loads or when the `Task` has none. A
 * failed read keeps the last `Quadro` and sets `failed`, so the screen can offer to read it again.
 */
export function usePlan(planUrl: string, enabled: boolean) {
    const [plan, setPlan] = useState<Plan | null>(null);
    const [failed, setFailed] = useState(false);
    const [reads] = useState(planReads);
    const load = useCallback(async () => {
        if (!enabled) {
            return;
        }
        const read = reads.start();
        try {
            const response = await fetch(planUrl, { credentials: 'same-origin', headers });
            const next = response.ok ? ((await response.json()) as Plan) : null;
            if (!reads.current(read)) {
                return;
            }
            if (next || response.status === 404) {
                setPlan(next);
            }
            setFailed(!response.ok && response.status !== 404);
        } catch {
            if (reads.current(read)) {
                setFailed(true);
            }
        }
    }, [planUrl, enabled, reads]);
    useEffect(() => {
        void load();
    }, [load]);
    useStreamEvent('board.updated', () => void load());
    const apply = useCallback(
        (next: Plan) => {
            reads.supersede();
            setFailed(false);
            setPlan(next);
        },
        [reads],
    );

    return { plan, setPlan: apply, reload: load, failed };
}

/**
 * The order of the answers that carry a `Quadro`: a read applies only if no later read started and no action
 * answered since it started, so a slow `GET` never brings back the `Quadro` before a sent round.
 */
export function planReads() {
    let latest = 0;

    return {
        start: () => ++latest,
        current: (read: number) => read === latest,
        supersede: () => {
            latest += 1;
        },
    };
}

/** An action of a `Member` on the `Quadro`: the new `Quadro`, or the message of the refusal. */
export async function planAction(
    url: string,
    method: 'POST' | 'PUT' | 'DELETE',
    body?: Record<string, unknown>,
): Promise<{ plan: Plan } | { error: string }> {
    try {
        const response = await fetch(url, {
            method,
            credentials: 'same-origin',
            headers,
            body: body ? JSON.stringify(body) : undefined,
        });
        const read = (await response.json().catch(() => ({}))) as Plan & {
            message?: string;
            errors?: Record<string, string[]>;
        };
        if (response.ok) {
            return { plan: read };
        }
        const first = read.errors ? Object.values(read.errors)[0]?.[0] : undefined;

        return { error: first ?? read.message ?? String(response.status) };
    } catch {
        return { error: 'offline' };
    }
}

const ANSWERED_KINDS: NodeKind[] = ['question', 'prototype', 'task'];

/** A node of the Fronteira: open, of a kind a `Member` answers, with every dependency settled. */
export function onFrontier(node: DecisionNode, nodes: DecisionNode[]): boolean {
    if (node.situation !== 'open' || !ANSWERED_KINDS.includes(node.kind)) {
        return false;
    }

    return node.depends_on.every((id) => nodes.find((other) => other.id === id)?.situation === 'settled');
}

export function draftCount(plan: Plan): number {
    return plan.nodes.filter((node) => node.draft !== null).length;
}

export type PlacedNode = { node: DecisionNode; depth: number };

/** Dependencies first, the lower id on a tie: a node that waits for others never comes before them. */
function topological(nodes: DecisionNode[]): DecisionNode[] {
    const ids = new Set(nodes.map((node) => node.id));
    const placed = new Set<number>();
    const left = [...nodes].sort((a, b) => a.id - b.id);
    const ordered: DecisionNode[] = [];
    while (left.length > 0) {
        const at = left.findIndex((node) => node.depends_on.every((id) => !ids.has(id) || placed.has(id)));
        const [next] = left.splice(at === -1 ? 0 : at, 1);
        ordered.push(next);
        placed.add(next.id);
    }

    return ordered;
}

/**
 * The `Quadro` as a list: in the order of the dependencies, each question of a `grilling` ticket right under it, and
 * the fog and the nodes out of scope apart, at the end.
 */
export function orderNodes(nodes: DecisionNode[]): {
    main: PlacedNode[];
    fog: DecisionNode[];
    outOfScope: DecisionNode[];
} {
    const byId = (a: DecisionNode, b: DecisionNode) => a.id - b.id;
    const main = nodes.filter((node) => node.situation !== 'fog' && node.situation !== 'out_of_scope');
    const mainIds = new Set(main.map((node) => node.id));
    const isChild = (node: DecisionNode) => node.parent_id !== null && mainIds.has(node.parent_id);
    const placed: PlacedNode[] = [];
    for (const node of topological(main.filter((item) => !isChild(item)))) {
        placed.push({ node, depth: 0 });
        const children = main.filter((child) => child.parent_id === node.id);
        placed.push(...topological(children).map((child) => ({ node: child, depth: 1 })));
    }

    return {
        main: placed,
        fog: nodes.filter((node) => node.situation === 'fog').sort(byId),
        outOfScope: nodes.filter((node) => node.situation === 'out_of_scope').sort(byId),
    };
}

/** The nodes the Member can still answer in this round, in the order of the list: on the frontier and with no draft. */
export function toAnswer(plan: Plan): DecisionNode[] {
    if (!plan.editable || plan.state !== 'open') {
        return [];
    }

    return orderNodes(plan.nodes)
        .main.map(({ node }) => node)
        .filter((node) => onFrontier(node, plan.nodes) && node.draft === null && node.answered_round === null);
}

/**
 * Draft writes still on the way and texts typed but not saved yet, each in the scope of its Quadro: a round waits for
 * the ones of its own Quadro. The writes of one node go one after the other, so the last one the Member made wins.
 */
type Write = { scope: string; write: Promise<boolean> };
type Save = { scope: string; save: () => Promise<boolean> };
const lastWrite = new Map<number, Write>();
const unsaved = new Map<number, Save>();

/** Starts the write after the one of the node on the way. If it fails and is still the last, `retry` stays pending. */
export function trackDraft(
    scope: string,
    nodeId: number,
    start: () => Promise<boolean>,
    retry: () => Promise<boolean>,
): Promise<boolean> {
    const before = lastWrite.get(nodeId)?.write ?? Promise.resolve(true);
    const write = before.then(start);
    lastWrite.set(nodeId, { scope, write });
    void write.then((ok) => {
        if (lastWrite.get(nodeId)?.write !== write) {
            return;
        }
        lastWrite.delete(nodeId);
        if (!ok && !unsaved.has(nodeId)) {
            unsaved.set(nodeId, { scope, save: retry });
        }
    });

    return write;
}

/** Sends `request` in the queue of the node; if it fails, the same request waits for the next round. */
export function sendDraft(scope: string, nodeId: number, request: () => Promise<boolean>): Promise<boolean> {
    const attempt = (): Promise<boolean> => trackDraft(scope, nodeId, request, attempt);

    return attempt();
}

/** A write of the node is on the way, so the server may hold a draft the screen does not show yet. */
export function writing(nodeId: number): boolean {
    return lastWrite.has(nodeId);
}

/** The save of a text typed on a node and not saved yet, or `null` once it is saved. */
export function holdUnsaved(scope: string, nodeId: number, save: (() => Promise<boolean>) | null): void {
    if (save) {
        unsaved.set(nodeId, { scope, save });
    } else {
        unsaved.delete(nodeId);
    }
}

/**
 * Saves every typed text and waits for every draft write of the Quadro, so the round sends what the screen shows.
 * `false` when a save failed: the round must not go without it.
 */
export async function settleDrafts(scope: string): Promise<boolean> {
    const saves = [...unsaved].filter(([, held]) => held.scope === scope);
    for (const [nodeId] of saves) {
        unsaved.delete(nodeId);
    }
    const writes = [...lastWrite.values()].filter((held) => held.scope === scope).map((held) => held.write);
    const results = await Promise.all([...saves.map(([, held]) => held.save()), ...writes]);

    return results.every(Boolean);
}

/** The Quadros whose round is on the way: no card takes a new answer until the server replies. */
const sendingRounds = new Set<string>();
const roundListeners = new Set<() => void>();

export function lockRound(scope: string, locked: boolean): void {
    if (locked) {
        sendingRounds.add(scope);
    } else {
        sendingRounds.delete(scope);
    }
    roundListeners.forEach((listener) => listener());
}

export function roundLocked(scope: string): boolean {
    return sendingRounds.has(scope);
}

export function useRoundLocked(scope: string): boolean {
    return useSyncExternalStore(
        (listener) => {
            roundListeners.add(listener);
            return () => roundListeners.delete(listener);
        },
        () => sendingRounds.has(scope),
        () => sendingRounds.has(scope),
    );
}

/** The last round this screen sent, so the receipt survives a switch between Grafo and Lista. */
let lastSent: { planId: number; round: number; at: number } | null = null;
export const RECEIPT_MS = 5000;

export function rememberSent(planId: number, round: number): void {
    lastSent = { planId, round, at: Date.now() };
}

export function recentSent(planId: number): { round: number; left: number } | null {
    if (!lastSent || lastSent.planId !== planId) {
        return null;
    }
    const left = RECEIPT_MS - (Date.now() - lastSent.at);

    return left > 0 ? { round: lastSent.round, left } : null;
}

/** The nodes that became `settled` since the last render: only a real decision gets the motion of one. */
export function newlySettled(before: ReadonlySet<number> | null, plan: Plan): Set<number> {
    if (before === null) {
        return new Set();
    }

    return new Set(
        plan.nodes.filter((node) => node.situation === 'settled' && !before.has(node.id)).map((node) => node.id),
    );
}

export function settledIds(plan: Plan): Set<number> {
    return new Set(plan.nodes.filter((node) => node.situation === 'settled').map((node) => node.id));
}

export function prefersMotion(): boolean {
    return !window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}
