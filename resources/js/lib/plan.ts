import { useCallback, useEffect, useState } from 'react';

import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import type { Plan } from '@/types/board';

const headers = { Accept: 'application/json', 'Content-Type': 'application/json' };

/** The `Quadro` of a `Task`, read again on every `board.updated`. `null` while it loads or when the `Task` has none. */
export function usePlan(planUrl: string, enabled: boolean) {
    const [plan, setPlan] = useState<Plan | null>(null);
    const load = useCallback(async () => {
        if (!enabled) {
            return;
        }
        try {
            const response = await fetch(planUrl, { credentials: 'same-origin', headers });
            setPlan(response.ok ? ((await response.json()) as Plan) : null);
        } catch {
            // A failed read keeps the last `Quadro`; the next `board.updated` reads it again.
        }
    }, [planUrl, enabled]);
    useEffect(() => {
        void load();
    }, [load]);
    useStreamEvent('board.updated', () => void load());

    return { plan, setPlan, reload: load };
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
