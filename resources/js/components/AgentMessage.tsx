import { Link, useHttp, usePage } from '@inertiajs/react';
import { Fragment, memo } from 'react';

import CliChip from '@/components/CliChip';
import MessageMenu, { hoverAction } from '@/components/MessageMenu';
import AgentAvatar, { type AvatarRing } from '@/components/AgentAvatar';
import ApprovalCard from '@/components/ApprovalCard';
import Attachments from '@/components/Attachments';
import MessageBody, { useWikiHref } from '@/components/MessageBody';
import Preview from '@/components/Preview';
import { PageTitle } from '@/components/WikiBody';
import { ThreadLink, ThreadReply } from '@/components/ThreadLink';
import { useApprovals } from '@/hooks/useApprovals';
import { useRunParts } from '@/hooks/useRunParts';
import { knownZone } from '@/lib/routines';
import { toolName } from '@/lib/tools';
import type { Shell } from '@/types/shell';
import type { ApprovalPayload, ApprovalState } from '@/types/approvals';
import type { AgentAuthor, MessagePayload, ThreadSummary } from '@/types/messages';
import type { PlanItem, ProjectedPart, RunBudget, RunPayload, ToolState } from '@/types/runs';

type Props = {
    message: MessagePayload;
    author: AgentAuthor;
    /** The `runs` URL of the `Channel`; "Parar" deletes `<runsUrl>/<run id>`. */
    runsUrl: string;
    onRun: (run: RunPayload) => void;
    onMarkUnread: (messageId: number) => void;
    /** Only an `Owner` or `Admin` gets it: moderation deletes the `Message` of an `Agent`. */
    onDelete?: (messageId: number) => void;
    /** The `Thread` of the `Message`, as the list currently knows it. */
    thread?: ThreadSummary | null;
    /** Opens the `Thread` drawer; absent inside a `Thread`, which has no `Thread` of its own. */
    onOpenThread?: (messageId: number) => void;
};

const WAITING: Record<NonNullable<RunPayload['wait_reason']>, string> = {
    device_offline: 'Na fila — aguardando o Device',
    agent_busy: 'Na fila — o Agent está ocupado',
    root_busy: 'Na fila — a pasta está em uso',
};

function ringOf(run: RunPayload): AvatarRing {
    if (run.wait_reason === 'device_offline') {
        return 'off';
    }

    if (run.pending_approvals > 0) {
        return 'approval';
    }

    if (run.status === 'queued' || run.status === 'running') {
        return run.status;
    }

    return 'idle';
}

/** The seal by the name: a `Session` that began again. The first `Run` of a `Session` has nothing to renew. */
function sessionSeal(run: RunPayload): string | null {
    if (run.session_start === 'reseeded') {
        return 'Session recriada com as últimas 50 Messages';
    }

    return run.session_start === 'fresh' && !run.first_in_session ? 'Session nova' : null;
}

function statusLine(run: RunPayload): string | null {
    if (run.status === 'queued') {
        return run.wait_reason ? WAITING[run.wait_reason] : 'Na fila';
    }
    if (run.status === 'running') {
        return run.stopping ? 'Parando…' : run.pending_approvals > 0 ? 'Aguardando aprovação' : 'Em execução';
    }

    return null;
}

const BUDGET_WINDOW = { daily: 'diário', weekly: 'semanal', monthly: 'mensal' } as const;

/** In the zone of the cut; a cut recorded before the zone was kept reads in the zone of the `Workspace`. */
function resetsAt(budget: RunBudget, workspaceZone: string): string {
    return new Intl.DateTimeFormat('pt-BR', {
        day: '2-digit',
        month: '2-digit',
        hour: '2-digit',
        minute: '2-digit',
        timeZone: knownZone(budget.timezone || workspaceZone),
    }).format(new Date(budget.resets_at));
}

/** "Budget esgotado: teto diário do Agent (12.400 / 12.000) · volta em 09/12, 00:00": which ceiling cut the `Run`, with the
 * numbers of the cut and the date, because the line stays in the conversation after the window turns. */
function budgetLine(run: RunPayload, number: Intl.NumberFormat, workspaceZone: string): string {
    const { budget } = run;
    if (budget === null) {
        return 'Budget esgotado';
    }
    const scope = budget.scope === 'agent' ? 'do Agent' : 'do Device';

    return `Budget esgotado: teto ${BUDGET_WINDOW[budget.window]} ${scope} (${number.format(budget.used)} / ${number.format(budget.limit)}) · volta em ${resetsAt(budget, workspaceZone)}`;
}

/** What the `Run` spent, as the `Budget` counts it: the read of the cache is not in the total (ADR 0011). */
function spent(run: RunPayload): number {
    const { input, cache_write, output } = run.tokens ?? { input: 0, cache_write: 0, output: 0 };

    return input + cache_write + output;
}

/** The four counts of the `Run`, for the hover of the footer. */
function tokensDetail(run: RunPayload): string | undefined {
    if (run.tokens === null) {
        return undefined;
    }
    const number = new Intl.NumberFormat('pt-BR');
    const { input, cache_write, cache_read, output } = run.tokens;

    return `input ${number.format(input)} · cache_write ${number.format(cache_write)} · output ${number.format(output)} · cache_read ${number.format(cache_read)} (fora do Budget)`;
}

/** The end of the `Run` in words, with the tokens it spent before it stopped, failed or was interrupted. */
function footer(run: RunPayload, workspaceZone: string): string | null {
    const end = ending(run, workspaceZone);
    const total = spent(run);
    if (end === null || run.status === 'completed' || total === 0) {
        return end;
    }

    return `${end} · ${new Intl.NumberFormat('pt-BR').format(total)} tokens neste Run`;
}

function ending(run: RunPayload, workspaceZone: string): string | null {
    const number = new Intl.NumberFormat('pt-BR');

    switch (run.status) {
        case 'completed':
            return `${number.format(spent(run))} tokens`;
        case 'failed':
            return run.error ? `Falhou: ${run.error}` : 'Falhou';
        case 'interrupted':
            return run.cause === 'process_lost'
                ? 'Interrompido: o Device perdeu o processo do Run'
                : 'Interrompido: o Device ficou fora por mais de 10 min';
        case 'stopped':
            if (run.cause === 'task_moved') {
                return 'Parado: a Task saiu da coluna';
            }
            if (run.cause === 'column_changed') {
                return 'Parado: a coluna mudou';
            }
            if (run.cause === 'task_paused') {
                return 'Parado: a Task foi pausada';
            }
            if (run.cause === 'budget') {
                return budgetLine(run, number, workspaceZone);
            }

            return run.started_at === null ? 'Parado na fila' : 'Parado por um Member';
        default:
            return null;
    }
}

/** A pending approval wins over a rejected one: the tool waits for the last card of its part. */
function askedOf(approvals: ApprovalPayload[], index: number): ApprovalState | undefined {
    const states = approvals.filter((approval) => approval.part_index === index).map((approval) => approval.state);

    return states.includes('pending') ? 'pending' : states.includes('rejected') ? 'rejected' : undefined;
}

/** A read of a title with no page is an answer, not a failure: the Agent learns it may create the page. */
function missing(part: { name: string; output: string | null }): boolean {
    return (
        part.name === 'mcp__regents__wiki_read' && (part.output?.includes('There is no page with that title') ?? false)
    );
}

/** "Comando" is the one masculine tool name; Edição, Leitura, Busca and "ferramenta" are feminine. */
function toolState(name: string, state: ToolState | 'interrupted' | 'pending' | 'rejected'): string {
    const ending = name === 'Comando' ? 'o' : 'a';

    switch (state) {
        case 'running':
            return 'em execução';
        case 'failed':
            return 'falhou';
        case 'pending':
            return 'aguardando aprovação';
        case 'completed':
            return `concluíd${ending}`;
        case 'interrupted':
            return `interrompid${ending}`;
        case 'rejected':
            return `rejeitad${ending}`;
    }
}
/** The words a Wiki tool ran on: the query of a search, or the page it read or wrote, as a link, with its revision. */
function WikiArgument({ name, input, output }: { name: string; input: unknown; output: string | null }) {
    const { href } = useWikiHref();
    const field = (key: string) => {
        const value = typeof input === 'object' && input !== null ? (input as Record<string, unknown>)[key] : undefined;

        return typeof value === 'string' && value.trim() ? value.trim() : null;
    };
    if (name === 'mcp__regents__wiki_search') {
        const query = field('query');

        return query && <span className="break-words">“{query}”</span>;
    }
    const title = field('title');
    if (!title || (name !== 'mcp__regents__wiki_read' && name !== 'mcp__regents__wiki_write')) {
        return null;
    }
    const revision = output?.match(/revision (\d+)/)?.[1];

    return (
        <>
            <Link href={href(title)} className="break-words text-accent underline">
                <PageTitle>{title}</PageTitle>
            </Link>
            {revision && <span className="text-muted"> · revisão {revision}</span>}
        </>
    );
}

const PLAN_MARKS: Record<PlanItem['state'], string> = {
    pending: '☐',
    in_progress: '◐',
    completed: '☑',
};

/** `ended`: the `Run` is over, so a tool still `running` lost its process; `stopped`: a Member stopped it, so a tool
 * that did not complete was cut, not failed. `asked`: the state of the approval of this part. */
function PartView({
    part,
    ended,
    stopped,
    asked,
}: {
    part: ProjectedPart;
    ended: boolean;
    stopped: boolean;
    asked?: ApprovalState;
}) {
    switch (part.type) {
        case 'text':
            return part.text === '' ? null : <MessageBody body={part.text} />;
        case 'reasoning':
            return (
                <details className="text-sm text-muted">
                    <summary className="min-h-11 cursor-pointer py-2">Raciocínio</summary>
                    <p className="whitespace-pre-wrap break-words">{part.text}</p>
                </details>
            );
        case 'tool': {
            const input = typeof part.input === 'string' ? part.input : JSON.stringify(part.input, null, 2);

            return (
                <details className="text-sm">
                    <summary className="min-h-11 cursor-pointer py-2">
                        <span className="font-medium">{toolName(part.name)}</span>{' '}
                        <WikiArgument name={part.name} input={part.input} output={part.output} />{' '}
                        <span className="text-muted">
                            {missing(part)
                                ? 'não achou a página'
                                : toolState(
                                      toolName(part.name),
                                      asked === 'pending' || asked === 'rejected'
                                          ? asked
                                          : (ended && part.state === 'running') || (stopped && part.state === 'failed')
                                            ? 'interrupted'
                                            : part.state,
                                  )}
                        </span>
                    </summary>
                    <Preview label="Entrada" text={input ?? ''} />
                    {part.output !== null && <Preview label="Saída" text={part.output} />}
                </details>
            );
        }
        case 'plan':
            return (
                <ul className="text-sm">
                    {part.items.map((item, index) => (
                        <li key={index} className="flex gap-2">
                            <span aria-hidden="true">{PLAN_MARKS[item.state]}</span>
                            <span className={item.state === 'completed' ? 'text-muted line-through' : undefined}>
                                {item.text}
                            </span>
                        </li>
                    ))}
                </ul>
            );
        default:
            return null;
    }
}

/** A `Message` of an `Agent`: the avatar with the ring of its `Run`, the status line and, once it ends, the footer. */
function AgentMessage({ message, author, runsUrl, onRun, onMarkUnread, onDelete, thread = null, onOpenThread }: Props) {
    const run = message.run;
    const parts = useRunParts(run?.id, message.parts ?? []);
    const approvals = useApprovals(message.id, message.approvals ?? []);
    const http = useHttp<object, { run: RunPayload }>();
    const cli = run?.cli ?? null;
    const { shell } = usePage<{ shell: Shell }>().props;
    const status = run && statusLine(run);
    const active = !!run && (run.status === 'queued' || run.status === 'running');
    const end = run && footer(run, shell.workspace.timezone);
    const seal = run && sessionSeal(run);

    const stop = () => {
        if (run) {
            void http.delete(`${runsUrl}/${run.id}`).then((response) => response && onRun(response.run));
        }
    };

    return (
        <li
            id={`message-${message.id}`}
            className="group flex scroll-mt-4 gap-3 rounded-lg px-2 py-1.5 transition-colors duration-500 data-[focused=true]:bg-accent/15 data-[focused=true]:ring-2 data-[focused=true]:ring-accent/50"
        >
            <AgentAvatar kit={author.kit} size={32} ring={run ? ringOf(run) : 'idle'} agentId={author.agent_id} />
            <div className="min-w-0 max-w-[80ch] flex-1">
                <div className="flex items-center">
                    <p className="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-1 text-sm font-semibold">
                        {author.name} {cli && <CliChip cli={cli} />}
                        {seal && (
                            <span className="rounded-full border border-line px-2 py-0.5 text-xs font-normal text-muted">
                                {seal}
                            </span>
                        )}
                    </p>
                    <MessageMenu
                        messageId={message.id}
                        onReply={!thread && onOpenThread ? () => onOpenThread(message.id) : undefined}
                        onMarkUnread={() => onMarkUnread(message.id)}
                        onDelete={onDelete ? () => onDelete(message.id) : undefined}
                    />
                </div>
                {parts.length > 0
                    ? parts.map((part, index) => (
                          <Fragment key={index}>
                              <PartView
                                  part={part}
                                  ended={!!run && run.status !== 'queued' && run.status !== 'running'}
                                  stopped={run?.status === 'stopped'}
                                  asked={askedOf(approvals, index)}
                              />
                              {approvals
                                  .filter((approval) => approval.part_index === index)
                                  .map((approval) => (
                                      <ApprovalCard key={approval.id} approval={approval} />
                                  ))}
                          </Fragment>
                      ))
                    : message.body !== '' && <MessageBody body={message.body} />}
                <Attachments attachments={message.attachments} />
                {approvals
                    .filter((approval) => approval.part_index === null || approval.part_index >= parts.length)
                    .map((approval) => (
                        <ApprovalCard key={approval.id} approval={approval} />
                    ))}
                {run?.status === 'completed' &&
                    !parts.some((part) => part.type === 'text' && part.text.trim() !== '') &&
                    approvals.some((approval) => approval.state === 'rejected') && (
                        <p className="text-sm text-muted">{author.name} parou depois da rejeição, sem resposta.</p>
                    )}
                {(status || active) && (
                    <div className="flex items-center justify-between gap-2">
                        <p role="status" className="text-sm text-muted">
                            {status}
                        </p>
                        {active && (
                            <button
                                type="button"
                                onClick={stop}
                                disabled={http.processing || run?.stopping}
                                aria-label={`Parar o Run de ${author.name}`}
                                className="-mr-2 min-h-11 rounded-lg px-2 text-sm text-muted transition-colors duration-200 ease-ui hover:text-ink disabled:cursor-progress disabled:opacity-60"
                            >
                                Parar
                            </button>
                        )}
                    </div>
                )}
                {end &&
                    (run?.status === 'failed' ? (
                        <p className="text-sm text-danger">
                            {end}
                            {/model/i.test(run.error ?? '') && (
                                <>
                                    {' '}
                                    <Link
                                        href={`/workspaces/${shell.workspace.id}/agents/${author.agent_id}`}
                                        className="underline"
                                    >
                                        Editar o Agent
                                    </Link>
                                </>
                            )}
                        </p>
                    ) : run?.cause === 'budget' ? (
                        <p
                            className="mt-1 rounded-lg border border-danger/30 bg-danger/10 px-3 py-2 text-sm font-medium text-danger tabular-nums"
                            title={tokensDetail(run)}
                        >
                            {end}
                        </p>
                    ) : (
                        <p className="text-xs text-muted" title={run ? tokensDetail(run) : undefined}>
                            {end}
                        </p>
                    ))}
                {run?.warnings.map((server) => (
                    <p key={server} className="text-xs text-(--warn-fg)">
                        O servidor MCP {server} não respondeu: este Run seguiu sem as ferramentas dele.
                    </p>
                ))}
                {run?.blocked_mentions.map((mention) => (
                    <p key={mention.agent_id} className="text-xs text-muted">
                        A menção a @{mention.name} não disparou: a cadeia entre Agents chegou a 10 disparos sem uma
                        Message humana. Envie uma Message para continuar.
                    </p>
                ))}
                {thread && onOpenThread && <ThreadLink messageId={message.id} thread={thread} onOpen={onOpenThread} />}
                {/* Below the content, so a long reply keeps the full width on a phone. */}
                <div className="-ml-2 flex flex-wrap">
                    {!thread && onOpenThread && <ThreadReply messageId={message.id} onOpen={onOpenThread} />}
                    <button
                        type="button"
                        onClick={() => onMarkUnread(message.id)}
                        aria-label="Marcar como não lida"
                        className="min-h-11 rounded-lg px-2 text-xs text-muted transition-colors duration-200 ease-ui hover:text-ink max-lg:hidden pointer-fine:opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
                    >
                        {/* Short on a phone, so Parar and Responder em Thread stay on one line. */}
                        <span className="sm:hidden">Não lida</span>
                        <span className="max-sm:hidden">Marcar como não lida</span>
                    </button>
                    {onDelete && (
                        <button type="button" onClick={() => onDelete(message.id)} className={hoverAction}>
                            Apagar
                        </button>
                    )}
                </div>
            </div>
        </li>
    );
}

export default memo(AgentMessage);
