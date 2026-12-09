import type { DndSummary, DndSummaryCounts } from '@/types/shell';

function plural(count: number, one: string, many: string): string {
    return `${count} ${count === 1 ? one : many}`;
}

/** The counts as a phrase: "2 pedidos de aprovação (1 expirou), 3 menções". Empty counts leave no word. */
export function describeCounts(counts: DndSummaryCounts): string {
    const approvalDetail = [
        counts.approvals_pending > 0 ? plural(counts.approvals_pending, 'pendente', 'pendentes') : '',
        counts.approvals_expired > 0 ? plural(counts.approvals_expired, 'expirou', 'expiraram') : '',
        counts.approvals_decided > 0 ? plural(counts.approvals_decided, 'já decidido', 'já decididos') : '',
    ].filter(Boolean);
    const approvals =
        counts.approvals > 0
            ? `${plural(counts.approvals, 'pedido de aprovação', 'pedidos de aprovação')}${
                  approvalDetail.length > 0 ? ` (${approvalDetail.join(', ')})` : ''
              }`
            : '';

    return [
        approvals,
        counts.mentions > 0 ? plural(counts.mentions, 'menção', 'menções') : '',
        counts.direct_messages > 0 ? plural(counts.direct_messages, 'mensagem direta', 'mensagens diretas') : '',
        counts.run_failures > 0 ? plural(counts.run_failures, 'falha de Run', 'falhas de Run') : '',
        counts.budgets > 0 ? plural(counts.budgets, 'Budget em 100%', 'Budgets em 100%') : '',
    ]
        .filter(Boolean)
        .join(', ');
}

function clock(timestamp: string, timezone: string): string {
    try {
        return new Intl.DateTimeFormat('pt-BR', {
            hour: '2-digit',
            minute: '2-digit',
            hourCycle: 'h23',
            timeZone: timezone,
        }).format(new Date(timestamp));
    } catch {
        return new Intl.DateTimeFormat('pt-BR', { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' }).format(
            new Date(timestamp),
        );
    }
}

/** "22:00–08:00" in the zone of the `User`; a manual period has no known start, so it reads "até 08:00". */
export function periodLabel(summary: DndSummary): string {
    const end = clock(summary.to, summary.timezone);

    return summary.from === null ? `até ${end}` : `${clock(summary.from, summary.timezone)}–${end}`;
}

/** The browser remembers a closed notice by the end of its period, so the next period shows its own. */
export function dismissKey(summary: DndSummary): string {
    return `regents:dnd-summary:${summary.to}`;
}
