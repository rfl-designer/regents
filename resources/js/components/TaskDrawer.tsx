import { router, useForm, usePage } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { Responsible, StateChip } from '@/components/Board';
import Composer from '@/components/Composer';
import MessageList from '@/components/MessageList';
import type { MemberMention } from '@/components/MentionAutocomplete';
import NotificationBell from '@/components/NotificationBell';
import TaskRunPanel from '@/components/TaskRunPanel';
import { drawerDialogClass, useDrawerMessages } from '@/components/ThreadDrawer';
import { type Key, useI18n } from '@/lib/i18n';
import { latestRun } from '@/lib/runs';
import type { ChannelAgent } from '@/types/agents';
import { type Board, type BoardTask, type OpenTask, waitsForAPerson } from '@/types/board';
import type { Shell } from '@/types/shell';

const quiet = 'flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink';
const field = 'min-h-11 rounded-lg border border-line bg-canvas px-3 text-base text-ink';

type Props = {
    task: BoardTask;
    open: OpenTask;
    board: Board;
    /** The URL of the `Channel`. */
    url: string;
    agents: ChannelAgent[];
    members: MemberMention[];
    onClose: () => void;
};

/** A `Task`: where it is, what a person can do with it, and its `Thread`. Keyed by the `Task`. */
export default function TaskDrawer({ task, open, board, url, agents, members, onClose }: Props) {
    const { t } = useI18n();
    const { shell, errors } = usePage<{
        shell: Shell;
        errors: Record<string, string>;
    }>().props;
    // A refusal of "Mover para" or "Pausar" has no field of its own.
    const refusal = errors.column_id ?? errors.task;
    const threadUrl = `/workspaces/${shell.workspace.id}/channels/${open.thread_id}`;
    const { dialog, positioned, messages, pending, send, retry, updateRun, readMarker } = useDrawerMessages({
        data: open,
        threadId: open.thread_id,
        threadUrl,
        postUrl: `${threadUrl}/messages`,
        mine: (message) => message.channel_id === open.thread_id,
    });
    const column = board.columns.find((item) => item.id === task.column_id);
    const agent = column?.kind === 'agent' ? agents.find((item) => item.id === column.agent_id) : undefined;
    const latest = latestRun(messages);
    const live = latest?.run?.status === 'queued' || latest?.run?.status === 'running';
    const [tab, setTab] = useState<'run' | 'conversation'>(live ? 'run' : 'conversation');
    const [seen, setSeen] = useState(messages.length);
    // The tabs exist only on a phone, where the drawer fills the screen; a wider drawer keeps the conversation.
    const runTab = tab === 'run' && latest?.run && latest.author.type === 'agent';
    const show = (next: 'run' | 'conversation') => {
        setSeen(messages.length);
        setTab(next);
    };
    const unread = runTab ? messages.length - seen : 0;

    return (
        <dialog ref={dialog} aria-labelledby="task-title" onClose={onClose} className={drawerDialogClass}>
            <header className="flex min-h-14 items-start gap-2 border-b border-line px-4 py-2">
                <div className="min-w-0 flex-1">
                    <h2 id="task-title" className="font-display text-lg leading-tight font-semibold break-words">
                        {task.title}
                    </h2>
                    <p className="flex flex-wrap items-center gap-2 pt-1 font-mono text-xs text-muted">
                        <span role="status" className="font-sans empty:hidden">
                            <StateChip state={task.state} />
                        </span>
                        Task {task.id}
                        {task.handoffs > 0 &&
                            ` · ${t('task.handoffs', { count: task.handoffs, limit: board.handoff_limit })}`}
                    </p>
                </div>
                <NotificationBell url={threadUrl} initial={open.notification_level} />
                <button type="button" onClick={onClose} className={quiet}>
                    {t('common.close')}
                </button>
            </header>
            <div className="flex max-h-[55%] shrink-0 flex-col [@media(max-height:500px)]:max-h-[45%] gap-3 overflow-y-auto border-b border-line p-4">
                <ol
                    aria-label={t('task.path')}
                    className="flex flex-wrap items-center gap-1 [@media(max-height:500px)]:hidden"
                >
                    {board.columns.map((item) => (
                        <li
                            key={item.id}
                            aria-current={item.id === task.column_id ? 'step' : undefined}
                            className={`flex shrink-0 items-center gap-1 rounded-full border py-0.5 pr-2 pl-1 text-xs transition-colors duration-200 ease-ui ${item.id === task.column_id ? 'border-accent bg-accent/10 font-semibold' : task.path.includes(item.id) ? 'border-line text-ink' : 'border-line text-muted'}`}
                        >
                            <Responsible column={item} agents={agents} size={18} />
                            {item.name}
                        </li>
                    ))}
                </ol>
                {REASONS[task.state] && <p className="text-sm text-muted">{t(REASONS[task.state]!)}</p>}
                {column?.kind === 'review' && !task.paused && (
                    <ReviewActions key={task.column_id} task={task} board={board} url={url} />
                )}
                <div className="flex flex-wrap items-center gap-2">
                    <label className="flex items-center gap-2 text-sm text-muted">
                        {t('task.move_to')}
                        <select
                            value=""
                            onChange={(event) =>
                                router.post(
                                    `${url}/tasks/${task.id}/moves`,
                                    { column_id: Number(event.target.value) },
                                    { preserveScroll: true },
                                )
                            }
                            className={field}
                        >
                            <option value="" disabled>
                                {t('task.column_placeholder')}
                            </option>
                            {board.columns
                                .filter((item) => item.id !== task.column_id)
                                .map((item) => (
                                    <option key={item.id} value={item.id}>
                                        {item.name}
                                    </option>
                                ))}
                        </select>
                    </label>
                    {column?.kind === 'agent' && !task.paused && waitsForAPerson(task.state) && (
                        <button
                            type="button"
                            onClick={() =>
                                router.delete(`${url}/tasks/${task.id}/pause`, {
                                    preserveScroll: true,
                                })
                            }
                            className={`border border-line ${quiet}`}
                        >
                            {t('task.rerun')}
                        </button>
                    )}
                    {(task.paused || column?.kind === 'agent') && (
                        <button
                            type="button"
                            onClick={() =>
                                router.visit(`${url}/tasks/${task.id}/pause`, {
                                    method: task.paused ? 'delete' : 'post',
                                    preserveScroll: true,
                                })
                            }
                            className={`ml-auto ${quiet}`}
                        >
                            {task.paused ? t('task.resume') : t('task.pause')}
                        </button>
                    )}
                </div>
                {refusal && (
                    <p role="alert" className="text-sm text-danger">
                        {refusal}
                    </p>
                )}
                {task.description !== '' && (
                    <details className="text-sm [@media(max-height:500px)]:hidden">
                        <summary className="min-h-11 cursor-pointer content-center text-muted">
                            {t('task.description')}
                        </summary>
                        <p className="mt-1 whitespace-pre-wrap break-words">{task.description}</p>
                    </details>
                )}
            </div>
            {latest?.run && latest.author.type === 'agent' && (
                <div role="tablist" className="flex shrink-0 border-b border-line min-[431px]:hidden">
                    {(['run', 'conversation'] as const).map((name) => (
                        <button
                            key={name}
                            type="button"
                            role="tab"
                            aria-selected={tab === name}
                            onClick={() => show(name)}
                            className={`flex min-h-11 flex-1 items-center justify-center gap-2 border-b-2 text-sm font-medium transition-colors duration-200 ease-ui ${tab === name ? 'border-accent text-ink' : 'border-transparent text-muted'}`}
                        >
                            {t(name === 'run' ? 'task.tab_run' : 'task.tab_conversation')}
                            {name === 'conversation' && unread > 0 && (
                                <span
                                    aria-label={t('task.unread', { count: unread })}
                                    className="rounded-full bg-accent px-1.5 text-xs leading-5 text-on-accent tabular-nums"
                                >
                                    {unread}
                                </span>
                            )}
                        </button>
                    ))}
                </div>
            )}
            {runTab && latest.run && latest.author.type === 'agent' && (
                <div role="tabpanel" className="flex min-h-0 flex-1 flex-col min-[431px]:hidden">
                    <TaskRunPanel
                        message={{ ...latest, run: latest.run }}
                        author={latest.author}
                        runsUrl={`${threadUrl}/runs`}
                        onRun={updateRun}
                        onConversation={() => show('conversation')}
                    />
                </div>
            )}
            <div className={runTab ? 'contents max-[430px]:hidden' : 'contents'}>
                <MessageList
                    key={open.messages.at(-1)?.id ?? 0}
                    url={`${threadUrl}/messages`}
                    messages={messages}
                    hasOlder={open.has_older}
                    pending={pending}
                    author={{ member_id: shell.member.id, name: shell.member.name }}
                    onRetry={retry}
                    marker={null}
                    positioned={positioned}
                    listRef={readMarker.track}
                    onMarkUnread={readMarker.markUnread}
                    runsUrl={`${threadUrl}/runs`}
                    onRun={updateRun}
                />
                <Composer
                    draftKey={`regents:draft:task:${task.id}`}
                    placeholder={t('task.write_placeholder')}
                    agents={agents}
                    members={members}
                    hint={
                        task.paused
                            ? t('task.hint_paused')
                            : agent
                              ? t('task.hint_agent', { name: agent.name })
                              : t('task.hint_mention')
                    }
                    uploadUrl={`${threadUrl}/attachments`}
                    onSend={send}
                />
            </div>
        </dialog>
    );
}

const REASONS: Partial<Record<BoardTask['state'], Key>> = {
    no_signal: 'task.reason_no_signal',
    no_destination: 'task.reason_no_destination',
    rejected: 'task.reason_rejected',
    held: 'task.reason_held',
    limit: 'task.reason_limit',
    failed: 'task.reason_failed',
    not_started: 'task.reason_not_started',
    blocked: 'task.reason_blocked',
    queued: 'task.reason_queued',
    approval: 'task.reason_approval',
};

function ReviewActions({ task, board, url }: { task: BoardTask; board: Board; url: string }) {
    const { t } = useI18n();
    // After a rejection of an `Agent`, sending it back is the likely act, and approving is the exception.
    const rejected = task.state === 'rejected';
    const [rejecting, setRejecting] = useState(false);
    // A second click must not approve the next review `Column` without the person seeing it.
    const approval = useForm({ decision: 'approve' });
    const form = useForm({
        decision: 'reject',
        column_id: task.path[0] ?? null,
        instruction: '',
    });
    const column = board.columns.find((item) => item.id === task.column_id);
    const next = board.columns.find((item) => item.id === column?.next_column_id);
    const back = task.path.flatMap((id) => board.columns.filter((item) => item.id === id));
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${url}/tasks/${task.id}/reviews`, { preserveScroll: true });
    };

    return (
        <div className="flex flex-col gap-2 rounded-xl border border-(--warn-border) bg-(--warn-bg) p-3">
            <div className="flex flex-wrap items-center gap-2">
                {next ? (
                    <button
                        type="button"
                        disabled={approval.processing}
                        onClick={() =>
                            approval.post(`${url}/tasks/${task.id}/reviews`, {
                                preserveScroll: true,
                            })
                        }
                        className={`min-h-11 rounded-lg px-4 text-sm font-semibold disabled:opacity-50 ${rejected ? 'order-last border border-line bg-panel' : 'bg-accent text-on-accent'}`}
                    >
                        {rejected ? t('task.approve_anyway') : t('approval.approve')} → {next.name}
                    </button>
                ) : (
                    <p className="text-sm text-muted">{t('task.no_destination')}</p>
                )}
                {back.length > 0 && (
                    <button
                        type="button"
                        aria-expanded={rejecting}
                        onClick={() => setRejecting(!rejecting)}
                        className={
                            rejected ? 'min-h-11 rounded-lg bg-accent px-4 text-sm font-semibold text-on-accent' : quiet
                        }
                    >
                        {t('task.send_back_open')}
                    </button>
                )}
            </div>
            {rejecting && (
                <form onSubmit={submit} className="flex flex-col gap-2">
                    <label className="flex items-center gap-2 text-sm">
                        {t('task.to')}
                        <select
                            value={form.data.column_id ?? ''}
                            onChange={(event) => form.setData('column_id', Number(event.target.value))}
                            className={field}
                        >
                            {back.map((item) => (
                                <option key={item.id} value={item.id}>
                                    {item.name}
                                    {item.kind === 'agent' ? ` ${t('task.agent_suffix')}` : ''}
                                </option>
                            ))}
                        </select>
                    </label>
                    <textarea
                        autoFocus
                        required
                        rows={3}
                        maxLength={8000}
                        aria-label={t('task.needs')}
                        placeholder={t('task.needs')}
                        value={form.data.instruction}
                        onChange={(event) => form.setData('instruction', event.target.value)}
                        className={`${field} py-2`}
                    />
                    {form.errors.instruction && (
                        <p role="alert" className="text-sm text-danger">
                            {form.errors.instruction}
                        </p>
                    )}
                    <button
                        type="submit"
                        disabled={form.processing}
                        className="min-h-11 self-start rounded-lg border border-line bg-panel px-4 text-sm font-semibold"
                    >
                        {t('task.send_back')}
                    </button>
                </form>
            )}
        </div>
    );
}
