import { router, useForm } from '@inertiajs/react';
import { type DragEvent, type ReactNode, useRef, useState } from 'react';

import AgentAvatar from '@/components/AgentAvatar';
import { ColumnDialog, LineDialog, NewTaskDialog } from '@/components/BoardForms';
import { MoreIcon } from '@/components/Icons';
import { ringOf } from '@/layouts/ShellLayout';
import { useI18n } from '@/lib/i18n';
import type { ChannelAgent } from '@/types/agents';
import { type Board, type BoardColumn, type BoardTask, runsAgent, TASK_STATES, waitsForAPerson } from '@/types/board';

const quiet = 'flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink';

/** Who is responsible for a `Column`: the `Agent` with its live ring, a person, or nobody. */
export function Responsible({ column, agents, size }: { column: BoardColumn; agents: ChannelAgent[]; size: number }) {
    if (runsAgent(column.kind)) {
        const agent = agents.find((item) => item.id === column.agent_id);
        if (agent) {
            return <AgentAvatar kit={agent.kit} size={size} ring={ringOf(agent)} agentId={agent.id} />;
        }
    }

    return (
        <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true" className="shrink-0 text-muted">
            {column.kind === 'review' ? (
                <g fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round">
                    <circle cx="12" cy="8.5" r="3.5" />
                    <path d="M5.5 19.5c1-3.6 3.5-5 6.5-5s5.500 1.4 6.5 5" />
                </g>
            ) : (
                <rect x="6" y="6" width="12" height="12" rx="3" fill="none" stroke="currentColor" strokeWidth="1.6" />
            )}
        </svg>
    );
}

export function StateChip({ state }: { state: BoardTask['state'] }) {
    const { t } = useI18n();
    const label = TASK_STATES[state];
    if (label === null) {
        return null;
    }
    const tone =
        waitsForAPerson(state) || state === 'approval'
            ? 'border-(--warn-border) bg-(--warn-badge-bg) text-(--warn-fg)'
            : state === 'running'
              ? 'border-accent/40 bg-accent/10 text-accent'
              : 'border-line text-muted';

    return (
        <span className={`inline-flex items-center gap-1.5 rounded-full border px-2 py-0.5 text-xs ${tone}`}>
            {state === 'running' && (
                <span aria-hidden="true" className="size-1.5 animate-pulse rounded-full bg-accent" />
            )}
            {t(label)}
        </span>
    );
}

/** The pills over the conversation: one per `Column`, with who answers for it and how many `Task`s it holds. */
export function BoardStrip({
    board,
    agents,
    onOpenTask,
    onOpenBoard,
}: {
    board: Board;
    agents: ChannelAgent[];
    onOpenTask: (id: number) => void;
    onOpenBoard: () => void;
}) {
    const { t } = useI18n();
    const waiting = board.tasks.filter((task) => waitsForAPerson(task.state)).length;

    return (
        <nav aria-label={t('board.columns')} className="border-b border-line short:sm:hidden">
            <button
                type="button"
                onClick={onOpenBoard}
                className="flex min-h-11 w-full items-center gap-2 px-3 text-sm min-[821px]:hidden"
            >
                <span className="font-semibold">Board</span>
                <span className="text-muted">{t('board.tasks', { count: board.tasks.length })}</span>
                {waiting > 0 && (
                    <span className="rounded-full border border-(--warn-border) bg-(--warn-badge-bg) px-2 py-0.5 text-xs text-(--warn-fg)">
                        {t('board.waiting', { count: waiting })}
                    </span>
                )}
                <span aria-hidden="true" className="ml-auto text-accent">
                    {t('board.open_short')}
                </span>
            </button>
            <div className="hidden items-center gap-1.5 overflow-x-auto px-4 py-2 min-[821px]:flex">
                {board.columns.map((column, index) => {
                    const tasks = board.tasks.filter((task) => task.column_id === column.id);
                    const attention = tasks.some((task) => waitsForAPerson(task.state));
                    const popover = `column-tasks-${column.id}`;

                    return (
                        <div key={column.id} className="flex shrink-0 items-center gap-1.5">
                            {index > 0 && (
                                <span aria-hidden="true" className="text-muted">
                                    ›
                                </span>
                            )}
                            <button
                                type="button"
                                popoverTarget={popover}
                                style={{ anchorName: `--${popover}` }}
                                className={`flex min-h-11 items-center gap-2 rounded-full border py-1 pr-3 pl-1.5 text-sm hover:bg-canvas ${attention ? 'border-(--warn-border) bg-(--warn-bg)' : 'border-line'}`}
                            >
                                <Responsible column={column} agents={agents} size={24} />
                                <span>{column.name}</span>
                                <span className="font-mono text-xs text-muted tabular-nums">{tasks.length}</span>
                            </button>
                            <div
                                id={popover}
                                popover="auto"
                                style={{ positionAnchor: `--${popover}`, positionArea: 'bottom span-right' }}
                                className="m-0 mt-1 max-h-[50dvh] w-72 overflow-y-auto rounded-xl border border-line bg-panel p-1.5 text-ink shadow-lg"
                            >
                                {tasks.length === 0 && <p className="p-2 text-sm text-muted">{t('board.none_here')}</p>}
                                {tasks.map((task) => (
                                    <button
                                        key={task.id}
                                        type="button"
                                        popoverTarget={popover}
                                        onClick={() => onOpenTask(task.id)}
                                        className="flex min-h-11 w-full flex-col items-start justify-center gap-1 rounded-lg px-2 py-1.5 text-left text-sm hover:bg-canvas"
                                    >
                                        <span className="line-clamp-2">{task.title}</span>
                                        <StateChip state={task.state} />
                                    </button>
                                ))}
                            </div>
                        </div>
                    );
                })}
                <button type="button" onClick={onOpenBoard} className={`ml-auto shrink-0 ${quiet}`}>
                    {t('board.open')}
                </button>
            </div>
        </nav>
    );
}

/** The whole `Board`. `Task`s move by drag and drop, or by "Mover para" in their drawer. */
export function BoardLens({
    board,
    url,
    agents,
    onOpenTask,
    onClose,
}: {
    board: Board;
    url: string;
    agents: ChannelAgent[];
    onOpenTask: (id: number) => void;
    onClose: () => void;
}) {
    const { t } = useI18n();
    const [over, setOver] = useState<number | null>(null);
    const [editing, setEditing] = useState<BoardColumn | 'new' | null>(null);
    const [adding, setAdding] = useState<number | null>(null);
    const [lining, setLining] = useState(false);
    const noAgentYet = !board.columns.some((column) => column.kind === 'agent');

    const drop = (event: DragEvent, column: BoardColumn) => {
        event.preventDefault();
        setOver(null);
        const task = board.tasks.find((item) => item.id === Number(event.dataTransfer.getData('text/task')));
        if (task && task.column_id !== column.id) {
            router.post(`${url}/tasks/${task.id}/moves`, { column_id: column.id }, { preserveScroll: true });
        }
    };

    return (
        <section aria-label="Board" className="flex min-h-0 flex-1 flex-col compact:overflow-y-auto">
            {/* On a phone the header has no room for the switch of the views. */}
            <button
                type="button"
                onClick={onClose}
                className={`shrink-0 border-b border-line min-[821px]:hidden ${quiet}`}
            >
                {t('board.back')}
            </button>
            {noAgentYet && board.can_configure && agents.length === 0 && (
                <p className="m-3 rounded-xl border border-accent/40 bg-accent/10 p-4 text-sm">
                    {t('board.add_agent')}
                </p>
            )}
            {noAgentYet && board.can_configure && agents.length > 0 && (
                <div className="m-3 flex flex-wrap items-center gap-3 rounded-xl border border-accent/40 bg-accent/10 p-4">
                    <p className="min-w-48 flex-1 text-sm">{t('board.give_column')}</p>
                    <button
                        type="button"
                        onClick={() => setLining(true)}
                        className="min-h-11 rounded-lg bg-accent px-4 text-sm font-semibold text-on-accent press"
                    >
                        {t('board.build_line')}
                    </button>
                    <button type="button" onClick={() => setEditing('new')} className={quiet}>
                        {t('board.build_by_hand')}
                    </button>
                </div>
            )}
            <ol className="flex shrink-0 flex-col gap-2 p-3 min-[821px]:min-h-0 min-[821px]:flex-1 min-[821px]:shrink min-[821px]:flex-row min-[821px]:overflow-auto">
                {board.columns.map((column) => {
                    const tasks = board.tasks.filter((task) => task.column_id === column.id);
                    const agent = agents.find((item) => item.id === column.agent_id);
                    const next = board.columns.find((item) => item.id === column.next_column_id);

                    return (
                        <li
                            key={column.id}
                            onDragOver={(event) => {
                                event.preventDefault();
                                setOver(column.id);
                            }}
                            onDragLeave={() => setOver((current) => (current === column.id ? null : current))}
                            onDrop={(event) => drop(event, column)}
                            className={`flex shrink-0 flex-col rounded-xl border bg-canvas min-[821px]:max-w-72 min-[821px]:min-w-44 [@media(max-height:500px)]:min-w-56 min-[821px]:flex-1 min-[821px]:shrink min-[821px]:overflow-hidden ${over === column.id ? 'border-accent' : 'border-line'}`}
                        >
                            <header className="relative flex gap-3 border-b border-line p-3 min-[821px]:flex-col min-[821px]:gap-2 [@media(max-height:500px)]:flex-row [@media(max-height:500px)]:p-2">
                                <Responsible column={column} agents={agents} size={36} />
                                <div className="min-w-0 flex-1 leading-tight">
                                    <h2 className="flex items-baseline gap-2 font-display font-semibold">
                                        <span className="min-w-0 break-words">{column.name}</span>
                                        <span className="font-mono text-xs font-normal text-muted">{tasks.length}</span>
                                    </h2>
                                    <p className="break-words text-xs text-muted">
                                        {column.kind === 'interactive_plan' && column.agent_id === null ? (
                                            board.can_configure ? (
                                                <button
                                                    type="button"
                                                    onClick={() => setEditing(column)}
                                                    className="relative font-medium text-accent underline-offset-2 after:absolute after:-inset-x-1 after:-inset-y-3.5 hover:underline"
                                                >
                                                    {t('board.choose_agent')}
                                                </button>
                                            ) : (
                                                t('board.no_agent')
                                            )
                                        ) : runsAgent(column.kind) ? (
                                            agent ? (
                                                `@${agent.name}`
                                            ) : (
                                                t('board.agent_out')
                                            )
                                        ) : column.kind === 'review' ? (
                                            t('board.a_person')
                                        ) : (
                                            t('board.nobody')
                                        )}
                                        {next && ` → ${next.name}`}
                                    </p>
                                </div>
                                {board.can_configure && (
                                    <button
                                        type="button"
                                        onClick={() => setEditing(column)}
                                        aria-label={t('board.edit_column', { name: column.name })}
                                        className="flex size-11 shrink-0 items-center justify-center rounded-lg text-muted hover:text-ink min-[821px]:absolute min-[821px]:top-1 min-[821px]:right-1 [@media(max-height:500px)]:hidden"
                                    >
                                        <MoreIcon />
                                    </button>
                                )}
                            </header>
                            <ul className="flex flex-col gap-2 p-2 empty:hidden min-[821px]:min-h-0 min-[821px]:overflow-y-auto min-[821px]:empty:flex">
                                {tasks.map((task) => (
                                    <TaskCard key={task.id} task={task} onOpen={() => onOpenTask(task.id)} />
                                ))}
                            </ul>
                            <button type="button" onClick={() => setAdding(column.id)} className={quiet}>
                                {t('board.add_task')}
                            </button>
                        </li>
                    );
                })}
            </ol>
            {board.can_configure && (
                <footer className="flex flex-wrap items-center gap-x-4 border-t border-line px-3 py-1.5 [@media(max-height:500px)]:hidden">
                    <button type="button" onClick={() => setEditing('new')} className={quiet}>
                        {t('board.add_column')}
                    </button>
                    <HandoffLimit url={url} limit={board.handoff_limit} />
                </footer>
            )}
            {editing && (
                <ColumnDialog
                    url={url}
                    board={board}
                    agents={agents}
                    column={editing === 'new' ? null : editing}
                    onClose={() => setEditing(null)}
                />
            )}
            {lining && <LineDialog url={url} agents={agents} onClose={() => setLining(false)} />}
            {adding !== null && (
                <NewTaskDialog
                    url={url}
                    board={board}
                    columnId={adding}
                    agents={agents}
                    onClose={() => setAdding(null)}
                />
            )}
        </section>
    );
}

function TaskCard({ task, onOpen }: { task: BoardTask; onOpen: () => void }) {
    const { t } = useI18n();
    const attention = waitsForAPerson(task.state) || task.state === 'approval';

    return (
        <li style={{ viewTransitionName: `task-${task.id}` }}>
            <button
                type="button"
                draggable
                onDragStart={(event) => event.dataTransfer.setData('text/task', String(task.id))}
                onClick={onOpen}
                className={`flex w-full cursor-grab flex-col items-start gap-2 rounded-lg border bg-panel p-3 text-left shadow-sm hover:border-accent active:cursor-grabbing ${attention ? 'border-(--warn-border)' : task.state === 'running' ? 'border-accent/60' : 'border-line'}`}
            >
                <span className="line-clamp-3 text-sm font-medium break-words">{task.title}</span>
                <span className="flex w-full flex-wrap items-center gap-2">
                    <StateChip state={task.state} />
                    {task.handoffs > 0 && (
                        <span className="ml-auto font-mono text-xs text-muted" title={t('board.handoffs_title')}>
                            ↪ {task.handoffs}
                        </span>
                    )}
                </span>
            </button>
        </li>
    );
}

function HandoffLimit({ url, limit }: { url: string; limit: number }): ReactNode {
    const { t } = useI18n();
    const form = useForm({ handoff_limit: limit });
    const input = useRef<HTMLInputElement>(null);

    return (
        <label className="flex items-center gap-2 text-xs text-muted">
            {t('board.handoff_limit')}
            <input
                ref={input}
                type="number"
                min={1}
                max={100}
                value={form.data.handoff_limit}
                onChange={(event) => form.setData('handoff_limit', Number(event.target.value))}
                onBlur={() => form.data.handoff_limit !== limit && form.put(`${url}/board`, { preserveScroll: true })}
                onKeyDown={(event) => event.key === 'Enter' && input.current?.blur()}
                className="min-h-11 w-20 rounded-lg border border-line bg-panel px-3 text-base text-ink"
            />
            {form.errors.handoff_limit && <span className="text-danger">{form.errors.handoff_limit}</span>}
        </label>
    );
}
