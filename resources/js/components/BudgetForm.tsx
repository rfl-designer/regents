import { useForm } from '@inertiajs/react';

import { Problem, fieldClass } from '@/components/AgentFormParts';
import { WINDOW_LABEL } from '@/components/BudgetBar';
import type { BudgetUsage, BudgetWindow } from '@/types/budgets';

const NUMBER = new Intl.NumberFormat('pt-BR');

/** "2.000.000 tokens por janela", so a long ceiling reads at a glance. */
function tokensText(value: string): string {
    const tokens = Number(value);

    return value.trim() === '' || !Number.isFinite(tokens) ? 'Sem teto' : `${NUMBER.format(tokens)} tokens por janela`;
}

type Fields = { budget_tokens: string; budget_window: BudgetWindow };

/** Sets or clears the ceiling of a `Budget` at `url`. An empty ceiling means no `Budget`. */
export default function BudgetForm({
    url,
    budget,
    title,
    onDone,
}: {
    url: string;
    budget: BudgetUsage | null;
    title: string;
    onDone?: () => void;
}) {
    const form = useForm<Fields>({
        budget_tokens: budget ? String(budget.limit) : '',
        budget_window: budget?.window ?? 'daily',
    });
    const errors: Partial<Record<string, string>> = form.errors;
    const submit = (event: { preventDefault: () => void }) => {
        event.preventDefault();
        form.transform(({ budget_tokens, budget_window }) => ({
            budget_tokens: budget_tokens.trim() === '' ? null : Number(budget_tokens),
            budget_window,
        }));
        form.put(url, { preserveScroll: true, onSuccess: onDone });
    };

    return (
        // noValidate: the server answers in pt-BR, instead of the browser.
        <form onSubmit={submit} noValidate className="flex flex-col gap-3">
            <h3 className="text-sm font-medium">{title}</h3>
            <div className="flex flex-wrap gap-3">
                <label className="flex min-w-0 flex-1 basis-40 flex-col gap-1.5 text-sm font-medium">
                    Teto de tokens
                    <input
                        name="budget_tokens"
                        type="number"
                        inputMode="numeric"
                        min={1000}
                        max={1000000000}
                        step={1}
                        value={form.data.budget_tokens}
                        onChange={(event) => form.setData('budget_tokens', event.target.value)}
                        placeholder="sem Budget"
                        className={`${fieldClass} font-mono`}
                    />
                    <span className="text-xs font-normal text-muted tabular-nums">
                        {tokensText(form.data.budget_tokens)}
                    </span>
                    <Problem text={errors.budget_tokens} />
                </label>
                <label className="flex min-w-0 flex-1 basis-40 flex-col gap-1.5 text-sm font-medium">
                    Janela
                    <select
                        name="budget_window"
                        value={form.data.budget_window}
                        onChange={(event) => form.setData('budget_window', event.target.value as BudgetWindow)}
                        className={fieldClass}
                    >
                        {(Object.keys(WINDOW_LABEL) as BudgetWindow[]).map((window) => (
                            <option key={window} value={window}>
                                {WINDOW_LABEL[window]}
                            </option>
                        ))}
                    </select>
                    <Problem text={errors.budget_window} />
                </label>
            </div>
            <p className="text-sm text-muted">
                Conta input, cache_write e output; cache_read fica de fora. Vazio remove o Budget. Um teto abaixo do
                consumo bloqueia o próximo gatilho.
            </p>
            <div className="flex justify-end">
                <button
                    type="submit"
                    disabled={form.processing}
                    className="min-h-11 rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas disabled:opacity-60"
                >
                    Salvar Budget
                </button>
            </div>
        </form>
    );
}
