import { useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';

import InstructionsField from '@/components/InstructionsField';
import MessageBody from '@/components/MessageBody';
import { useDraft, useUnsavedGuard } from '@/hooks/useUnsavedGuard';
import { useI18n } from '@/lib/i18n';
import { instructionsBytes } from '@/lib/instructions';
import type { Shell } from '@/types/shell';

export type Instructions = { content: string; revision: number; limit: number };

type Props = {
    instructions: Instructions;
    url: string;
    agentName: string;
    canEdit: boolean;
    /** Only for the `Maestro`: where "Voltar ao padrão" writes the default text as a new revision. */
    defaultUrl?: string;
};

const button =
    'flex min-h-11 shrink-0 items-center rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas disabled:opacity-60';

/** Who the `Agent` is and how it works. Every `Member` reads it; only an `Owner` or `Admin` writes it. */
export default function AgentInstructions({ instructions, url, agentName, canEdit, defaultUrl }: Props) {
    const { t } = useI18n();

    return (
        <section className="flex max-w-3xl flex-col gap-2">
            <h2 className="font-display text-base font-semibold">{t('instructions.title')}</h2>
            <p className="max-w-prose text-sm text-muted">{t('instructions.intro', { name: agentName })}</p>
            {canEdit ? (
                <Editor instructions={instructions} url={url} defaultUrl={defaultUrl} />
            ) : instructions.content ? (
                // A box of its own: the headings of the document are not sections of the page.
                <div className="rounded-xl border border-line bg-panel p-4">
                    <MessageBody body={instructions.content} />
                </div>
            ) : (
                <p className="text-sm text-muted">{t('instructions.empty')}</p>
            )}
        </section>
    );
}

function Editor({ instructions, url, defaultUrl }: { instructions: Instructions; url: string; defaultUrl?: string }) {
    const { t } = useI18n();
    const form = useForm({ content: instructions.content, base_revision: instructions.revision });
    const restore = useForm({ base_revision: instructions.revision });
    const { shell } = usePage<{ shell: Shell }>().props;
    const draft = useDraft(`instructions-draft:${shell.member.id}:${url}`, form.data, form.isDirty, (saved) =>
        form.setData(saved),
    );
    useUnsavedGuard(form.isDirty && !form.processing, draft.forget);
    const over = instructionsBytes(form.data.content) > instructions.limit;
    const moved = instructions.revision !== form.data.base_revision;
    // A write that lands moves the base to the revision it made. `reset()` here would read the defaults of this render.
    const settle = (page: { props: unknown }) => {
        const saved = (page.props as { instructions: Instructions }).instructions;
        const next = { content: saved.content, base_revision: saved.revision };
        form.setDefaults(next);
        form.setData(next);
        draft.forget();
    };
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.put(url, { preserveScroll: true, onSuccess: settle });
    };
    // The same revision check as a save: a change by someone else in the meantime refuses it.
    const restoreDefault = () => {
        if (!defaultUrl || !window.confirm(t('maestro.instructions_default_confirm'))) {
            return;
        }
        restore.transform(() => ({ base_revision: form.data.base_revision }));
        restore.post(defaultUrl, { preserveScroll: true, onSuccess: settle });
    };

    return (
        <form onSubmit={submit} className="flex flex-col gap-2">
            {draft.recovered && (
                <div
                    role="status"
                    className="flex flex-wrap items-center gap-2 rounded-lg border border-line p-3 text-sm"
                >
                    <p className="min-w-0 flex-1">{t('draft.recovered')}</p>
                    <button
                        type="button"
                        onClick={() => {
                            form.reset();
                            draft.forget();
                        }}
                        className={button}
                    >
                        {t('draft.discard')}
                    </button>
                </div>
            )}
            {moved && (
                <div role="alert" className="flex flex-col gap-2 rounded-lg border border-danger p-3 text-sm">
                    <p>{form.errors.base_revision ?? t('instructions.moved', { revision: instructions.revision })}</p>
                    <details>
                        <summary className="min-h-11 cursor-pointer py-2 font-medium">
                            {t('memory.view_revision', { revision: instructions.revision })}
                        </summary>
                        <pre className="max-h-64 overflow-auto whitespace-pre-wrap rounded-md border border-line p-2 font-mono text-xs">
                            {instructions.content}
                        </pre>
                    </details>
                    <button
                        type="button"
                        onClick={() => {
                            form.setData('base_revision', instructions.revision);
                            form.clearErrors('base_revision');
                        }}
                        className={`${button} self-start`}
                    >
                        {t('memory.use_base', { revision: instructions.revision })}
                    </button>
                </div>
            )}
            <InstructionsField
                id="agent-instructions"
                label={t('instructions.text')}
                labelHidden
                value={form.data.content}
                limit={instructions.limit}
                error={form.errors.content}
                onChange={(content) => form.setData('content', content)}
            />
            <div className="flex flex-wrap gap-2">
                <button
                    type="submit"
                    disabled={form.processing || over || !form.isDirty}
                    className="flex min-h-11 items-center self-start rounded-lg bg-accent px-4 text-sm font-medium text-on-accent press disabled:opacity-60"
                >
                    {t('instructions.save')}
                </button>
                {defaultUrl && (
                    <button
                        type="button"
                        onClick={restoreDefault}
                        disabled={restore.processing || form.processing}
                        className={button}
                    >
                        {t('maestro.instructions_default')}
                    </button>
                )}
            </div>
            {restore.errors.base_revision && <p className="text-sm text-danger">{restore.errors.base_revision}</p>}
        </form>
    );
}
