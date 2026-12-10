import { useHttp, usePage } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import ReadFailure from '@/components/ReadFailure';
import RunDetailsDrawer from '@/components/RunDetailsDrawer';
import RunStatusChip from '@/components/RunStatusChip';
import { useQuery } from '@/hooks/useQuery';
import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import { formatDate, formatNumber, type Key, useI18n } from '@/lib/i18n';
import { durationSeconds, STATUS_KEY, TRIGGER_KEY } from '@/lib/runDetails';
import { knownZone } from '@/lib/routines';
import { briefError, clockOf } from '@/lib/runs';
import type { RunRow, RunsPage, RunStatus, RunTotals } from '@/types/runs';
import type { Shell } from '@/types/shell';

type Props = {
    /** The JSON of the tab: the `Runs` of the `Agent` or of the `Device`. */
    url: string;
    /** The zone of the `Workspace`, in which the times read. */
    timeZone: string;
    /** The `Device` tab lists the `Agent` of each `Run`; the `Agent` tab is the `Agent` itself. */
    showAgent: boolean;
};

const STATUSES: RunStatus[] = ['queued', 'running', 'completed', 'failed', 'interrupted', 'stopped'];

const WINDOW: Record<RunTotals['window'], Key> = {
    daily: 'runs_tab.totals_daily',
    weekly: 'runs_tab.totals_weekly',
    monthly: 'runs_tab.totals_monthly',
};

/** The "Runs" tab: the `Run`s of an `Agent` or of a `Device`, 50 a page, filtered by status. */
export default function RunsTab({ url, timeZone, showAgent }: Props) {
    const { t } = useI18n();
    const http = useHttp<object, RunsPage>();
    const { shell } = usePage<{ shell: Shell }>().props;
    const { param, setParams } = useQuery();
    const status = STATUSES.find((value) => value === param('status')) ?? '';
    const page = Math.max(1, Math.trunc(Number(param('page'))) || 1);
    const setPage = (next: number) => setParams({ page: next === 1 ? null : String(next) });
    const [open, setOpen] = useState<RunRow | null>(null);
    const [retried, setRetried] = useState(false);
    const [version, setVersion] = useState(0);
    const [data, setData] = useState<RunsPage | null>(null);
    // The filter and page that `data` answers; a new one dims the list until it arrives, a stream refresh does not.
    const [shownFor, setShownFor] = useState('');
    const wanted = `${status}|${page}`;
    const [unavailable, setUnavailable] = useState(false);
    useStreamEvent('run.updated', () => setVersion((current) => current + 1));

    useEffect(() => {
        const query = new URLSearchParams({ page: String(page) });
        if (status) {
            query.set('status', status);
        }
        // An answer that arrives after another filter, page or refresh was asked for is not what the list shows.
        let stale = false;
        http.get(`${url}?${query}`).then(
            (response) => {
                if (!stale) {
                    setData(response);
                    setShownFor(`${status}|${page}`);
                    setUnavailable(false);
                }
            },
            () => !stale && setUnavailable(true),
        );

        return () => {
            stale = true;
        };
    }, [url, status, page, version]);

    // A read that failed leaves the rows of another filter behind: they would read as the answer.
    const shown = unavailable && wanted !== shownFor ? null : data;
    const zone = knownZone(timeZone);
    const agent = shell.agents.find((candidate) => candidate.name === open?.agent_name);

    return (
        <section className="flex max-w-4xl flex-col gap-3">
            {data?.totals && <Totals totals={data.totals} />}
            <label className="flex min-h-11 items-center gap-2 text-sm">
                <span className="text-muted">{t('runs_tab.status_filter')}</span>
                <select
                    value={status}
                    onChange={(event) => {
                        setRetried(false);
                        setParams({ status: event.target.value || null, page: null });
                    }}
                    className="min-h-11 rounded-lg border border-line bg-canvas px-3 outline-none focus:border-accent focus:ring-2 focus:ring-accent/30"
                >
                    <option value="">{t('runs_tab.all')}</option>
                    {STATUSES.map((value) => (
                        <option key={value} value={value}>
                            {t(STATUS_KEY[value])}
                        </option>
                    ))}
                </select>
            </label>
            {unavailable && (
                <ReadFailure text={t('runs_tab.unavailable')} onRetry={() => setVersion((current) => current + 1)} />
            )}
            {retried && (
                <p role="status" className="flex flex-wrap items-center gap-x-3 text-sm">
                    {t('runs_tab.retried')}
                    {(status !== '' || page > 1) && (
                        <button
                            type="button"
                            onClick={() => setParams({ status: null, page: null })}
                            className="min-h-11 font-medium text-accent underline decoration-accent/40 hover:decoration-accent"
                        >
                            {t('runs_tab.see_all')}
                        </button>
                    )}
                </p>
            )}
            {shown !== null && shown.runs.length === 0 && <p className="text-sm text-muted">{t('runs_tab.empty')}</p>}
            {data === null && !unavailable && (
                <ul aria-hidden="true" className="flex animate-pulse flex-col divide-y divide-line">
                    {[0, 1, 2].map((row) => (
                        <li key={row} className="grid grid-cols-[6.5rem_minmax(0,1fr)] gap-x-2 gap-y-2 py-3">
                            <span className="h-5 w-20 rounded-full bg-line" />
                            <span className="h-4 w-3/5 rounded bg-line" />
                            <span className="col-start-2 h-4 w-2/5 rounded bg-line" />
                        </li>
                    ))}
                </ul>
            )}
            {shown !== null && shown.runs.length > 0 && (
                <ul
                    aria-busy={wanted !== shownFor}
                    className="flex flex-col divide-y divide-line transition-opacity duration-200 ease-ui aria-busy:opacity-60"
                >
                    {shown.runs.map((run) => (
                        <li key={run.id}>
                            <Entry run={run} showAgent={showAgent} zone={zone} onOpen={() => setOpen(run)} />
                        </li>
                    ))}
                </ul>
            )}
            <nav className="flex items-center justify-between gap-2 text-sm">
                <button
                    type="button"
                    disabled={page === 1}
                    onClick={() => setPage(page - 1)}
                    className="min-h-11 rounded-lg px-3 font-medium hover:bg-canvas disabled:opacity-40"
                >
                    {t('runs_tab.previous')}
                </button>
                <span className="text-muted">{t('runs_tab.page', { page })}</span>
                <button
                    type="button"
                    disabled={!shown?.has_more}
                    onClick={() => setPage(page + 1)}
                    className="min-h-11 rounded-lg px-3 font-medium hover:bg-canvas disabled:opacity-40"
                >
                    {t('runs_tab.next')}
                </button>
            </nav>
            {open?.details_url && (
                <RunDetailsDrawer
                    url={open.details_url}
                    timeZone={timeZone}
                    agentHref={agent && `/workspaces/${shell.workspace.id}/agents/${agent.id}`}
                    messageHref={open.href ?? undefined}
                    onRetried={() => {
                        setRetried(true);
                        setVersion((current) => current + 1);
                    }}
                    onClose={() => setOpen(null)}
                />
            )}
        </section>
    );
}

function Totals({ totals }: { totals: RunTotals }) {
    const { t, locale } = useI18n();

    return (
        <div className="flex flex-col gap-2 rounded-lg border border-line bg-panel p-3 text-sm">
            <div className="flex flex-wrap items-baseline justify-between gap-x-3">
                <p className="font-medium">{t(WINDOW[totals.window])}</p>
                <p className="text-muted tabular-nums">
                    {t('run.tokens', { total: formatNumber(locale, totals.tokens) })}
                </p>
            </div>
            {totals.statuses.length === 0 ? (
                <p className="text-muted">{t('runs_tab.totals_empty')}</p>
            ) : (
                <ul className="flex flex-wrap gap-2">
                    {totals.statuses.map(({ status, count }) => (
                        <li key={status}>
                            <RunStatusChip status={status} count={formatNumber(locale, count)} />
                        </li>
                    ))}
                </ul>
            )}
        </div>
    );
}

type EntryProps = { run: RunRow; showAgent: boolean; zone: string | undefined; onOpen: () => void };

/** One `Run`. The whole row of a conversation that the `Member` reads opens "Detalhes do `Run`". */
function Entry({ run, showAgent, zone, onOpen }: EntryProps) {
    const { t, locale } = useI18n();
    const seconds = durationSeconds(run);
    const error = briefError(run.error);
    const title = `${showAgent ? `@${run.agent_name} · ` : ''}${run.scope} · ${t(TRIGGER_KEY[run.trigger])}`;
    const asked = clockOf(
        (moment, options) => formatDate(locale, moment, { ...options, timeZone: zone }),
        run.triggered_at,
        run.created_at,
    );

    return (
        <article className="relative grid grid-cols-[6.5rem_minmax(0,1fr)] gap-x-2 gap-y-1 rounded-lg py-3 text-sm transition-colors duration-200 ease-ui has-[button]:hover:bg-panel">
            <span>
                <RunStatusChip status={run.status} />
            </span>
            {run.details_url ? (
                <button
                    type="button"
                    onClick={onOpen}
                    className="min-w-0 text-left font-medium break-words after:absolute after:inset-0"
                >
                    {title}
                </button>
            ) : (
                <p className="min-w-0 break-words">{title}</p>
            )}
            <div className="col-start-2 flex flex-col gap-1">
                {error && <p className="line-clamp-2 break-words text-danger">{error}</p>}
                <p className="text-muted tabular-nums">
                    <time dateTime={run.created_at}>
                        {formatDate(locale, run.created_at, { dateStyle: 'short', timeStyle: 'short', timeZone: zone })}
                    </time>{' '}
                    · {seconds === null ? '—' : t('run.duration_seconds', { seconds })} ·{' '}
                    {run.tokens === null ? '—' : t('run.tokens', { total: formatNumber(locale, run.tokens) })}
                </p>
                {run.retry && <p className="text-muted tabular-nums">{t('runs_tab.retry', { when: asked })}</p>}
                {!run.details_url && <p className="text-xs text-muted">{t('runs_tab.no_access')}</p>}
            </div>
        </article>
    );
}
