import { router, useForm, usePage } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { Responsible, StateChip } from '@/components/Board';
import Composer from '@/components/Composer';
import MessageList from '@/components/MessageList';
import type { MemberMention } from '@/components/MentionAutocomplete';
import NotificationBell from '@/components/NotificationBell';
import { drawerDialogClass, useDrawerMessages } from '@/components/ThreadDrawer';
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
    const { shell, errors } = usePage<{ shell: Shell; errors: Record<string, string> }>().props;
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
                        {task.handoffs > 0 && ` · ${task.handoffs} de ${board.handoff_limit} Handoffs`}
                    </p>
                </div>
                <NotificationBell url={threadUrl} initial={open.notification_level} />
                <button type="button" onClick={onClose} className={quiet}>
                    Fechar
                </button>
            </header>
            <div className="flex max-h-[55%] shrink-0 flex-col [@media(max-height:500px)]:max-h-[45%] gap-3 overflow-y-auto border-b border-line p-4">
                <ol
                    aria-label="Caminho no Board"
                    className="flex flex-wrap items-center gap-1 [@media(max-height:500px)]:hidden"
                >
                    {board.columns.map((item) => (
                        <li
                            key={item.id}
                            aria-current={item.id === task.column_id ? 'step' : undefined}
                            className={`flex shrink-0 items-center gap-1 rounded-full border py-0.5 pr-2 pl-1 text-xs ${item.id === task.column_id ? 'border-accent bg-accent/10 font-semibold' : task.path.includes(item.id) ? 'border-line text-ink' : 'border-line text-muted'}`}
                        >
                            <Responsible column={item} agents={agents} size={18} />
                            {item.name}
                        </li>
                    ))}
                </ol>
                {REASONS[task.state] && <p className="text-sm text-muted">{REASONS[task.state]}</p>}
                {column?.kind === 'review' && !task.paused && (
                    <ReviewActions key={task.column_id} task={task} board={board} url={url} />
                )}
                <div className="flex flex-wrap items-center gap-2">
                    <label className="flex items-center gap-2 text-sm text-muted">
                        Mover para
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
                                coluna…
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
                            onClick={() => router.delete(`${url}/tasks/${task.id}/pause`, { preserveScroll: true })}
                            className={`border border-line ${quiet}`}
                        >
                            Rodar de novo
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
                            {task.paused ? 'Retomar' : 'Pausar'}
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
                        <summary className="min-h-11 cursor-pointer content-center text-muted">Descrição</summary>
                        <p className="mt-1 whitespace-pre-wrap break-words">{task.description}</p>
                    </details>
                )}
            </div>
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
                placeholder="Escrever nesta Task…"
                agents={agents}
                members={members}
                hint={
                    task.paused
                        ? 'Task pausada: as Messages não disparam Run'
                        : agent
                          ? `Responde para @${agent.name} sem precisar de @`
                          : 'Use @ para chamar um Agent'
                }
                uploadUrl={`${threadUrl}/attachments`}
                onSend={send}
            />
        </dialog>
    );
}

const REASONS: Partial<Record<BoardTask['state'], string>> = {
    no_signal: 'O Agent terminou sem concluir a etapa. Responda abaixo, rode de novo ou mova.',
    no_destination: 'A etapa terminou, mas a coluna não tem destino. Mova a Task.',
    rejected: 'Um Agent devolveu a Task para cá. Leia o motivo abaixo antes de decidir.',
    held: 'O Agent concluiu quando a Task não podia andar. Mova ou rode de novo.',
    limit: 'Muitos Handoffs seguidos sem uma pessoa. Escreva, rode de novo ou mova.',
    failed: 'O Run falhou. Veja o motivo na conversa.',
    not_started: 'O Agent desta coluna não rodou nesta Task. Confira se ele está no canal e rode de novo.',
    blocked: 'O Agent está pausado ou o Device está offline. O Run começa quando ele voltar.',
    queued: 'O Agent está ocupado com outro Run. Este começa quando aquele terminar.',
    approval: 'O Agent pede permissão para continuar. Responda no pedido, na conversa abaixo.',
};

function ReviewActions({ task, board, url }: { task: BoardTask; board: Board; url: string }) {
    // After a rejection of an `Agent`, sending it back is the likely act, and approving is the exception.
    const rejected = task.state === 'rejected';
    const [rejecting, setRejecting] = useState(false);
    // A second click must not approve the next review `Column` without the person seeing it.
    const approval = useForm({ decision: 'approve' });
    const form = useForm({ decision: 'reject', column_id: task.path[0] ?? null, instruction: '' });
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
                        onClick={() => approval.post(`${url}/tasks/${task.id}/reviews`, { preserveScroll: true })}
                        className={`min-h-11 rounded-lg px-4 text-sm font-semibold disabled:opacity-50 ${rejected ? 'order-last border border-line bg-panel' : 'bg-accent text-on-accent'}`}
                    >
                        {rejected ? 'Aprovar mesmo assim' : 'Aprovar'} → {next.name}
                    </button>
                ) : (
                    <p className="text-sm text-muted">Sem destino: mova a Task para aprovar.</p>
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
                        Devolver…
                    </button>
                )}
            </div>
            {rejecting && (
                <form onSubmit={submit} className="flex flex-col gap-2">
                    <label className="flex items-center gap-2 text-sm">
                        Para
                        <select
                            value={form.data.column_id ?? ''}
                            onChange={(event) => form.setData('column_id', Number(event.target.value))}
                            className={field}
                        >
                            {back.map((item) => (
                                <option key={item.id} value={item.id}>
                                    {item.name}
                                    {item.kind === 'agent' ? ' (Agent)' : ''}
                                </option>
                            ))}
                        </select>
                    </label>
                    <textarea
                        autoFocus
                        required
                        rows={3}
                        maxLength={8000}
                        aria-label="O que precisa mudar"
                        placeholder="O que precisa mudar"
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
                        Devolver
                    </button>
                </form>
            )}
        </div>
    );
}
