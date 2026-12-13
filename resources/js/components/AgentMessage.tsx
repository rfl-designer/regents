import { Link, router, useHttp, usePage } from '@inertiajs/react';
import { Fragment, memo, useId, useState } from 'react';

import CliChip from '@/components/CliChip';
import MessageMenu, { hoverAction, hoverBar } from '@/components/MessageMenu';
import AgentAvatar, { type AvatarRing } from '@/components/AgentAvatar';
import ApprovalCard from '@/components/ApprovalCard';
import Attachments from '@/components/Attachments';
import { ChevronIcon } from '@/components/Icons';
import BudgetAdvice from '@/components/BudgetAdvice';
import MessageBody, { useWikiHref } from '@/components/MessageBody';
import Preview from '@/components/Preview';
import RetryState from '@/components/RetryState';
import RunDetailsDrawer from '@/components/RunDetailsDrawer';
import RunRetryButton from '@/components/RunRetryButton';
import { PageTitle } from '@/components/WikiBody';
import { ThreadLink, ThreadReply } from '@/components/ThreadLink';
import { useApprovals } from '@/hooks/useApprovals';
import { useRunParts } from '@/hooks/useRunParts';
import { WINDOW_LABEL } from '@/components/BudgetBar';
import { formatDate, type Key, type Locale, translate, type Translate, useI18n } from '@/lib/i18n';
import { knownZone } from '@/lib/routines';
import { focusMessage } from '@/lib/focusMessage';
import { withQuery } from '@/lib/query';
import { briefError, clockOf, groupParts, lastPlan, RETRYABLE, workSummary } from '@/lib/runs';
import { toolKind, toolName, toolTarget } from '@/lib/tools';
import type { Shell } from '@/types/shell';
import type { ApprovalPayload, ApprovalState } from '@/types/approvals';
import type { AgentAuthor, MessagePayload, ThreadSummary } from '@/types/messages';
import type { PlanItem, ProjectedPart, RunBudget, RunPayload, ToolState } from '@/types/runs';

type PageProps = {
    shell: Shell;
    conversation?: { channel: { is_participant: boolean } };
    /** Only for an Owner or Admin who participates: the "Pastas" popover is on the page. */
    channel_roots?: FolderRow[] | null;
};

type Props = {
    message: MessagePayload;
    author: AgentAuthor;
    /** The last `Run` that retries this one, when the conversation still has its reply. */
    retry?: RunPayload;
    /** The `runs` URL of the `Channel`; "Stop" deletes `<runsUrl>/<run id>`. */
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

const WAITING: Record<NonNullable<RunPayload['wait_reason']>, Key> = {
    device_offline: 'run.queued_device',
    session_busy: 'run.queued_session',
    cap_reached: 'run.queued_cap',
    root_busy: 'run.queued_root',
};

export function ringOf(run: RunPayload): AvatarRing {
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
function sessionSeal(run: RunPayload, t: Translate): string | null {
    if (run.session_start === 'reseeded') {
        return t('run.seal_reseeded');
    }

    return run.session_start === 'fresh' && !run.first_in_session ? t('run.seal_fresh') : null;
}

type FolderRow = { root: string | null; outside: boolean };

/**
 * A Run that waits for its folder points the Owner or Admin to the "Pastas" popover, the way out of the wait.
 * A Channel whose folders are all in force has nothing to give: its Agents wait for each other there (Spec 180).
 */
export function offersFolder(run: RunPayload, channelRoots: FolderRow[] | null | undefined): boolean {
    // shortcut: the payload has no Device, so any Device without a folder in force counts; exact with one Device.
    return (
        run.status === 'queued' &&
        run.wait_reason === 'root_busy' &&
        !!channelRoots?.some((row) => row.root === null || row.outside)
    );
}

export function statusLine(run: RunPayload, t: Translate): string | null {
    if (run.status === 'queued') {
        return t(run.wait_reason ? WAITING[run.wait_reason] : 'run.queued');
    }
    if (run.status === 'running') {
        return t(run.stopping ? 'run.stopping' : run.pending_approvals > 0 ? 'run.awaiting_approval' : 'run.running');
    }

    return null;
}

/** In the zone of the cut; a cut recorded before the zone was kept reads in the zone of the `Workspace`. */
function resetsAt(budget: RunBudget, workspaceZone: string, locale: Locale): string {
    return formatDate(locale, budget.resets_at, {
        day: '2-digit',
        month: '2-digit',
        hour: '2-digit',
        minute: '2-digit',
        timeZone: knownZone(budget.timezone || workspaceZone),
    });
}

/** "Budget esgotado: teto diário do Agent (12.400 / 12.000) · volta em 09/12, 00:00": which ceiling cut the `Run`, with the
 * numbers of the cut and the date, because the line stays in the conversation after the window turns. */
function budgetLine(run: RunPayload, locale: Locale, workspaceZone: string): string {
    const { budget } = run;
    if (budget === null) {
        return translate(locale, 'run.budget_exhausted');
    }

    return translate(locale, budget.scope === 'agent' ? 'run.budget_agent' : 'run.budget_device', {
        window: translate(locale, WINDOW_LABEL[budget.window]),
        used: budget.used,
        limit: budget.limit,
        when: resetsAt(budget, workspaceZone, locale),
    });
}

/** What the `Run` spent, as the `Budget` counts it: the read of the cache is not in the total (ADR 0011). */
function spent(run: RunPayload): number {
    const { input, cache_write, output } = run.tokens ?? { input: 0, cache_write: 0, output: 0 };

    return input + cache_write + output;
}

/** The four counts of the `Run`, for the hover of the footer. */
function tokensDetail(run: RunPayload, locale: Locale): string | undefined {
    if (run.tokens === null) {
        return undefined;
    }

    return translate(locale, 'run.tokens_detail', run.tokens);
}

/** The end of the `Run` in words, with the tokens it spent before it stopped, failed or was interrupted. */
function footer(run: RunPayload, locale: Locale, workspaceZone: string): string | null {
    const end = ending(run, locale, workspaceZone);
    const total = spent(run);
    if (end === null || run.status === 'completed' || total === 0) {
        return end;
    }

    return translate(locale, 'run.footer_tokens', { end, total });
}

function ending(run: RunPayload, locale: Locale, workspaceZone: string): string | null {
    const t: Translate = (key, params) => translate(locale, key, params);

    switch (run.status) {
        case 'completed':
            return t('run.tokens', { total: spent(run) });
        case 'failed': {
            const brief = briefError(run.error);

            return brief ? t('run.failed_with', { error: brief }) : t('run.failed');
        }
        case 'interrupted':
            return t(run.cause === 'process_lost' ? 'run.lost_process' : 'run.device_away');
        case 'stopped':
            if (run.cause === 'task_moved') {
                return t('run.task_moved');
            }
            if (run.cause === 'column_changed') {
                return t('run.column_changed');
            }
            if (run.cause === 'task_paused') {
                return t('run.task_paused');
            }
            if (run.cause === 'budget') {
                return budgetLine(run, locale, workspaceZone);
            }

            return t(run.started_at === null ? 'run.stopped_queue' : 'run.stopped_member');
        default:
            return null;
    }
}

/** A pending approval wins over a rejected one: the tool waits for the last card of its part. */
export function askedOf(approvals: ApprovalPayload[], index: number): ApprovalState | undefined {
    const states = approvals.filter((approval) => approval.part_index === index).map((approval) => approval.state);

    return states.includes('pending') ? 'pending' : states.includes('rejected') ? 'rejected' : undefined;
}

/** A read of a title with no page is an answer, not a failure: the Agent learns it may create the page. */
function missing(part: { name: string; output: string | null }): boolean {
    return (
        part.name === 'mcp__regents__wiki_read' && (part.output?.includes('There is no page with that title') ?? false)
    );
}

/** In Portuguese "Comando" is the one masculine tool name; Edição, Leitura, Busca and "ferramenta" are feminine. */
function toolState(raw: string, state: ToolState | 'interrupted' | 'pending' | 'rejected', t: Translate): string {
    const gender = toolKind(raw) === 'tool.command' ? 'm' : 'f';

    switch (state) {
        case 'running':
            return t('run.tool_running');
        case 'failed':
            return t('run.tool_failed');
        case 'pending':
            return t('run.tool_pending');
        case 'completed':
            return t(gender === 'm' ? 'run.tool_completed_m' : 'run.tool_completed_f');
        case 'interrupted':
            return t(gender === 'm' ? 'run.tool_interrupted_m' : 'run.tool_interrupted_f');
        case 'rejected':
            return t(gender === 'm' ? 'run.tool_rejected_m' : 'run.tool_rejected_f');
    }
}

/** The words a Wiki tool ran on: the query of a search, or the page it read or wrote, as a link, with its revision. */
function WikiArgument({ name, input, output }: { name: string; input: unknown; output: string | null }) {
    const { t } = useI18n();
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
            {revision && <span className="text-muted"> · {t('wiki.revision_of', { revision })}</span>}
        </>
    );
}

/** A path reads as its file, the whole path in `title`; a long command is cut, so a step stays one line. */
function ToolTarget({ input }: { input: unknown }) {
    const target = toolTarget(input);
    if (target === null) {
        return null;
    }
    const file = !/\s/.test(target) && target.includes('/') ? target.split('/').pop() : null;
    const shown = file || (target.length > 80 ? `${target.slice(0, 79)}…` : target);

    return (
        <span title={target} className="break-all font-mono text-xs text-muted">
            {shown}
        </span>
    );
}

const PLAN_MARKS: Record<PlanItem['state'], string> = {
    pending: '☐',
    in_progress: '◐',
    completed: '☑',
};

/** `ended`: the `Run` is over, so a tool still `running` lost its process; `stopped`: a Member stopped it, so a tool
 * that did not complete was cut, not failed. `asked`: the state of the approval of this part. */
export function PartView({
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
    const { t } = useI18n();

    switch (part.type) {
        case 'text':
            return part.text === '' ? null : <MessageBody body={part.text} />;
        case 'reasoning':
            return <p className="whitespace-pre-wrap break-words py-1 text-sm text-muted">{part.text}</p>;
        case 'tool': {
            const input = typeof part.input === 'string' ? part.input : JSON.stringify(part.input, null, 2);

            return (
                <details className="text-sm">
                    <summary className="min-h-8 cursor-pointer py-1 [overflow-wrap:anywhere] pointer-coarse:min-h-11 pointer-coarse:py-2">
                        <span className="font-medium">{toolName(part.name, t)}</span>{' '}
                        {part.name.startsWith('mcp__regents__wiki_') ? (
                            <WikiArgument name={part.name} input={part.input} output={part.output} />
                        ) : (
                            <ToolTarget input={part.input} />
                        )}{' '}
                        <span className="text-muted">
                            {missing(part)
                                ? t('run.page_missing')
                                : toolState(
                                      part.name,
                                      asked === 'pending' || asked === 'rejected'
                                          ? asked
                                          : (ended && part.state === 'running') || (stopped && part.state === 'failed')
                                            ? 'interrupted'
                                            : part.state,
                                      t,
                                  )}
                        </span>
                    </summary>
                    <Preview label={t('approval.input')} text={input ?? ''} />
                    {part.output !== null && <Preview label={t('approval.output')} text={part.output} />}
                </details>
            );
        }
        case 'plan':
            return (
                <ul className="text-sm">
                    {part.items.map((item, index) => (
                        <li key={index} className="flex gap-2">
                            <span aria-hidden="true">{PLAN_MARKS[item.state]}</span>
                            <span
                                className={`min-w-0 break-words ${item.state === 'completed' ? 'text-muted line-through' : ''}`}
                            >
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

/** The tools of a segment that failed; a tool that a Member stopped, or that lost its process, was cut, not failed. */
function failures(parts: ProjectedPart[], stopped: boolean): number {
    return stopped ? 0 : parts.filter((part) => part.type === 'tool' && part.state === 'failed').length;
}

/**
 * The work between two texts of a reply (reasoning, tools, plan) in one line that opens: "Pensou, leu 2 arquivos e fez
 * 1 busca · plano 3/5". While the `Run` is on it, the line shows the current step.
 */
export function WorkGroup({
    parts,
    indexes,
    active,
    stopped,
    approvals,
}: {
    parts: ProjectedPart[];
    indexes: number[];
    active: boolean;
    stopped: boolean;
    approvals: ApprovalPayload[];
}) {
    const { t, locale } = useI18n();
    const [open, setOpen] = useState(false);
    // A long Run has hundreds of steps: they mount on the first open, and stay for the close to animate.
    const [opened, setOpened] = useState(false);
    const id = useId();
    const work = indexes.map((index) => parts[index]);
    const plan = lastPlan(work);
    const planAt = indexes.findLast((index) => parts[index].type === 'plan');
    const current = active
        ? work.findLast((part) => part.open || (part.type === 'tool' && part.state === 'running'))
        : undefined;
    const failed = failures(work, stopped);

    return (
        <div>
            <button
                type="button"
                aria-expanded={open}
                aria-controls={id}
                onClick={() => {
                    setOpen(!open);
                    setOpened(true);
                }}
                className="-ml-1 flex min-h-8 w-full min-w-0 items-start gap-1.5 rounded-lg px-1 py-1.5 text-left text-sm text-muted transition-colors duration-150 ease-ui hover:text-ink pointer-coarse:min-h-11 pointer-coarse:py-3"
            >
                <span className={`mt-0.5 transition-transform duration-150 ease-ui ${open ? 'rotate-90' : ''}`}>
                    <ChevronIcon />
                </span>
                {current ? (
                    <>
                        <span
                            aria-hidden="true"
                            className="mt-2 size-1.5 shrink-0 animate-pulse rounded-full bg-accent"
                        />
                        <span className="min-w-0 truncate">
                            {current.type === 'tool' ? (
                                <>
                                    {toolName(current.name, t)} <ToolTarget input={current.input} />
                                </>
                            ) : (
                                t('run.reasoning')
                            )}
                        </span>
                    </>
                ) : (
                    <span className="min-w-0 break-words">
                        {workSummary(work, locale, t)}
                        {failed > 0 && (
                            <span className="text-danger"> · {t('run.work_failed', { count: failed })}</span>
                        )}
                        {plan &&
                            ` · ${t('run.work_plan', {
                                done: plan.filter((item) => item.state === 'completed').length,
                                total: plan.length,
                            })}`}
                    </span>
                )}
            </button>
            <div
                id={id}
                inert={!open}
                className={`grid transition-[grid-template-rows] duration-200 ease-ui ${open ? 'grid-rows-[1fr]' : 'grid-rows-[0fr]'}`}
            >
                <div className="min-h-0 overflow-hidden">
                    <div className="mb-1 ml-[7px] border-l border-line pl-4">
                        {opened &&
                            indexes.map((index) =>
                                parts[index].type === 'plan' && index !== planAt ? null : (
                                    <PartView
                                        key={index}
                                        part={parts[index]}
                                        ended={!active}
                                        stopped={stopped}
                                        asked={askedOf(approvals, index)}
                                    />
                                ),
                            )}
                    </div>
                </div>
            </div>
        </div>
    );
}

const textLink =
    'min-h-11 text-sm text-accent underline decoration-accent/40 transition-colors duration-200 ease-ui hover:decoration-accent';

/** In the place of "Reexecutar": how the new attempt goes and the way to its reply, so nobody retries twice by mistake. */
function RetryLine({ retry }: { retry: RunPayload }) {
    const { t } = useI18n();

    return (
        <>
            <RetryState retry={retry} />
            <button type="button" onClick={() => focusMessage(retry.message_id)} className={textLink}>
                {t(retry.status === 'completed' ? 'run.see_reply' : 'run.see_retry')}
            </button>
        </>
    );
}

/** On the reply of a retry: which request it answers, with the way back to the attempt before it. */
function RetryOrigin({ run, messageId }: { run: RunPayload; messageId: number }) {
    const { t, date } = useI18n();
    const { url } = usePage();
    // The old attempt may be in a page that the list did not load: then the conversation opens at it.
    const back = () => {
        if (!focusMessage(messageId)) {
            router.visit(withQuery(url, { message: String(messageId) }));
        }
    };

    return (
        <button
            type="button"
            onClick={back}
            className="flex min-h-6 items-center text-left text-xs text-muted underline decoration-muted/40 transition-colors duration-200 ease-ui hover:text-ink hover:decoration-ink pointer-coarse:min-h-11"
        >
            {t('run.retry_of', { when: clockOf(date, run.triggered_at, new Date().toISOString()) })}
        </button>
    );
}

/** A `Message` of an `Agent`: the avatar with the ring of its `Run`, the status line and, once it ends, the footer. */
function AgentMessage({
    message,
    author,
    retry,
    runsUrl,
    onRun,
    onMarkUnread,
    onDelete,
    thread = null,
    onOpenThread,
}: Props) {
    const { t, locale } = useI18n();
    const run = message.run;
    const parts = useRunParts(run?.id, message.parts ?? []);
    const approvals = useApprovals(message.id, message.approvals ?? []);
    const http = useHttp<object, { run: RunPayload }>();
    const cli = run?.cli ?? null;
    const { shell, conversation, channel_roots } = usePage<PageProps>().props;
    const agentHref = `/workspaces/${shell.workspace.id}/agents/${author.agent_id}`;
    const block =
        conversation?.channel.is_participant === false ? ('not_participant' as const) : (run?.retry_block ?? null);
    const status = run && statusLine(run, t);
    const active = !!run && (run.status === 'queued' || run.status === 'running');
    const stopped = run?.status === 'stopped';
    const end = run && footer(run, locale, shell.workspace.timezone);
    const seal = run && sessionSeal(run, t);
    const [detailsOpen, setDetailsOpen] = useState(false);

    const stop = () => {
        if (run) {
            void http.delete(`${runsUrl}/${run.id}`).then((response) => response && onRun(response.run));
        }
    };

    return (
        <li
            id={`message-${message.id}`}
            className="group relative flex scroll-mt-10 gap-3 rounded-lg px-2 py-1.5 transition-colors duration-150 ease-ui data-[focused=fading]:duration-500 lg:pointer-fine:not-data-[focused=true]:hover:bg-panel data-[focused=true]:bg-accent/15 data-[focused=true]:ring-2 data-[focused=true]:ring-accent/50"
        >
            <span className={author.archived ? 'shrink-0 grayscale opacity-60' : 'shrink-0'}>
                <AgentAvatar kit={author.kit} size={32} ring={run ? ringOf(run) : 'idle'} agentId={author.agent_id} />
            </span>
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
                {run?.retry_of_message_id && <RetryOrigin run={run} messageId={run.retry_of_message_id} />}
                {parts.length > 0
                    ? groupParts(parts).map((segment) => {
                          const indexes = segment.type === 'text' ? [segment.index] : segment.indexes;

                          return (
                              <Fragment key={indexes[0]}>
                                  {segment.type === 'text' ? (
                                      <PartView part={parts[segment.index]} ended={!active} stopped={stopped} />
                                  ) : (
                                      <WorkGroup
                                          parts={parts}
                                          indexes={segment.indexes}
                                          active={active}
                                          stopped={stopped}
                                          approvals={approvals}
                                      />
                                  )}
                                  {approvals
                                      .filter((approval) => indexes.includes(approval.part_index ?? -1))
                                      .map((approval) => (
                                          <ApprovalCard key={approval.id} approval={approval} />
                                      ))}
                              </Fragment>
                          );
                      })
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
                        <p className="text-sm text-muted">{t('run.stopped_after_reject', { name: author.name })}</p>
                    )}
                {(status || active) && (
                    <div className="flex items-center justify-between gap-2">
                        <p role="status" className="text-sm text-muted">
                            {status}
                            {run && offersFolder(run, channel_roots) && (
                                <>
                                    {' · '}
                                    <button
                                        type="button"
                                        popoverTarget="channel-roots"
                                        className="text-ink underline underline-offset-2 transition-colors duration-200 ease-ui hover:text-accent"
                                    >
                                        {t('channel_roots.give_folder')}
                                    </button>
                                </>
                            )}
                        </p>
                        {active && (
                            <button
                                type="button"
                                onClick={stop}
                                disabled={http.processing || run?.stopping}
                                aria-label={t('run.stop_named', { name: author.name })}
                                className="-mr-2 min-h-11 rounded-lg px-2 text-sm text-muted transition-colors duration-200 ease-ui hover:text-ink disabled:cursor-progress disabled:opacity-60"
                            >
                                {t('run.stop')}
                            </button>
                        )}
                    </div>
                )}
                {end &&
                    (run?.status === 'failed' ? (
                        <p className="text-sm text-danger">
                            {end}
                            {/model/i.test(run.error ?? '') && shell.member.role !== 'member' && (
                                <>
                                    {' '}
                                    <Link href={agentHref} className="underline">
                                        {t('run.edit_agent')}
                                    </Link>
                                </>
                            )}
                        </p>
                    ) : run?.cause === 'budget' ? (
                        <p
                            className="mt-1 rounded-lg border border-danger/30 bg-[color-mix(in_oklab,var(--color-danger)_10%,var(--color-panel))] px-3 py-2 text-sm font-medium text-danger tabular-nums"
                            title={tokensDetail(run, locale)}
                        >
                            {end}
                        </p>
                    ) : run?.status === 'completed' ? (
                        <button
                            type="button"
                            onClick={() => setDetailsOpen(true)}
                            title={tokensDetail(run, locale)}
                            aria-label={`${end} · ${t('run.details_title')}`}
                            className="flex min-h-6 items-center text-xs text-muted underline decoration-muted/40 transition-colors duration-200 ease-ui hover:text-ink hover:decoration-ink pointer-coarse:min-h-11"
                        >
                            {end}
                        </button>
                    ) : (
                        <p className="text-xs text-muted" title={run ? tokensDetail(run, locale) : undefined}>
                            {end}
                        </p>
                    ))}
                {run && end && run.status !== 'completed' && (
                    <div className="mb-1 flex flex-wrap items-center gap-x-3 gap-y-1">
                        <button
                            type="button"
                            onClick={() => setDetailsOpen(true)}
                            className="min-h-11 text-sm text-accent underline decoration-accent/40 transition-colors duration-200 ease-ui hover:decoration-accent"
                        >
                            {t('run.details')}
                        </button>
                        {run.cause === 'budget' && (!retry || RETRYABLE.includes(retry.status)) && (
                            <BudgetAdvice
                                agentHref={agentHref}
                                className="flex min-h-11 items-center rounded-lg border border-accent/40 px-3 text-sm font-medium text-accent transition-colors duration-200 ease-ui hover:bg-canvas"
                            />
                        )}
                        {retry ? (
                            <RetryLine retry={retry} />
                        ) : block ? (
                            <p className="text-sm text-muted">{t(`run.retry_block.${block}`)}</p>
                        ) : (
                            <RunRetryButton
                                url={`${runsUrl}/${run.id}/retries`}
                                agentHref={agentHref}
                                className={
                                    run.cause === 'budget'
                                        ? 'flex min-h-11 items-center text-sm text-accent underline decoration-accent/40 transition-colors duration-200 ease-ui hover:decoration-accent disabled:cursor-progress disabled:opacity-60'
                                        : 'flex min-h-11 items-center rounded-lg border border-accent/40 px-3 text-sm font-medium text-accent transition-colors duration-200 ease-ui hover:bg-canvas disabled:cursor-progress disabled:opacity-60'
                                }
                            />
                        )}
                    </div>
                )}
                {run && detailsOpen && (
                    <RunDetailsDrawer
                        url={`/workspaces/${shell.workspace.id}/channels/${run.channel_id}/runs/${run.id}`}
                        timeZone={shell.workspace.timezone}
                        agentHref={agentHref}
                        onClose={() => setDetailsOpen(false)}
                    />
                )}
                {run?.warnings.map((server) => (
                    <p key={server} className="text-xs text-(--warn-fg)">
                        {t('run.mcp_warning', { server })}
                    </p>
                ))}
                {run?.blocked_mentions.map((mention) => (
                    <p key={mention.agent_id} className="text-xs text-muted">
                        {t('run.blocked_mention', { name: mention.name })}
                    </p>
                ))}
                {thread && onOpenThread && <ThreadLink messageId={message.id} thread={thread} onOpen={onOpenThread} />}
                {/* Below the content, so a long reply keeps the full width on a phone. */}
                <div className={`-ml-2 flex flex-wrap ${hoverBar}`}>
                    {!thread && onOpenThread && <ThreadReply messageId={message.id} onOpen={onOpenThread} />}
                    <button
                        type="button"
                        onClick={() => onMarkUnread(message.id)}
                        aria-label={t('message.mark_unread')}
                        className="min-h-11 rounded-lg px-2 text-xs text-muted transition-colors duration-200 ease-ui hover:text-ink max-lg:hidden pointer-fine:opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
                    >
                        {/* Short on a phone, so Stop and Reply in Thread stay on one line. */}
                        <span className="sm:hidden">{t('message.unread_short')}</span>
                        <span className="max-sm:hidden">{t('message.mark_unread')}</span>
                    </button>
                    {onDelete && (
                        <button type="button" onClick={() => onDelete(message.id)} className={hoverAction}>
                            {t('message.delete')}
                        </button>
                    )}
                </div>
            </div>
        </li>
    );
}

export default memo(AgentMessage);
