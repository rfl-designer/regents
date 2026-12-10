import { useEffect, useState } from 'react';

import { describeCounts, dismissKey, periodLabel } from '@/lib/dndSummary';
import { useI18n } from '@/lib/i18n';
import type { DndSummary } from '@/types/shell';

/**
 * What arrived while the `DoNotDisturb` held, inside "Atenção imediata". The server derives it; closing it is a
 * choice of this browser alone, kept by the end of the period.
 */
export default function DndSummaryNotice({ summary }: { summary: DndSummary }) {
    const { locale, t } = useI18n();
    const key = dismissKey(summary);
    const [closed, setClosed] = useState<boolean | null>(null);
    useEffect(() => {
        try {
            setClosed(localStorage.getItem(key) !== null);
        } catch {
            setClosed(false);
        }
    }, [key]);

    if (closed !== false) {
        return null;
    }

    const close = () => {
        setClosed(true);
        try {
            localStorage.setItem(key, '1');
        } catch {
            // Without storage the notice returns on the next visit.
        }
    };
    const several = summary.workspaces.length > 1;

    return (
        <div
            role="note"
            className="flex items-start gap-2 rounded-lg border border-line bg-canvas py-1 pr-1 pl-3 text-xs text-muted"
        >
            <svg
                viewBox="0 0 24 24"
                className="mt-2.5 size-3.5 shrink-0 text-(--warn-fg)"
                fill="currentColor"
                aria-hidden="true"
            >
                <path d="M20.5 14.5A8.5 8.5 0 0 1 9.5 3.5a8.5 8.5 0 1 0 11 11Z" />
            </svg>
            <div className="min-w-0 flex-1 py-2 leading-snug">
                <p>
                    {t('dnd.while', {
                        period: periodLabel(summary, locale),
                        counts: describeCounts(summary.totals, locale),
                    })}
                </p>
                {several && (
                    <ul className="mt-1 flex flex-col gap-0.5">
                        {summary.workspaces.map((workspace) => (
                            <li key={workspace.workspace_id} className="truncate">
                                {workspace.name}: {describeCounts(workspace, locale)}
                            </li>
                        ))}
                    </ul>
                )}
            </div>
            <button
                type="button"
                onClick={close}
                aria-label={t('dnd.close')}
                className="flex size-11 shrink-0 items-center justify-center rounded-lg text-muted hover:text-ink"
            >
                <svg
                    viewBox="0 0 24 24"
                    className="size-4"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="2"
                    strokeLinecap="round"
                    aria-hidden="true"
                >
                    <path d="M6 6l12 12M18 6 6 18" />
                </svg>
            </button>
        </div>
    );
}
