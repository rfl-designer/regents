import { Head, Link, router, usePage } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import AgentAvatar from '@/components/AgentAvatar';
import BudgetBar from '@/components/BudgetBar';
import MessageBody from '@/components/MessageBody';
import RoutineDrawer from '@/components/RoutineDrawer';
import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import ShellLayout from '@/layouts/ShellLayout';
import { useI18n } from '@/lib/i18n';
import { PauseBadge } from '@/pages/routines/Index';
import { knownZone, relativeIn, STATUS_CLASS, STATUS_LABEL, whenIn } from '@/lib/routines';
import type { BudgetUsage } from '@/types/budgets';
import type { RunPayload } from '@/types/runs';
import type {
    Paginated,
    RoutineAgentOption,
    RoutineDestinationOption,
    RoutineDetail,
    RoutineFiring,
} from '@/types/routines';
import type { Shell } from '@/types/shell';

type Props = {
    timezone: string;
    routine: RoutineDetail;
    firings: Paginated<RoutineFiring>;
    can_edit: boolean;
    can_run_now: boolean;
    /** Why "Run now" is off, for whoever can edit. */
    run_now_reason: string | null;
    /** The `Budget`s that decide whether a `Firing` runs or is dropped. */
    budget: BudgetUsage | null;
    grant_budget: BudgetUsage | null;
    agents: RoutineAgentOption[];
    destinations: RoutineDestinationOption[];
};

const button =
    'flex min-h-11 shrink-0 items-center rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas disabled:opacity-60';
const primary =
    'flex min-h-11 shrink-0 items-center rounded-lg bg-accent px-4 text-sm font-medium text-on-accent press hover:opacity-90 disabled:opacity-60';

export default function Show({
    timezone,
    routine,
    firings,
    agents,
    destinations,
    can_edit,
    can_run_now,
    run_now_reason,
    budget,
    grant_budget,
}: Props) {
    const { t, locale, date } = useI18n();
    const { shell, errors } = usePage<{
        shell: Shell;
        errors: Record<string, string>;
    }>().props;
    const base = `/workspaces/${shell.workspace.id}/routines`;
    const url = `${base}/${routine.id}`;
    const [editing, setEditing] = useState(false);
    const [copying, setCopying] = useState(false);
    // The form must hold the current target, even when the lists no longer offer it.
    const editAgents = agents.some((agent) => agent.id === routine.target.id) ? agents : [...agents, routine.target];
    const editDestinations = destinations.some((destination) => destination.id === routine.destination.id)
        ? destinations
        : [...destinations, { ...routine.destination, agent_ids: [routine.agent.id] }];
    const [busy, setBusy] = useState(false);
    const [instructionOpen, setInstructionOpen] = useState(false);
    const longInstruction = routine.instruction.length > 400 || routine.instruction.split('\n').length > 8;
    // A `Firing` moves Pending → Running → Stopped on this screen, without a reload.
    useStreamEvent<RunPayload>('run.updated', (run) => {
        if (run.agent_id === routine.agent.id) {
            router.reload({ only: ['routine', 'firings', 'can_run_now', 'run_now_reason', 'budget', 'grant_budget'] });
        }
    });
    // Automatic pauses ("The Agent left the channel.") need their cause fixed before "Retomar" works.
    const autoPaused =
        routine.paused && !!routine.pause_reason && !routine.pause_reason.startsWith(t('routines.paused'));
    const act = {
        preserveScroll: true,
        onStart: () => setBusy(true),
        onFinish: () => setBusy(false),
    };
    const zone = knownZone(timezone);
    const firedAt: Intl.DateTimeFormatOptions = {
        day: '2-digit',
        month: '2-digit',
        hour: '2-digit',
        minute: '2-digit',
        timeZone: zone,
    };
    const destroy = () => {
        if (window.confirm(t('routines.delete_confirm', { name: routine.name }))) {
            router.delete(url, act);
        }
    };

    return (
        <>
            <Head title={routine.name} />
            <header className="flex min-h-14 items-center border-b border-line px-2 min-[821px]:px-4">
                <Link
                    href={base}
                    className="flex min-h-11 min-w-0 items-center gap-1 rounded-lg px-2 text-sm text-muted hover:text-ink"
                >
                    <span aria-hidden="true">←</span>
                    <span className="truncate">Routines</span>
                </Link>
            </header>
            <div className="flex max-w-3xl flex-col gap-6 overflow-y-auto p-4">
                <section className="flex flex-col gap-3">
                    <div className="flex items-start gap-3">
                        <AgentAvatar kit={routine.agent.kit} size={40} ring="idle" agentId={routine.agent.id} />
                        <div className="flex min-w-0 flex-col gap-1">
                            <h1 className="break-words font-display text-xl font-semibold">{routine.name}</h1>
                            <p className="text-sm text-muted">
                                {routine.schedule}
                                {routine.next_at &&
                                    ` · ${t('routines.next', { when: whenIn(routine.next_at, timezone, locale), relative: relativeIn(routine.next_at, new Date(), locale) })}`}
                            </p>
                            <p className="break-words text-sm text-muted">
                                @{routine.agent.name} · {routine.destination.label}
                            </p>
                            <p className="text-xs text-muted">
                                {t('routines.created_by', {
                                    name: routine.creator.name,
                                    date: date(routine.created_at, {
                                        dateStyle: 'short',
                                        timeStyle: 'short',
                                        timeZone: zone,
                                    }),
                                })}
                            </p>
                            <div className="flex flex-wrap gap-1.5">
                                <PauseBadge routine={routine} />
                            </div>
                        </div>
                    </div>
                    <div className="flex flex-wrap items-center gap-2">
                        {can_edit && (
                            <>
                                {routine.paused ? (
                                    <button
                                        type="button"
                                        disabled={busy}
                                        onClick={() => router.delete(`${url}/pause`, act)}
                                        className={autoPaused ? button : primary}
                                    >
                                        {t('routines.resume')}
                                    </button>
                                ) : (
                                    <>
                                        <button
                                            type="button"
                                            disabled={!can_run_now || busy}
                                            onClick={() => router.post(`${url}/firings`, {}, act)}
                                            className={primary}
                                        >
                                            {t('routines.run_now')}
                                        </button>
                                        <button
                                            type="button"
                                            disabled={busy}
                                            onClick={() => router.post(`${url}/pause`, {}, act)}
                                            className={button}
                                        >
                                            {t('routines.pause')}
                                        </button>
                                    </>
                                )}
                                <button type="button" onClick={() => setEditing(true)} className={button}>
                                    {t('common.edit')}
                                </button>
                            </>
                        )}
                        {destinations.length > 0 && (
                            <button type="button" onClick={() => setCopying(true)} className={button}>
                                {t('routines.duplicate_action')}
                            </button>
                        )}
                    </div>
                    {can_edit && autoPaused && (
                        <p className="text-sm text-muted">
                            {t('routines.auto_paused', {
                                reason: routine.pause_reason ?? '',
                                agent: routine.agent.name,
                                destination: routine.destination.label,
                            })}
                        </p>
                    )}
                    {can_edit && !routine.paused && run_now_reason && (
                        <p className="text-sm text-muted">{t('routines.run_now_reason', { reason: run_now_reason })}</p>
                    )}
                    {errors.routine && (
                        <p role="alert" className="text-sm text-danger">
                            {errors.routine}
                        </p>
                    )}
                    {(budget || grant_budget) && (
                        <div className="flex flex-col gap-3 rounded-xl border border-line bg-panel p-3">
                            {budget && (
                                <BudgetBar
                                    budget={budget}
                                    label={t('routines.budget_of', { name: routine.agent.name })}
                                />
                            )}
                            {grant_budget && <BudgetBar budget={grant_budget} label={t('routines.device_budget')} />}
                        </div>
                    )}
                </section>

                <section className="flex flex-col gap-2" aria-labelledby="routine-instruction">
                    <h2 id="routine-instruction" className="font-display text-base font-semibold">
                        {t('routines.instruction')}
                    </h2>
                    <div className="rounded-xl border border-line bg-panel p-3 text-sm">
                        <div className={longInstruction && !instructionOpen ? 'line-clamp-6' : undefined}>
                            <MessageBody body={routine.instruction} />
                        </div>
                        {longInstruction && (
                            <button
                                type="button"
                                aria-expanded={instructionOpen}
                                onClick={() => setInstructionOpen(!instructionOpen)}
                                className="-ml-2 min-h-11 rounded-lg px-2 text-sm text-accent hover:underline"
                            >
                                {instructionOpen ? t('routine_root.show_less') : t('routine_root.show_all')}
                            </button>
                        )}
                    </div>
                </section>

                <section className="flex flex-col gap-2" aria-labelledby="routine-history">
                    <h2 id="routine-history" className="font-display text-base font-semibold">
                        {t('routines.history')}
                    </h2>
                    {firings.data.length === 0 ? (
                        <p className="text-sm text-muted">{t('routines.no_firings')}</p>
                    ) : (
                        <ul className="flex flex-col divide-y divide-line rounded-xl border border-line bg-panel">
                            {firings.data.map((firing) => (
                                <li key={firing.id} className="flex flex-col gap-1 px-3 py-2 text-sm">
                                    <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                                        <time
                                            dateTime={firing.scheduled_at}
                                            title={date(firing.scheduled_at, {
                                                dateStyle: 'short',
                                                timeStyle: 'medium',
                                                timeZone: zone,
                                            })}
                                            className="font-medium tabular-nums"
                                        >
                                            {date(firing.scheduled_at, firedAt)}
                                        </time>
                                        <span className="text-xs text-muted">
                                            {firing.manual ? t('routines.manual') : t('routines.scheduled')}
                                        </span>
                                        <span
                                            className={`rounded-full border px-2 py-0.5 text-xs ${STATUS_CLASS[firing.status]}`}
                                        >
                                            {t(STATUS_LABEL[firing.status])}
                                        </span>
                                    </div>
                                    {(firing.tokens !== null || firing.reason || firing.thread_url) && (
                                        <div className="flex flex-wrap items-center justify-between gap-x-3 text-xs text-muted">
                                            <span className="min-w-0 break-words tabular-nums">
                                                {firing.tokens !== null && t('run.tokens', { total: firing.tokens })}
                                                {firing.tokens !== null && firing.reason && ' · '}
                                                {firing.reason}
                                            </span>
                                            {firing.thread_url && (
                                                <Link
                                                    href={firing.thread_url}
                                                    className="flex min-h-11 shrink-0 items-center text-sm text-accent underline"
                                                >
                                                    {t('routines.open_thread')}
                                                </Link>
                                            )}
                                        </div>
                                    )}
                                </li>
                            ))}
                        </ul>
                    )}
                    {firings.last_page > 1 && (
                        <nav
                            aria-label={t('routines.history_pages')}
                            className="flex items-center justify-between gap-2 text-sm"
                        >
                            {firings.prev_page_url ? (
                                <Link href={firings.prev_page_url} preserveScroll className={button}>
                                    {t('routines.newer')}
                                </Link>
                            ) : (
                                <span />
                            )}
                            <span className="text-muted">
                                {t('routines.page_of', { page: firings.current_page, last: firings.last_page })}
                            </span>
                            {firings.next_page_url ? (
                                <Link href={firings.next_page_url} preserveScroll className={button}>
                                    {t('routines.older')}
                                </Link>
                            ) : (
                                <span />
                            )}
                        </nav>
                    )}
                </section>
                {can_edit && (
                    <div className="border-t border-line pt-4">
                        <button type="button" disabled={busy} onClick={destroy} className={`${button} text-danger`}>
                            {t('routines.delete')}
                        </button>
                    </div>
                )}
            </div>
            <RoutineDrawer
                workspaceId={shell.workspace.id}
                timezone={timezone}
                agents={editAgents}
                destinations={editDestinations}
                routine={routine}
                open={editing}
                onClose={() => setEditing(false)}
            />
            <RoutineDrawer
                workspaceId={shell.workspace.id}
                timezone={timezone}
                agents={agents}
                destinations={destinations}
                copy={routine}
                open={copying}
                onClose={() => setCopying(false)}
            />
        </>
    );
}

Show.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
