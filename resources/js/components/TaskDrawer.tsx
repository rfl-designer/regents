import { Link, router, useForm, usePage } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useEffect, useRef, useState } from 'react';

import { Responsible, StateChip } from '@/components/Board';
import { StyleSelect } from '@/components/BoardForms';
import Composer, { readDraft, writeDraft } from '@/components/Composer';
import { MoreIcon } from '@/components/Icons';
import MessageList from '@/components/MessageList';
import type { MemberMention } from '@/components/MentionAutocomplete';
import NotificationBell from '@/components/NotificationBell';
import PlanBoard from '@/components/PlanBoard';
import PlanCanvas from '@/components/PlanCanvas';
import TaskRunPanel from '@/components/TaskRunPanel';
import { drawerDialogClass, useDrawerMessages } from '@/components/ThreadDrawer';
import { closeOnBackdrop, ownClose } from '@/lib/dialogs';
import { type Key, useI18n } from '@/lib/i18n';
import { planAction, toAnswer, usePlan } from '@/lib/plan';
import { latestRun } from '@/lib/runs';
import type { ChannelAgent } from '@/types/agents';
import {
    type Board,
    type BoardTask,
    type InterviewStyle,
    type OpenTask,
    runsAgent,
    waitsForAPerson,
} from '@/types/board';
import type { Shell } from '@/types/shell';

const quiet =
    'flex min-h-11 shrink-0 items-center rounded-lg px-3 text-sm whitespace-nowrap text-muted transition-[color,background-color,scale] duration-150 ease-ui pointer-fine:hover:bg-ink/5 pointer-fine:hover:text-ink enabled:active:scale-[0.97]';
const primary =
    'min-h-11 min-w-0 flex-1 truncate rounded-lg bg-accent px-4 text-sm font-semibold text-on-accent transition-[scale,opacity] duration-150 ease-ui enabled:active:scale-[0.98] disabled:opacity-50';
const menuItem =
    'flex min-h-11 w-full items-center rounded-lg px-3 text-left text-sm transition-colors duration-200 ease-ui pointer-fine:hover:bg-canvas';
/** The line above the `Composer`: what a person can do now. */
const actionLine = 'rise-in flex shrink-0 items-center gap-2 border-t px-3 py-1.5';
const warnLine = `${actionLine} border-(--warn-border) bg-(--warn-bg)`;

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

/**
 * A `Task`: where it is, what a person can do with it, and its `Thread`. Keyed by the `Task`. The conversation gets the
 * height: two lines above it (title, then status and path) and one line of actions below it.
 */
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
    const agent = runsAgent(column?.kind) ? agents.find((item) => item.id === column?.agent_id) : undefined;
    const latest = latestRun(messages);
    const live = latest?.run?.status === 'queued' || latest?.run?.status === 'running';
    // A blocked `Task` has its reason above the `Composer`, so it opens on the conversation.
    const [tab, setTab] = useState<Tab>(
        column?.kind === 'interactive_plan' ? 'plan' : live && task.state !== 'blocked' ? 'run' : 'conversation',
    );
    const [seen, setSeen] = useState(messages.length);
    const [sheet, setSheet] = useState<Sheet | null>(null);
    const planUrl = `${url}/tasks/${task.id}/plan`;
    const {
        plan,
        setPlan,
        reload,
        failed: planFailed,
    } = usePlan(planUrl, column?.kind === 'interactive_plan' || task.path.some(isPlanColumn(board)));
    const [style, setStyle] = useState<InterviewStyle>('alinhar');
    const [styleError, setStyleError] = useState<string | null>(null);
    const moving = useRef(false);

    function closeSheet() {
        setSheet(null);
        setStyle('alinhar');
        setStyleError(null);
    }

    // The tabs exist only on a phone, where the drawer fills the screen; a wider drawer keeps the conversation.
    const runTab = tab === 'run' && latest?.run && latest.author.type === 'agent';
    const planTab = tab === 'plan' && plan !== null;
    const [layer, setLayer] = useState(false);
    // A wide screen opens the Quadro once when it asks something of the Member; a phone opens on its tab.
    const offered = useRef(false);
    useEffect(() => {
        if (offered.current || !plan?.editable || (toAnswer(plan).length === 0 && plan.state !== 'closing')) {
            return;
        }
        offered.current = true;
        if (window.matchMedia('(min-width: 431px)').matches) {
            setLayer(true);
        }
    }, [plan]);
    const noAgent = column?.kind === 'interactive_plan' && !column.agent_id;
    const stale = planFailed && plan && (
        <div role="alert" className={`${warnLine} flex-wrap`}>
            <p className="min-w-0 flex-1 basis-48 py-1 text-sm">{t('plan.stale')}</p>
            <button type="button" onClick={() => void reload()} className={quiet}>
                {t('common.try_again')}
            </button>
        </div>
    );
    const hasRun = Boolean(latest?.run && latest.author.type === 'agent');
    const tabs: Tab[] = [...(plan ? (['plan', 'conversation'] as const) : []), ...(hasRun ? (['run'] as const) : [])];
    if (tabs.length > 0 && !tabs.includes('conversation')) {
        tabs.push('conversation');
    }
    const show = (next: Tab) => {
        setSeen(messages.length);
        setTab(next);
    };
    const unread = runTab || planTab ? messages.length - seen : 0;
    const reviewing = column?.kind === 'review' && !task.paused;
    const pausable = task.paused || runsAgent(column?.kind);
    const rerun = runsAgent(column?.kind) && !task.paused && waitsForAPerson(task.state);
    const reason = REASONS[task.state];

    const composer = (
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
    );

    return (
        <dialog
            ref={dialog}
            aria-labelledby="task-title"
            onClose={ownClose(onClose)}
            {...closeOnBackdrop}
            tabIndex={-1}
            className={drawerDialogClass}
        >
            <header className="flex shrink-0 flex-wrap items-center gap-y-0.5 border-b border-line py-1.5 pr-2 pl-4">
                <h2
                    id="task-title"
                    title={task.title}
                    className="min-w-0 flex-1 truncate font-display text-base leading-11 font-semibold min-[800px]:[@media(max-height:500px)]:order-first min-[800px]:[@media(max-height:500px)]:max-w-[30%] min-[800px]:[@media(max-height:500px)]:flex-none"
                >
                    {task.title}
                </h2>
                {plan?.wiki_page && (
                    <Link
                        href={`/workspaces/${shell.workspace.id}/wiki/${plan.wiki_page.id}`}
                        title={plan.wiki_page.title}
                        className={quiet}
                    >
                        {t('plan.decisions')}
                    </Link>
                )}
                {plan && (
                    <button type="button" onClick={() => setLayer(true)} className={`${quiet} max-[430px]:hidden`}>
                        {t('plan.open')}
                    </button>
                )}
                {!plan && planFailed && (
                    <button type="button" onClick={() => void reload()} className={quiet}>
                        {t('plan.load_failed')}
                    </button>
                )}
                <NotificationBell url={threadUrl} initial={open.notification_level} />
                <TaskMenu
                    task={task}
                    board={board}
                    url={url}
                    pausable={pausable}
                    styleChangeable={plan?.here === true && plan.state === 'open'}
                    onSheet={(next) => {
                        if (next === 'style' && plan) {
                            setStyle(plan.style);
                        }
                        setSheet(next);
                    }}
                />
                <button type="button" onClick={() => dialog.current?.close()} className={quiet}>
                    {t('common.close')}
                </button>
                <div className="order-last flex min-w-0 basis-full items-center gap-2 min-[800px]:[@media(max-height:500px)]:order-first min-[800px]:[@media(max-height:500px)]:basis-0 min-[800px]:[@media(max-height:500px)]:flex-1">
                    <span role="status" className="shrink-0 empty:hidden">
                        <StateChip state={task.state} />
                    </span>
                    <StepRail task={task} board={board} agents={agents} />
                </div>
            </header>
            {tabs.length > 0 && (
                <div
                    role="tablist"
                    onKeyDown={(event) => {
                        const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
                        if (!step) {
                            return;
                        }
                        event.preventDefault();
                        const next = tabs[(tabs.indexOf(tab) + step + tabs.length) % tabs.length];
                        show(next);
                        document.getElementById(`task-tab-${next}`)?.focus();
                    }}
                    className="flex shrink-0 border-b border-line min-[431px]:hidden"
                >
                    {tabs.map((name) => (
                        <button
                            key={name}
                            id={`task-tab-${name}`}
                            type="button"
                            role="tab"
                            aria-selected={tab === name}
                            aria-controls={`task-panel-${name}`}
                            tabIndex={tab === name ? 0 : -1}
                            onClick={() => show(name)}
                            className={`flex min-h-11 flex-1 items-center justify-center gap-2 border-b-2 text-sm font-medium transition-colors duration-200 ease-ui ${tab === name ? 'border-accent text-ink' : 'border-transparent text-muted'}`}
                        >
                            {t(TAB_LABELS[name])}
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
                <div
                    id="task-panel-run"
                    aria-labelledby="task-tab-run"
                    role="tabpanel"
                    className="flex min-h-0 flex-1 flex-col min-[431px]:hidden"
                >
                    <TaskRunPanel
                        message={{ ...latest, run: latest.run }}
                        author={latest.author}
                        runsUrl={`${threadUrl}/runs`}
                        onRun={updateRun}
                        onConversation={() => show('conversation')}
                    />
                </div>
            )}
            {planTab && plan && (
                <div
                    id="task-panel-plan"
                    aria-labelledby="task-tab-plan"
                    role="tabpanel"
                    className="flex min-h-0 flex-1 flex-col min-[431px]:hidden"
                >
                    {stale}
                    <PlanBoard plan={plan} planUrl={planUrl} onPlan={setPlan} noAgent={noAgent} />
                </div>
            )}
            {layer && plan && (
                <PlanLayer title={task.title} onClose={() => setLayer(false)}>
                    {(view, crowded) => (
                        <>
                            {stale}
                            {view === 'list' ? (
                                <div className="mx-auto flex min-h-0 w-full max-w-3xl flex-1 flex-col">
                                    <PlanBoard plan={plan} planUrl={planUrl} onPlan={setPlan} noAgent={noAgent} />
                                </div>
                            ) : (
                                <PlanCanvas
                                    plan={plan}
                                    planUrl={planUrl}
                                    onPlan={setPlan}
                                    noAgent={noAgent}
                                    onCrowded={crowded}
                                />
                            )}
                        </>
                    )}
                </PlanLayer>
            )}
            <div
                id="task-panel-conversation"
                role={tabs.length > 0 ? 'tabpanel' : undefined}
                aria-labelledby={tabs.length > 0 ? 'task-tab-conversation' : undefined}
                className={runTab || planTab ? 'contents max-[430px]:hidden' : 'contents'}
            >
                {/* First in the DOM so Tab reaches the decision before every message; shown below the conversation. */}
                <div className="order-last flex shrink-0 flex-col">
                    {refusal && reviewing && (
                        <p role="alert" className={`${actionLine} border-line text-sm text-danger`}>
                            {refusal}
                        </p>
                    )}
                    {!reviewing && (refusal || reason || rerun) && (
                        <div
                            key={task.state}
                            className={`flex-wrap ${waitsForAPerson(task.state) ? warnLine : `${actionLine} border-line`}`}
                        >
                            {refusal ? (
                                <p role="alert" className="min-w-0 flex-1 basis-48 py-1 text-sm text-danger">
                                    {refusal}
                                </p>
                            ) : (
                                reason && <p className="min-w-0 flex-1 basis-48 py-1 text-sm text-muted">{t(reason)}</p>
                            )}
                            <div className="ml-auto flex items-center gap-2">
                                {MOVE_REASONS.includes(task.state) && (
                                    <button type="button" onClick={() => setSheet('move')} className={quiet}>
                                        {t('task.move_open')}
                                    </button>
                                )}
                                {rerun && (
                                    <button
                                        type="button"
                                        onClick={() =>
                                            router.delete(`${url}/tasks/${task.id}/pause`, { preserveScroll: true })
                                        }
                                        className={`border border-line bg-panel ${quiet} font-semibold text-ink`}
                                    >
                                        {t('task.rerun')}
                                    </button>
                                )}
                            </div>
                        </div>
                    )}
                    {reviewing ? (
                        <ReviewActions
                            key={task.column_id}
                            task={task}
                            board={board}
                            url={url}
                            composer={composer}
                            onMove={() => setSheet('move')}
                        />
                    ) : (
                        composer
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
            </div>
            {sheet && (
                <TaskSheet title={t(SHEET_TITLES[sheet])} onClose={closeSheet}>
                    {sheet === 'style' && plan ? (
                        <form
                            className="mx-1 mb-1 flex flex-col gap-3"
                            onSubmit={(event) => {
                                event.preventDefault();
                                void planAction(planUrl, 'PUT', { style }).then((outcome) => {
                                    if ('plan' in outcome) {
                                        setPlan(outcome.plan);
                                        closeSheet();
                                    } else {
                                        setStyleError(outcome.error);
                                    }
                                });
                            }}
                        >
                            <StyleSelect value={style} onChange={setStyle} />
                            <p className="text-xs text-muted">{t('task.change_style_hint')}</p>
                            {styleError && (
                                <p role="alert" className="text-sm text-danger">
                                    {styleError}
                                </p>
                            )}
                            <button
                                type="submit"
                                disabled={style === plan.style}
                                className="min-h-11 rounded-lg bg-accent px-4 text-sm font-semibold text-on-accent disabled:opacity-50"
                            >
                                {t('common.save')}
                            </button>
                        </form>
                    ) : sheet === 'move' ? (
                        <StepList
                            task={task}
                            board={board}
                            agents={agents}
                            style={style}
                            onStyle={setStyle}
                            onPick={(id) => {
                                if (moving.current) {
                                    return;
                                }
                                moving.current = true;
                                const toPlan =
                                    board.columns.find((item) => item.id === id)?.kind === 'interactive_plan';
                                router.post(
                                    `${url}/tasks/${task.id}/moves`,
                                    toPlan ? { column_id: id, style } : { column_id: id },
                                    {
                                        preserveScroll: true,
                                        onFinish: () => {
                                            moving.current = false;
                                            closeSheet();
                                        },
                                    },
                                );
                            }}
                        />
                    ) : (
                        <p className="mx-1 mb-2 text-sm leading-relaxed whitespace-pre-wrap break-words">
                            {task.description}
                        </p>
                    )}
                </TaskSheet>
            )}
        </dialog>
    );
}

type Sheet = 'move' | 'description' | 'style';

type Tab = 'plan' | 'run' | 'conversation';

const TAB_LABELS: Record<Tab, Key> = {
    plan: 'plan.tab',
    run: 'task.tab_run',
    conversation: 'task.tab_conversation',
};

const SHEET_TITLES: Record<Sheet, Key> = {
    move: 'task.move_to',
    description: 'task.description',
    style: 'task.change_style',
};

const isPlanColumn = (board: Board) => (id: number) =>
    board.columns.find((item) => item.id === id)?.kind === 'interactive_plan';

/** The reasons that ask a person to move the `Task`. */
const MOVE_REASONS: BoardTask['state'][] = ['no_signal', 'no_destination', 'held', 'limit'];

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

/** The path of the `Task` on one line that scrolls, opened on the current step. Only that step shows its name. */
function StepRail({ task, board, agents }: { task: BoardTask; board: Board; agents: ChannelAgent[] }) {
    const { t } = useI18n();
    const rail = useRef<HTMLOListElement>(null);
    const index = board.columns.findIndex((item) => item.id === task.column_id);
    const opened = useRef(false);

    // The rail has no box until the drawer's `showModal()`, which runs after this effect: measure a frame later.
    useEffect(() => {
        const frame = requestAnimationFrame(() => {
            const current = rail.current?.querySelector('[aria-current="step"]');
            if (!rail.current || !current) {
                return;
            }
            const box = rail.current.getBoundingClientRect();
            const step = current.getBoundingClientRect();
            // A current step as wide as the rail starts at its left edge, so the name reads from its start.
            const shift =
                step.width >= box.width - 32
                    ? step.left - box.left - 8
                    : step.left + step.width / 2 - (box.left + box.width / 2);
            // Opening lands on the step; a move (an approval) glides to it, so the eye follows the Task.
            const glide = opened.current && !window.matchMedia('(prefers-reduced-motion: reduce)').matches;
            rail.current.scrollTo({ left: rail.current.scrollLeft + shift, behavior: glide ? 'smooth' : 'instant' });
            opened.current = true;
        });
        return () => cancelAnimationFrame(frame);
    }, [task.column_id]);

    return (
        <ol
            ref={rail}
            aria-label={t('task.path_at', { current: index + 1, total: board.columns.length })}
            className="step-rail -mr-2 flex min-w-0 flex-1 snap-x snap-proximity items-center gap-1.5 overflow-x-auto py-1 pl-2"
        >
            {board.columns.map((item) => {
                const current = item.id === task.column_id;
                return (
                    <li
                        key={item.id}
                        aria-current={current ? 'step' : undefined}
                        aria-label={current ? undefined : item.name}
                        title={item.name}
                        className={`flex min-h-7 shrink-0 snap-center items-center gap-1 rounded-full border px-1 text-xs transition-colors duration-200 ease-ui ${current ? 'max-w-[calc(100%-12px)] border-accent bg-accent/10 pr-2.5 font-semibold text-ink' : task.path.includes(item.id) ? 'border-line text-ink' : 'border-line text-muted'}`}
                    >
                        <Responsible column={item} agents={agents} size={20} />
                        {current && (
                            <span className="flex min-w-0 items-baseline gap-1">
                                <span className="truncate">{item.name}</span>
                                <small className="shrink-0 font-mono text-xs font-normal text-muted">
                                    {index + 1}/{board.columns.length}
                                </small>
                            </span>
                        )}
                    </li>
                );
            })}
        </ol>
    );
}

/** The "⋯" of the `Task`: what it is, and the actions a person takes less often. */
function TaskMenu({
    task,
    board,
    url,
    pausable,
    styleChangeable,
    onSheet,
}: {
    task: BoardTask;
    board: Board;
    url: string;
    pausable: boolean;
    styleChangeable: boolean;
    onSheet: (sheet: Sheet) => void;
}) {
    const { t } = useI18n();
    const id = `task-menu-${task.id}`;
    const run = (action: () => void) => {
        document.getElementById(id)?.hidePopover();
        action();
    };

    return (
        <>
            <button
                type="button"
                popoverTarget={id}
                aria-label={t('task.more')}
                style={{ anchorName: `--${id}` }}
                className="flex size-11 shrink-0 items-center justify-center rounded-lg text-muted transition-colors duration-200 ease-ui pointer-fine:hover:bg-canvas pointer-fine:hover:text-ink"
            >
                <MoreIcon />
            </button>
            <div
                id={id}
                popover="auto"
                style={{ positionAnchor: `--${id}`, positionArea: 'bottom span-left' }}
                className="inset-auto m-0 w-60 rounded-xl border border-line bg-panel p-1 text-ink shadow-lg"
            >
                {/* The header cuts the title; touch has no `title` tooltip, so the full title lives here. */}
                <p className="px-3 pt-2 text-sm font-medium break-words">{task.title}</p>
                <p className="px-3 pt-0.5 pb-1 font-mono text-xs text-muted">
                    Task {task.id}
                    {task.handoffs > 0 &&
                        ` · ${t('task.handoffs', { count: task.handoffs, limit: board.handoff_limit })}`}
                </p>
                <button type="button" onClick={() => run(() => onSheet('move'))} className={menuItem}>
                    {t('task.move_open')}
                </button>
                {task.description !== '' && (
                    <button type="button" onClick={() => run(() => onSheet('description'))} className={menuItem}>
                        {t('task.description')}
                    </button>
                )}
                {styleChangeable && (
                    <button type="button" onClick={() => run(() => onSheet('style'))} className={menuItem}>
                        {t('task.change_style')}
                    </button>
                )}
                {pausable && (
                    <button
                        type="button"
                        onClick={() =>
                            run(() =>
                                router.visit(`${url}/tasks/${task.id}/pause`, {
                                    method: task.paused ? 'delete' : 'post',
                                    preserveScroll: true,
                                }),
                            )
                        }
                        className={menuItem}
                    >
                        {task.paused ? t('task.resume') : t('task.pause')}
                    </button>
                )}
            </div>
        </>
    );
}

/** A sheet over the bottom of the drawer: a nested `<dialog>`, so `Esc` and a click outside close only the sheet. */
/** The `Quadro` over the whole screen on a desktop. It closes only itself, never the drawer under it. */
type PlanView = 'graph' | 'list';
const PLAN_VIEW_KEY = 'regents.plan.view';

function PlanLayer({
    title,
    onClose,
    children,
}: {
    title: string;
    onClose: () => void;
    children: (view: PlanView, crowded: (() => void) | undefined) => ReactNode;
}) {
    const { t } = useI18n();
    const dialog = useRef<HTMLDialogElement>(null);
    // With no saved choice, a short screen (a phone on its side) opens the list: the graph has no room there.
    const [view, setView] = useState<PlanView>(() => {
        const saved = localStorage.getItem(PLAN_VIEW_KEY);
        if (saved === 'list' || saved === 'graph') {
            return saved;
        }
        return window.matchMedia('(max-height: 500px)').matches ? 'list' : 'graph';
    });
    const saved = localStorage.getItem(PLAN_VIEW_KEY) !== null;
    const choose = (next: PlanView) => {
        setView(next);
        localStorage.setItem(PLAN_VIEW_KEY, next);
    };
    // With no saved choice, a graph that does not read at this width opens as the list (a tablet, a big Quadro).
    const crowded = saved ? undefined : () => setView('list');
    // The canvas measures its box when it mounts: mount it only after `showModal()` gives the dialog a box.
    const [shown, setShown] = useState(false);
    useEffect(() => {
        dialog.current?.showModal();
        setShown(true);
    }, []);

    return (
        <dialog
            ref={dialog}
            aria-label={`${t('plan.tab')}: ${title}`}
            onClose={ownClose(onClose)}
            className="fixed inset-0 m-0 h-dvh max-h-none w-screen max-w-none flex-col bg-panel text-ink backdrop:bg-black/45 open:flex"
        >
            <div className="flex shrink-0 items-center border-b border-line py-1.5 pr-2 pl-4">
                <h3 className="min-w-0 flex-1 truncate font-display text-base font-semibold">
                    {t('plan.tab')} · {title}
                </h3>
                <div role="group" aria-label={t('plan.tab')} className="mr-2 flex rounded-lg bg-ink/5 p-0.5">
                    {(['graph', 'list'] as const).map((name) => (
                        <button
                            key={name}
                            type="button"
                            aria-pressed={view === name}
                            onClick={() => choose(name)}
                            className={`min-h-11 rounded-md px-3 text-sm font-medium transition-colors duration-150 ease-ui ${view === name ? 'bg-panel text-ink shadow-sm' : 'text-muted pointer-fine:hover:text-ink'}`}
                        >
                            {t(name === 'graph' ? 'plan.view_graph' : 'plan.view_list')}
                        </button>
                    ))}
                </div>
                <button type="button" onClick={() => dialog.current?.close()} className={quiet}>
                    {t('common.close')}
                </button>
            </div>
            <div className="flex min-h-0 w-full flex-1 flex-col">{shown && children(view, crowded)}</div>
        </dialog>
    );
}

function TaskSheet({ title, onClose, children }: { title: string; onClose: () => void; children: ReactNode }) {
    const { t } = useI18n();
    const dialog = useRef<HTMLDialogElement>(null);
    useEffect(() => dialog.current?.showModal(), []);

    return (
        <dialog
            ref={dialog}
            aria-label={title}
            onClose={ownClose(onClose)}
            {...closeOnBackdrop}
            className="sheet m-0 mt-auto w-full max-w-full rounded-t-2xl border-t border-line bg-panel px-3 pt-2 pb-[calc(12px+env(safe-area-inset-bottom))] text-ink shadow-lg backdrop:bg-black/45 min-[431px]:ml-auto min-[431px]:w-[min(32rem,100vw)]"
        >
            <div className="mb-1 flex items-center">
                <h3 className="mx-1 min-w-0 flex-1 font-display text-[15px] font-semibold">{title}</h3>
                <button type="button" onClick={() => dialog.current?.close()} className={quiet}>
                    {t('common.close')}
                </button>
            </div>
            {children}
        </dialog>
    );
}

/** The steps of the `Board` to move the `Task` to: the current one is marked, the ones it came through are checked. */
function StepList({
    task,
    board,
    agents,
    style,
    onStyle,
    onPick,
}: {
    task: BoardTask;
    board: Board;
    agents: ChannelAgent[];
    style: InterviewStyle;
    onStyle: (style: InterviewStyle) => void;
    onPick: (columnId: number) => void;
}) {
    const planHere = board.columns.some((item) => item.kind === 'interactive_plan' && item.id !== task.column_id);
    const { t } = useI18n();
    const list = useRef<HTMLOListElement>(null);
    const [picked, setPicked] = useState<number | null>(null);
    // The sheet opens with `showModal()` after this effect: measure a frame later, as the rail does.
    useEffect(() => {
        const frame = requestAnimationFrame(() => {
            const current = list.current?.querySelector('[aria-current="step"]');
            if (!list.current || !current) {
                return;
            }
            const box = list.current.getBoundingClientRect();
            const step = current.getBoundingClientRect();
            list.current.scrollTop += step.top + step.height / 2 - (box.top + box.height / 2);
        });
        return () => cancelAnimationFrame(frame);
    }, []);

    return (
        <>
            <p className="mx-1 mb-1.5 text-xs text-muted">{t('task.move_hint')}</p>
            {planHere && (
                <div className="mx-1 mb-2">
                    <StyleSelect value={style} onChange={onStyle} />
                </div>
            )}
            <ol
                ref={list}
                aria-label={t('task.path')}
                className="max-h-[min(55dvh,420px)] overflow-y-auto rounded-xl border border-line bg-canvas p-1"
            >
                {board.columns.map((item) => {
                    const current = item.id === task.column_id;
                    const came = task.path.includes(item.id);
                    return (
                        <li key={item.id} aria-current={current ? 'step' : undefined}>
                            <button
                                type="button"
                                disabled={current || picked !== null}
                                aria-busy={picked === item.id}
                                onClick={() => {
                                    setPicked(item.id);
                                    onPick(item.id);
                                }}
                                className={`flex min-h-11 w-full items-center gap-2.5 rounded-lg px-2 text-left text-sm transition-[color,background-color,opacity] duration-200 ease-ui pointer-fine:enabled:hover:bg-panel aria-busy:bg-panel aria-busy:opacity-60 ${current ? 'font-semibold text-accent' : came ? 'text-ink' : 'text-muted'}`}
                            >
                                <Responsible column={item} agents={agents} size={20} />
                                <span className="min-w-0 flex-1 truncate">{item.name}</span>
                                <span className="shrink-0 font-mono text-xs text-muted">
                                    {current ? t('task.here') : came ? '✓' : ''}
                                </span>
                            </button>
                        </li>
                    );
                })}
            </ol>
        </>
    );
}

/**
 * Approve or send back, on one line above the `Composer`. With "Devolver…" open, the line picks the step and the
 * `Composer` becomes the field of the reason. Keyed by the `Column`, so a new review step starts closed.
 */
function ReviewActions({
    task,
    board,
    url,
    composer,
    onMove,
}: {
    task: BoardTask;
    board: Board;
    url: string;
    composer: ReactNode;
    onMove: () => void;
}) {
    const { t } = useI18n();
    // After a rejection of an `Agent`, sending it back is the likely act, and approving is the exception.
    const rejected = task.state === 'rejected';
    const draftKey = `regents:draft:task:${task.id}:reason`;
    // A close of the drawer (backdrop, Esc, Fechar) keeps the reason for the next "Devolver…"; Cancelar drops it.
    const [rejecting, setRejecting] = useState(false);
    const reopen = useRef<HTMLButtonElement>(null);
    const closing = useRef(false);
    // The text stays in the form: a later "Devolver…" shows it again.
    const stopRejecting = () => {
        closing.current = true;
        setRejecting(false);
    };
    useEffect(() => {
        if (!rejecting && closing.current) {
            closing.current = false;
            reopen.current?.focus();
        }
    }, [rejecting]);
    // A second click must not approve the next review `Column` without the person seeing it.
    const approval = useForm({ decision: 'approve' });
    const form = useForm({
        decision: 'reject',
        column_id: task.path[0] ?? null,
        instruction: readDraft(draftKey),
    });
    const column = board.columns.find((item) => item.id === task.column_id);
    const next = board.columns.find((item) => item.id === column?.next_column_id);
    const back = task.path.flatMap((id) => board.columns.filter((item) => item.id === id));
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${url}/tasks/${task.id}/reviews`, {
            preserveScroll: true,
            onSuccess: () => writeDraft(draftKey, ''),
        });
    };
    const approve = () => approval.post(`${url}/tasks/${task.id}/reviews`, { preserveScroll: true });

    if (rejecting) {
        return (
            <form
                onSubmit={submit}
                onKeyDown={(event) => {
                    // Esc closes only this row; without this the drawer closes and the reason is lost.
                    if (event.key === 'Escape') {
                        event.preventDefault();
                        stopRejecting();
                    }
                }}
                className="contents"
            >
                <div className={warnLine}>
                    <label className="flex min-w-0 flex-1 items-center gap-2 text-sm whitespace-nowrap text-(--warn-fg)">
                        <span className="max-[359px]:hidden">{t('task.send_back_to')}</span>
                        <span className="min-[360px]:hidden">{t('task.send_back_to_short')}</span>
                        <select
                            value={form.data.column_id ?? ''}
                            onChange={(event) => form.setData('column_id', Number(event.target.value))}
                            className="select-chevron min-h-11 w-0 min-w-0 flex-1 rounded-lg border border-line pl-3 text-sm text-ink"
                        >
                            {back.map((item) => (
                                <option key={item.id} value={item.id}>
                                    {item.name}
                                    {runsAgent(item.kind) ? ` ${t('task.agent_suffix')}` : ''}
                                </option>
                            ))}
                        </select>
                    </label>
                    <button
                        type="button"
                        onClick={() => {
                            form.setData('instruction', '');
                            writeDraft(draftKey, '');
                            stopRejecting();
                        }}
                        className={quiet}
                    >
                        {t('common.cancel')}
                    </button>
                </div>
                <div className="rise-in shrink-0 border-t border-line px-3 pt-2 pb-[calc(8px+env(safe-area-inset-bottom))]">
                    <div className="flex items-end gap-2">
                        <textarea
                            autoFocus
                            required
                            rows={2}
                            maxLength={8000}
                            aria-label={t('task.needs')}
                            placeholder={t('task.needs')}
                            value={form.data.instruction}
                            onChange={(event) => {
                                form.setData('instruction', event.target.value);
                                writeDraft(draftKey, event.target.value);
                            }}
                            className="field-sizing-content max-h-[30dvh] min-h-11 min-w-0 flex-1 resize-none rounded-lg [@media(min-height:560px)]:min-h-19 border border-(--warn-border) bg-canvas px-3 py-2 text-base text-ink"
                        />
                        <button
                            type="submit"
                            disabled={form.processing}
                            className="min-h-11 shrink-0 rounded-lg bg-(--warn-fg) px-4 text-sm font-semibold text-canvas disabled:opacity-50"
                        >
                            {t('task.send_back')}
                        </button>
                    </div>
                    {form.errors.instruction ? (
                        <p role="alert" className="pt-1.5 text-xs text-danger">
                            {form.errors.instruction}
                        </p>
                    ) : (
                        <p className="pt-1.5 text-xs text-muted">{t('task.send_back_hint')}</p>
                    )}
                </div>
            </form>
        );
    }

    const openBack = back.length > 0 && (
        <button
            ref={reopen}
            type="button"
            aria-expanded="false"
            onClick={() => setRejecting(true)}
            className={rejected ? primary : quiet}
        >
            {t('task.send_back_open')}
        </button>
    );
    const approveLabel = next && `${t('approval.approve')} → ${next.name}`;

    return (
        <>
            <div className={warnLine}>
                {!next ? (
                    <>
                        <p className="min-w-0 flex-1 py-1 text-sm text-muted">{t('task.no_destination')}</p>
                        <button type="button" onClick={onMove} className={quiet}>
                            {t('task.move_open')}
                        </button>
                        {openBack}
                    </>
                ) : rejected ? (
                    <>
                        {openBack}
                        <button
                            type="button"
                            disabled={approval.processing}
                            onClick={approve}
                            title={`${t('task.approve_anyway')} → ${next.name}`}
                            className={`${quiet} disabled:opacity-50`}
                        >
                            {t('task.approve_anyway')}
                        </button>
                    </>
                ) : (
                    <>
                        <button
                            type="button"
                            disabled={approval.processing}
                            onClick={approve}
                            title={approveLabel || undefined}
                            className={primary}
                        >
                            {approveLabel}
                        </button>
                        {openBack}
                    </>
                )}
            </div>
            {composer}
        </>
    );
}
