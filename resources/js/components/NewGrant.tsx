import { useForm } from '@inertiajs/react';
import { useState } from 'react';

import { AUTONOMY_LEVELS, Problem, fieldClass } from '@/components/AgentFormParts';
import { BudgetFields, type BudgetValues, budgetBody } from '@/components/BudgetForm';
import { type Locale, translate, type Translate, useI18n } from '@/lib/i18n';
import { contains, normalizeAbsolute } from '@/lib/paths';
import type { AutonomyLevel } from '@/types/agents';

const field =
    'min-h-11 min-w-0 flex-1 rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

const MAX_FOLDERS = 20;

function checkFolders(roots: string[], folders: string[], locale: Locale): string | null {
    const t: Translate = (key, params) => translate(locale, key, params);
    if (roots.length === 0) {
        return t('devices.no_root_set');
    }
    if (folders.length < 1 || folders.length > MAX_FOLDERS) {
        return t('devices.folder_count');
    }
    const seen = new Set<string>();
    for (const raw of folders) {
        const folder = normalizeAbsolute(raw);
        if (folder === null) {
            return t('devices.bad_path', { path: raw });
        }
        if (!roots.some((root) => contains(root, folder))) {
            return t('devices.outside', { folder });
        }
        if (seen.has(folder)) {
            return t('devices.repeated', { folder });
        }
        seen.add(folder);
    }

    return null;
}

export type RunCapValue = { run_cap: string };

/** What the server takes: an empty cap means no cap. */
export function runCapBody({ run_cap }: RunCapValue) {
    return { run_cap: run_cap.trim() === '' ? null : Number(run_cap) };
}

export function RunCapField({
    value,
    error,
    onChange,
}: {
    value: string;
    error?: string;
    onChange: (value: string) => void;
}) {
    const { t } = useI18n();

    return (
        <label className="flex min-w-0 flex-col gap-1.5 text-sm font-medium">
            {t('devices.run_cap')}
            <input
                name="run_cap"
                type="number"
                inputMode="numeric"
                min={1}
                step={1}
                value={value}
                onChange={(event) => onChange(event.target.value)}
                className={`${fieldClass} font-mono`}
            />
            <span className="text-xs font-normal text-muted">{t('devices.run_cap_hint')}</span>
            <Problem text={error} />
        </label>
    );
}

export type Policy = { autonomy_cap: AutonomyLevel; approvals_locked: boolean };

export function PolicyFields({ policy, onChange }: { policy: Policy; onChange: (policy: Policy) => void }) {
    const { t } = useI18n();

    return (
        <fieldset className="flex flex-col gap-2">
            <legend className="pb-1 font-medium">{t('devices.cap')}</legend>
            {AUTONOMY_LEVELS.map((option) => (
                <label key={option.value} className="flex min-h-11 items-start gap-3 rounded-lg border border-line p-3">
                    <input
                        type="radio"
                        name="autonomy_cap"
                        checked={policy.autonomy_cap === option.value}
                        onChange={() => onChange({ ...policy, autonomy_cap: option.value })}
                        className="mt-1 size-4 shrink-0 accent-accent"
                    />
                    <span className="flex min-w-0 flex-col">
                        <span className="font-medium">{t(option.label)}</span>
                        <span className="text-muted">{t(option.hint)}</span>
                    </span>
                </label>
            ))}
            <label className="flex min-h-11 items-center gap-3">
                <input
                    type="checkbox"
                    checked={policy.approvals_locked}
                    onChange={(event) => onChange({ ...policy, approvals_locked: event.target.checked })}
                    className="size-4 accent-accent"
                />
                {t('devices.only_me')}
            </label>
        </fieldset>
    );
}

/** `base`: the URL of the `Device` in the `Workspace`. */
export function NewGrant({
    device,
    base,
    folder = '',
}: {
    device: { id: number; roots: string[] };
    base: string;
    folder?: string;
}) {
    const { t, locale } = useI18n();
    const form = useForm<{ folders: string[] } & Policy & BudgetValues & RunCapValue>({
        folders: [folder],
        autonomy_cap: 'edits_allowed',
        approvals_locked: true,
        budget_tokens: '',
        budget_window: 'daily',
        run_cap: '',
    });
    const [refusal, setRefusal] = useState<string | null>(null);
    const listId = `roots-${device.id}`;
    const setFolder = (index: number, value: string) => {
        setRefusal(null);
        form.setData(
            'folders',
            form.data.folders.map((folder, at) => (at === index ? value : folder)),
        );
    };
    const submit = (event: { preventDefault: () => void }) => {
        event.preventDefault();
        const folders = form.data.folders.map((folder) => folder.trim()).filter((folder) => folder !== '');
        const problem = checkFolders(device.roots, folders, locale);
        setRefusal(problem);
        if (problem === null) {
            form.transform((data) => ({ ...data, ...budgetBody(data), ...runCapBody(data), folders }));
            form.post(`${base}/grants`, {
                preserveScroll: true,
                onSuccess: () => form.reset(),
            });
        }
    };
    const error = refusal ?? form.errors.folders;

    return (
        <form onSubmit={submit} className="flex flex-col gap-2">
            <h3 className="font-medium">{t('devices.new_grant')}</h3>
            <datalist id={listId}>
                {device.roots.map((root) => (
                    <option key={root} value={root} />
                ))}
            </datalist>
            {form.data.folders.map((folder, index) => (
                <input
                    key={index}
                    aria-label={t('devices.folder_n', { n: index + 1 })}
                    list={listId}
                    value={folder}
                    onChange={(event) => setFolder(index, event.target.value)}
                    placeholder={t('devices.path_placeholder')}
                    className={`${field} font-mono`}
                />
            ))}
            {error && (
                <p role="alert" className="text-danger">
                    {error}
                </p>
            )}
            <PolicyFields
                policy={form.data}
                onChange={(policy) => form.setData((current) => ({ ...current, ...policy }))}
            />
            <RunCapField
                value={form.data.run_cap}
                error={form.errors.run_cap}
                onChange={(run_cap) => form.setData('run_cap', run_cap)}
            />
            <details open={form.errors.budget_tokens || form.errors.budget_window ? true : undefined}>
                <summary className="min-h-11 cursor-pointer content-center text-muted">
                    {t('devices.budget_optional')}
                </summary>
                <BudgetFields
                    values={form.data}
                    errors={form.errors}
                    onChange={(values) => form.setData((current) => ({ ...current, ...values }))}
                />
            </details>
            <div className="flex flex-wrap gap-2">
                <button
                    type="button"
                    disabled={form.data.folders.length >= MAX_FOLDERS}
                    onClick={() => form.setData('folders', [...form.data.folders, ''])}
                    className="min-h-11 rounded-lg border border-line px-4 font-medium hover:bg-canvas disabled:opacity-60"
                >
                    {t('devices.add_folder')}
                </button>
                <button
                    type="submit"
                    disabled={form.processing}
                    className="min-h-11 rounded-lg border border-line px-4 font-medium hover:bg-canvas disabled:opacity-60"
                >
                    {t('devices.create_grant')}
                </button>
            </div>
        </form>
    );
}
