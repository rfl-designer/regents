import { useForm } from '@inertiajs/react';

import { Problem, fieldClass } from '@/components/AgentFormParts';
import { WINDOW_LABEL } from '@/components/BudgetBar';
import { type Key, type Params, useI18n } from '@/lib/i18n';
import type { BudgetUsage, BudgetWindow } from '@/types/budgets';

/** "2.000.000 tokens por janela", so a long ceiling reads at a glance. */
function tokensText(value: string, t: (key: Key, params?: Params) => string): string {
    const tokens = Number(value);

    return value.trim() === '' || !Number.isFinite(tokens)
        ? t('budget_form.none')
        : t('budget_form.per_window', { tokens });
}

export type BudgetValues = { budget_tokens: string; budget_window: BudgetWindow };

/** What the server takes: an empty ceiling means no `Budget`. */
export function budgetBody({ budget_tokens, budget_window }: BudgetValues) {
    return { budget_tokens: budget_tokens.trim() === '' ? null : Number(budget_tokens), budget_window };
}

export function BudgetFields({
    values,
    errors,
    onChange,
}: {
    values: BudgetValues;
    errors: Partial<Record<string, string>>;
    onChange: (values: Partial<BudgetValues>) => void;
}) {
    const { t } = useI18n();

    return (
        <div className="flex flex-wrap gap-3">
            <label className="flex min-w-0 flex-1 basis-40 flex-col gap-1.5 text-sm font-medium">
                {t('budget_form.ceiling')}
                <input
                    name="budget_tokens"
                    type="number"
                    inputMode="numeric"
                    min={1000}
                    max={1000000000}
                    step={1}
                    value={values.budget_tokens}
                    onChange={(event) => onChange({ budget_tokens: event.target.value })}
                    placeholder={t('budget_form.placeholder')}
                    className={`${fieldClass} font-mono`}
                />
                <span className="text-xs font-normal text-muted tabular-nums">
                    {tokensText(values.budget_tokens, t)}
                </span>
                <Problem text={errors.budget_tokens} />
            </label>
            <label className="flex min-w-0 flex-1 basis-40 flex-col gap-1.5 text-sm font-medium">
                {t('budget_form.window')}
                <select
                    name="budget_window"
                    value={values.budget_window}
                    onChange={(event) => onChange({ budget_window: event.target.value as BudgetWindow })}
                    className={fieldClass}
                >
                    {(Object.keys(WINDOW_LABEL) as BudgetWindow[]).map((window) => (
                        <option key={window} value={window}>
                            {t(WINDOW_LABEL[window])}
                        </option>
                    ))}
                </select>
                <Problem text={errors.budget_window} />
            </label>
        </div>
    );
}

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
    const { t } = useI18n();
    const form = useForm<BudgetValues>({
        budget_tokens: budget ? String(budget.limit) : '',
        budget_window: budget?.window ?? 'daily',
    });
    const submit = (event: { preventDefault: () => void }) => {
        event.preventDefault();
        form.transform(budgetBody);
        form.put(url, { preserveScroll: true, onSuccess: onDone });
    };

    return (
        // noValidate: the server answers in the language of the page, instead of the browser.
        <form onSubmit={submit} noValidate className="flex flex-col gap-3">
            <h3 className="text-sm font-medium">{title}</h3>
            <BudgetFields
                values={form.data}
                errors={form.errors}
                onChange={(values) => form.setData((current) => ({ ...current, ...values }))}
            />
            <p className="text-sm text-muted">{t('budget_form.hint')}</p>
            <div className="flex justify-end">
                <button
                    type="submit"
                    disabled={form.processing}
                    className="min-h-11 rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas disabled:opacity-60"
                >
                    {t('budget_form.save')}
                </button>
            </div>
        </form>
    );
}
