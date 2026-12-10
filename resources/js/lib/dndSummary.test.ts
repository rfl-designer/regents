import { expect, test } from 'vite-plus/test';

import { describeCounts, dismissKey, periodLabel } from '@/lib/dndSummary';
import type { DndSummary, DndSummaryCounts } from '@/types/shell';

const none: DndSummaryCounts = {
    approvals: 0,
    approvals_pending: 0,
    approvals_expired: 0,
    approvals_decided: 0,
    mentions: 0,
    direct_messages: 0,
    run_failures: 0,
    budgets: 0,
};

test('the counts read as one phrase and skip what is zero', () => {
    expect(
        describeCounts({
            ...none,
            approvals: 2,
            approvals_expired: 1,
            approvals_decided: 1,
            mentions: 3,
            direct_messages: 1,
        }),
    ).toBe('2 pedidos de aprovação (1 expirou, 1 já decidido), 3 menções, 1 mensagem direta');
});

test('the singular and the plural of each kind', () => {
    expect(describeCounts({ ...none, run_failures: 1, budgets: 2 })).toBe('1 falha de Run, 2 Budgets em 100%');
});

const summary: DndSummary = {
    from: '2026-12-11T01:00:00Z',
    to: '2026-12-11T11:00:00Z',
    timezone: 'America/Sao_Paulo',
    totals: none,
    workspaces: [],
};

test('the period is shown in the zone of the user', () => {
    expect(periodLabel(summary)).toBe('22:00–08:00');
    expect(periodLabel({ ...summary, from: null })).toBe('até 08:00');
});

test('the memory of a closed notice is keyed by the end of the period', () => {
    expect(dismissKey(summary)).toBe('regents:dnd-summary:2026-12-11T11:00:00Z');
});

test('the same counts read in English with their own plural', () => {
    expect(describeCounts({ ...none, approvals: 2, approvals_expired: 1, mentions: 1 }, 'en')).toBe(
        '2 approval requests (1 expired), 1 mention',
    );
    expect(periodLabel({ ...summary, from: null }, 'en')).toBe('until 08:00');
});
