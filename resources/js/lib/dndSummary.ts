import { formatDate, type Locale, translate } from '@/lib/i18n';
import type { DndSummary, DndSummaryCounts } from '@/types/shell';

/** The counts as a phrase: "2 pedidos de aprovação (1 expirou), 3 menções". Empty counts leave no word. */
export function describeCounts(counts: DndSummaryCounts, locale: Locale = 'pt-BR'): string {
    const approvalDetail = [
        counts.approvals_pending > 0 ? translate(locale, 'dnd.pending', { count: counts.approvals_pending }) : '',
        counts.approvals_expired > 0 ? translate(locale, 'dnd.expired', { count: counts.approvals_expired }) : '',
        counts.approvals_decided > 0 ? translate(locale, 'dnd.decided', { count: counts.approvals_decided }) : '',
    ].filter(Boolean);
    const approvals =
        counts.approvals > 0
            ? `${translate(locale, 'dnd.approvals', { count: counts.approvals })}${
                  approvalDetail.length > 0 ? ` (${approvalDetail.join(', ')})` : ''
              }`
            : '';

    return [
        approvals,
        counts.mentions > 0 ? translate(locale, 'dnd.mentions', { count: counts.mentions }) : '',
        counts.direct_messages > 0 ? translate(locale, 'dnd.direct_messages', { count: counts.direct_messages }) : '',
        counts.run_failures > 0 ? translate(locale, 'dnd.run_failures', { count: counts.run_failures }) : '',
        counts.budgets > 0 ? translate(locale, 'dnd.budgets', { count: counts.budgets }) : '',
    ]
        .filter(Boolean)
        .join(', ');
}

function clock(timestamp: string, timezone: string, locale: Locale): string {
    const options: Intl.DateTimeFormatOptions = { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' };
    try {
        return formatDate(locale, timestamp, { ...options, timeZone: timezone });
    } catch {
        return formatDate(locale, timestamp, options);
    }
}

/** "22:00–08:00" in the zone of the `User`; a manual period has no known start, so it reads "até 08:00". */
export function periodLabel(summary: DndSummary, locale: Locale = 'pt-BR'): string {
    const end = clock(summary.to, summary.timezone, locale);

    return summary.from === null
        ? translate(locale, 'dnd.until', { end })
        : `${clock(summary.from, summary.timezone, locale)}–${end}`;
}

/** The browser remembers a closed notice by the end of its period, so the next period shows its own. */
export function dismissKey(summary: DndSummary): string {
    return `regents:dnd-summary:${summary.to}`;
}
