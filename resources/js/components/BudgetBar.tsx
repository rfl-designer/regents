import { usePage } from '@inertiajs/react';

import { resetsWhen } from '@/lib/budgets';
import { type Key, useI18n } from '@/lib/i18n';
import type { BudgetUsage, BudgetWindow } from '@/types/budgets';
import type { Shell } from '@/types/shell';

export const WINDOW_LABEL: Record<BudgetWindow, Key> = {
    daily: 'budget.daily',
    weekly: 'budget.weekly',
    monthly: 'budget.monthly',
};

/** Neutral below 80%, warning from 80%, danger at the ceiling. */
function fillClass(ratio: number): string {
    if (ratio >= 1) {
        return 'bg-danger';
    }

    return ratio >= 0.8 ? 'bg-(--warn-fg)' : 'bg-muted';
}

/** "usado / limite" of a `Budget`, with the window and when it turns. `label` names the scope for assistive tech. */
export default function BudgetBar({ budget, label }: { budget: BudgetUsage; label: string }) {
    const { locale, t, number } = useI18n();
    const { shell } = usePage<{ shell: Shell }>().props;
    const ratio = budget.used / budget.limit;
    const text = t('budget.usage', { used: number(budget.used), limit: number(budget.limit) });
    const when = resetsWhen(budget.window, budget.resets_at, shell.workspace.timezone, locale);
    const turn = t('budget.turn', { window: t(WINDOW_LABEL[budget.window]), when });

    return (
        <div className="flex flex-col gap-1.5 text-sm">
            <div className="flex flex-wrap items-baseline justify-between gap-x-3">
                <span className="font-medium">{label}</span>
                <span className={ratio >= 1 ? 'text-danger' : ratio >= 0.8 ? 'text-(--warn-fg)' : 'text-muted'}>
                    {turn}
                </span>
            </div>
            <div
                role="meter"
                aria-label={label}
                aria-valuemin={0}
                aria-valuemax={budget.limit}
                aria-valuenow={Math.min(budget.used, budget.limit)}
                aria-valuetext={`${text}, ${turn}`}
                className="h-2 w-full overflow-hidden rounded-full bg-line"
            >
                <div className={`h-full ${fillClass(ratio)}`} style={{ width: `${Math.min(ratio, 1) * 100}%` }} />
            </div>
            <p className="text-muted tabular-nums">
                {text}
                {ratio >= 1 && ` · ${t('budget.exhausted')}`}
            </p>
        </div>
    );
}
