import { router, useForm } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useEffect, useRef } from 'react';

import { closeOnBackdrop } from '@/lib/dialogs';
import { useI18n } from '@/lib/i18n';
import type { ChannelAgent } from '@/types/agents';
import {
    type Board,
    type BoardColumn,
    type ColumnKind,
    type InterviewStyle,
    runsAgent,
    STYLE_LABELS,
} from '@/types/board';

const field =
    'min-h-11 w-full rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';
const label = 'flex flex-col gap-1.5 text-sm font-medium';
const primary = 'min-h-11 rounded-lg bg-accent px-4 text-sm font-semibold text-on-accent press disabled:opacity-50';
const quiet = 'min-h-11 rounded-lg px-3 text-sm text-muted hover:text-ink';

function Dialog({ title, onClose, children }: { title: string; onClose: () => void; children: ReactNode }) {
    const { t } = useI18n();
    const dialog = useRef<HTMLDialogElement>(null);
    useEffect(() => {
        dialog.current?.showModal();
    }, []);

    return (
        <dialog
            ref={dialog}
            aria-label={title}
            onClose={onClose}
            {...closeOnBackdrop}
            className="m-0 mt-auto max-h-[92dvh] w-full max-w-full overflow-y-auto rounded-t-2xl border border-line bg-panel p-5 text-ink shadow-lg backdrop:bg-black/40 min-[431px]:m-auto min-[431px]:w-[min(28rem,calc(100vw-2rem))] min-[431px]:rounded-2xl"
        >
            <div className="flex items-center justify-between gap-2 pb-3">
                <h2 className="font-display text-lg font-semibold">{title}</h2>
                <button type="button" onClick={onClose} className={quiet}>
                    {t('common.close')}
                </button>
            </div>
            {children}
        </dialog>
    );
}

function Problem({ message }: { message?: string }) {
    return message ? (
        <p role="alert" className="text-sm text-danger">
            {message}
        </p>
    ) : null;
}

export function NewTaskDialog({
    url,
    board,
    columnId,
    agents,
    onClose,
}: {
    url: string;
    board: Board;
    columnId: number;
    agents: ChannelAgent[];
    onClose: () => void;
}) {
    const { t } = useI18n();
    const form = useForm({
        column_id: columnId,
        title: '',
        description: '',
        style: 'grill_with_docs' as InterviewStyle,
    });
    const column = board.columns.find((item) => item.id === form.data.column_id);
    const agent = runsAgent(column?.kind) ? agents.find((item) => item.id === column?.agent_id) : undefined;
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${url}/tasks`, { onSuccess: onClose, preserveScroll: true });
    };

    return (
        <Dialog title={t('board.new_task')} onClose={onClose}>
            <form onSubmit={submit} className="flex flex-col gap-3">
                <label className={label}>
                    {t('board.title')}
                    <input
                        autoFocus
                        required
                        maxLength={200}
                        value={form.data.title}
                        onChange={(event) => form.setData('title', event.target.value)}
                        className={field}
                    />
                </label>
                <Problem message={form.errors.title} />
                <label className={label}>
                    {t('board.description')}
                    <textarea
                        rows={5}
                        maxLength={8000}
                        value={form.data.description}
                        onChange={(event) => form.setData('description', event.target.value)}
                        className={`${field} py-2`}
                    />
                </label>
                <Problem message={form.errors.description} />
                <label className={label}>
                    {t('board.column')}
                    <select
                        value={form.data.column_id}
                        onChange={(event) => form.setData('column_id', Number(event.target.value))}
                        className={field}
                    >
                        {board.columns.map((item) => (
                            <option key={item.id} value={item.id}>
                                {item.name}
                            </option>
                        ))}
                    </select>
                </label>
                {column?.kind === 'interactive_plan' && (
                    <StyleSelect value={form.data.style} onChange={(style) => form.setData('style', style)} />
                )}
                {agent && <p className="text-sm text-muted">{t('board.starts', { name: agent.name })}</p>}
                <button type="submit" disabled={form.processing} className={primary}>
                    {t('board.create_task')}
                </button>
            </form>
        </Dialog>
    );
}

/** The `InterviewStyle` of a `Task` that goes to the InteractivePlan. */
export function StyleSelect({ value, onChange }: { value: InterviewStyle; onChange: (style: InterviewStyle) => void }) {
    const { t } = useI18n();

    return (
        <label className={label}>
            {t('board.style')}
            <select
                value={value}
                onChange={(event) => onChange(event.target.value as InterviewStyle)}
                className={`${field} select-chevron`}
            >
                {(Object.keys(STYLE_LABELS) as InterviewStyle[]).map((style) => (
                    <option key={style} value={style}>
                        {STYLE_LABELS[style]}
                    </option>
                ))}
            </select>
        </label>
    );
}

export function ColumnDialog({
    url,
    board,
    agents,
    column,
    onClose,
}: {
    url: string;
    board: Board;
    agents: ChannelAgent[];
    column: BoardColumn | null;
    onClose: () => void;
}) {
    const { t } = useI18n();
    const last = board.columns.at(-1);
    const previous = board.columns.at(-2);
    // A new `Column` goes before the last one, between the one before it and the end.
    const chain = column === null && previous && previous.kind !== 'passive' ? previous : null;
    const position = column ? board.columns.findIndex((item) => item.id === column.id) : board.columns.length - 1;
    // The InteractivePlan keeps its name, kind and place; only who answers, the instruction and the destination change.
    const fixed = column?.kind === 'interactive_plan';
    const first = board.columns.some((item) => item.kind === 'interactive_plan') ? 1 : 0;
    const form = useForm({
        name: column?.name ?? '',
        kind: column?.kind ?? ('agent' as ColumnKind),
        agent_id: fixed ? column.agent_id : (column?.agent_id ?? agents[0]?.id ?? null),
        instruction: column?.instruction ?? '',
        next_column_id: column ? column.next_column_id : (last?.id ?? null),
        position,
        after_column_id: chain?.id ?? null,
    });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        const options = { onSuccess: onClose, preserveScroll: true };
        if (column) {
            form.put(`${url}/columns/${column.id}`, options);
        } else {
            form.post(`${url}/columns`, options);
        }
    };

    return (
        <Dialog
            title={column ? t('board.column_named', { name: column.name }) : t('board.new_column')}
            onClose={onClose}
        >
            <form onSubmit={submit} className="flex flex-col gap-3">
                <label className={label}>
                    {t('common.name')}
                    <input
                        autoFocus
                        required
                        maxLength={40}
                        placeholder={t('board.name_placeholder')}
                        value={form.data.name}
                        readOnly={fixed}
                        onChange={(event) => form.setData('name', event.target.value)}
                        className={`${field} read-only:text-muted`}
                    />
                </label>
                <Problem message={form.errors.name} />
                {fixed ? (
                    <p className="text-sm text-muted">{t('board.kind_interactive_plan')}</p>
                ) : (
                    <label className={label}>
                        {t('board.responsible')}
                        <select
                            value={form.data.kind}
                            onChange={(event) => form.setData('kind', event.target.value as ColumnKind)}
                            className={field}
                        >
                            <option value="agent">{t('board.kind_agent')}</option>
                            <option value="review">{t('board.kind_review')}</option>
                            <option value="passive">{t('board.kind_passive')}</option>
                        </select>
                    </label>
                )}
                {runsAgent(form.data.kind) &&
                    (agents.length === 0 && !fixed ? (
                        <p className="text-sm text-(--warn-fg)">{t('board.add_agent_first')}</p>
                    ) : (
                        <>
                            <label className={label}>
                                Agent
                                <select
                                    value={form.data.agent_id ?? ''}
                                    onChange={(event) => form.setData('agent_id', Number(event.target.value) || null)}
                                    className={field}
                                >
                                    {fixed && <option value="">{t('board.no_agent_option')}</option>}
                                    {agents.map((agent) => (
                                        <option key={agent.id} value={agent.id}>
                                            @{agent.name}
                                        </option>
                                    ))}
                                </select>
                            </label>
                            <label className={label}>
                                {t('board.step_instruction')}
                                <textarea
                                    rows={4}
                                    maxLength={4000}
                                    placeholder={t('board.step_placeholder')}
                                    value={form.data.instruction}
                                    onChange={(event) => form.setData('instruction', event.target.value)}
                                    className={`${field} py-2`}
                                />
                            </label>
                        </>
                    ))}
                <Problem message={form.errors.agent_id ?? form.errors.instruction} />
                {form.data.kind !== 'passive' && (
                    <label className={label}>
                        {form.data.kind === 'review' ? t('board.next_review') : t('board.next_done')}
                        <select
                            value={form.data.next_column_id ?? ''}
                            onChange={(event) => form.setData('next_column_id', Number(event.target.value) || null)}
                            className={field}
                        >
                            <option value="">{t('board.wait_person')}</option>
                            {board.columns
                                .filter((item) => item.id !== column?.id && item.kind !== 'interactive_plan')
                                .map((item) => (
                                    <option key={item.id} value={item.id}>
                                        {item.name}
                                    </option>
                                ))}
                        </select>
                    </label>
                )}
                <Problem message={form.errors.next_column_id} />
                {chain && (
                    <label className="flex min-h-11 items-center gap-2 text-sm">
                        <input
                            type="checkbox"
                            checked={form.data.after_column_id !== null}
                            onChange={(event) =>
                                form.setData('after_column_id', event.target.checked ? chain.id : null)
                            }
                            className="accent-accent"
                        />
                        {t('board.chain', { name: chain.name })}
                    </label>
                )}
                {column && !fixed && (
                    <label className={label}>
                        {t('board.position')}
                        <select
                            value={form.data.position}
                            onChange={(event) => form.setData('position', Number(event.target.value))}
                            className={field}
                        >
                            {board.columns.map((item, index) =>
                                index < first ? null : (
                                    <option key={item.id} value={index}>
                                        {t('board.position_n', { n: index + 1 })}
                                    </option>
                                ),
                            )}
                        </select>
                    </label>
                )}
                <div className="flex items-center justify-between gap-2">
                    {column && !fixed ? (
                        <button
                            type="button"
                            onClick={() =>
                                router.delete(`${url}/columns/${column.id}`, {
                                    onSuccess: onClose,
                                    onError: (errors) => form.setError('name', errors.name ?? ''),
                                    preserveScroll: true,
                                })
                            }
                            className="min-h-11 rounded-lg px-3 text-sm text-danger"
                        >
                            {t('board.remove_column')}
                        </button>
                    ) : (
                        <span />
                    )}
                    <button type="submit" disabled={form.processing} className={primary}>
                        {t('board.save_column')}
                    </button>
                </div>
            </form>
        </Dialog>
    );
}

/** The ready line: who implements and who reviews. A person approves at the end. */
export function LineDialog({ url, agents, onClose }: { url: string; agents: ChannelAgent[]; onClose: () => void }) {
    const { t } = useI18n();
    const form = useForm({
        implementer_id: agents[0]?.id ?? null,
        reviewer_id: (agents[1] ?? agents[0])?.id ?? null,
    });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${url}/board/line`, { onSuccess: onClose, preserveScroll: true });
    };
    const errors = form.errors as Record<string, string | undefined>;
    const pick = (name: 'implementer_id' | 'reviewer_id', title: string) => (
        <label className={label}>
            {title}
            <select
                value={form.data[name] ?? ''}
                onChange={(event) => form.setData(name, Number(event.target.value))}
                className={field}
            >
                {agents.map((agent) => (
                    <option key={agent.id} value={agent.id}>
                        @{agent.name}
                    </option>
                ))}
            </select>
        </label>
    );

    return (
        <Dialog title={t('board.line_title')} onClose={onClose}>
            {agents.length === 0 ? (
                <p className="text-sm text-(--warn-fg)">{t('board.add_agent_first')}</p>
            ) : (
                <form onSubmit={submit} className="flex flex-col gap-3">
                    <p className="text-sm text-muted">{t('board.line_steps')}</p>
                    {pick('implementer_id', t('board.implements'))}
                    {pick('reviewer_id', t('board.reviews'))}
                    <Problem message={errors.line ?? errors.agent_id} />
                    <button type="submit" disabled={form.processing} className={primary}>
                        {t('board.build')}
                    </button>
                </form>
            )}
        </Dialog>
    );
}
