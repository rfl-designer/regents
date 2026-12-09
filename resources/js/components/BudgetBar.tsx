import type { BudgetUsage, BudgetWindow } from '@/types/budgets';

export const WINDOW_LABEL: Record<BudgetWindow, string> = {
    daily: 'diário',
    weekly: 'semanal',
    monthly: 'mensal',
};

const NUMBER = new Intl.NumberFormat('pt-BR');

/** Neutral below 80%, warning from 80%, danger at the ceiling. */
function fillClass(ratio: number): string {
    if (ratio >= 1) {
        return 'bg-danger';
    }

    return ratio >= 0.8 ? 'bg-(--warn-fg)' : 'bg-muted';
}

/** "usado / limite" of a `Budget`, with the window and when it turns. `label` names the scope for assistive tech. */
export default function BudgetBar({ budget, label }: { budget: BudgetUsage; label: string }) {
    const ratio = budget.used / budget.limit;
    const text = `${NUMBER.format(budget.used)} / ${NUMBER.format(budget.limit)} tokens`;
    const turn = `${WINDOW_LABEL[budget.window]} · volta ${budget.resets_when}`;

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
                {ratio >= 1 && ' · esgotado'}
            </p>
        </div>
    );
}
