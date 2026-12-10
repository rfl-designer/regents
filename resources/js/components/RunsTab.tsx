import { Link, useHttp } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import RunStatusChip from '@/components/RunStatusChip';
import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import { formatDate, formatNumber, type Key, useI18n } from '@/lib/i18n';
import { durationSeconds, STATUS_KEY, TRIGGER_KEY } from '@/lib/runDetails';
import { knownZone } from '@/lib/routines';
import type { RunRow, RunsPage, RunStatus, RunTotals } from '@/types/runs';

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
    const { t, locale } = useI18n();
    const http = useHttp<object, RunsPage>();
    const [status, setStatus] = useState<RunStatus | ''>('');
    const [page, setPage] = useState(1);
    const [version, setVersion] = useState(0);
    const [data, setData] = useState<RunsPage | null>(null);
    const [unavailable, setUnavailable] = useState(false);
    useStreamEvent('run.updated', () => setVersion((current) => current + 1));

    useEffect(() => {
        const query = new URLSearchParams({ page: String(page) });
        if (status) {
            query.set('status', status);
        }
        void http.get(`${url}?${query}`).then((response) => {
            if (response) {
                setData(response);
                setUnavailable(false);
            } else {
                setUnavailable(true);
            }
        });
    }, [url, status, page, version]);

    const zone = knownZone(timeZone);
    const when = (moment: string) =>
        formatDate(locale, moment, { dateStyle: 'short', timeStyle: 'short', timeZone: zone });

    return (
        <section className="flex flex-col gap-3">
            {data?.totals && <Totals totals={data.totals} />}
            <label className="flex min-h-11 items-center gap-2 text-sm">
                <span className="text-muted">{t('runs_tab.status_filter')}</span>
                <select
                    value={status}
                    onChange={(event) => {
                        setStatus(event.target.value as RunStatus | '');
                        setPage(1);
                    }}
                    className="min-h-11 rounded-lg border border-line bg-canvas px-3"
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
                <p role="alert" className="text-sm text-danger">
                    {t('runs_tab.unavailable')}
                </p>
            )}
            {data !== null && data.runs.length === 0 && <p className="text-sm text-muted">{t('runs_tab.empty')}</p>}
            {data !== null && data.runs.length > 0 && (
                <ul className="flex flex-col divide-y divide-line">
                    {data.runs.map((run) => (
                        <li key={run.id}>
                            <Entry run={run} showAgent={showAgent} when={when} />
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
                    disabled={!data?.has_more}
                    onClick={() => setPage(page + 1)}
                    className="min-h-11 rounded-lg px-3 font-medium hover:bg-canvas disabled:opacity-40"
                >
                    {t('runs_tab.next')}
                </button>
            </nav>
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

function Entry({ run, showAgent, when }: { run: RunRow; showAgent: boolean; when: (moment: string) => string }) {
    const { t, locale } = useI18n();
    const seconds = durationSeconds(run);

    return (
        <article className="flex flex-col gap-1 pt-3 text-sm">
            <div className="flex items-baseline justify-between gap-3">
                <p className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                    <RunStatusChip status={run.status} />
                    <span className="min-w-0 break-words">
                        {showAgent && `@${run.agent_name} · `}
                        {run.scope} · {t(TRIGGER_KEY[run.trigger])}
                    </span>
                </p>
                <time dateTime={run.triggered_at} className="shrink-0 text-xs text-muted tabular-nums">
                    {when(run.triggered_at)}
                </time>
            </div>
            <div className="flex flex-wrap items-center justify-between gap-x-3">
                <p className="text-muted tabular-nums">
                    {seconds === null ? '—' : t('run.duration_seconds', { seconds })} ·{' '}
                    {run.tokens === null ? '—' : t('run.tokens', { total: formatNumber(locale, run.tokens) })}
                </p>
                {run.href ? (
                    <Link
                        href={run.href}
                        className="flex min-h-11 items-center font-medium text-accent hover:underline"
                    >
                        {t('runs_tab.open')}
                    </Link>
                ) : (
                    <p className="flex min-h-11 items-center text-xs text-muted">{t('runs_tab.no_access')}</p>
                )}
            </div>
        </article>
    );
}
