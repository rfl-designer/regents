import { useHttp } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import AuditEntries from '@/components/AuditEntries';
import ReadFailure from '@/components/ReadFailure';
import { useQuery } from '@/hooks/useQuery';
import { useI18n } from '@/lib/i18n';
import type { AuditPage } from '@/types/audit';

type Props = {
    /** The JSON of the tab: the events of the `Device` that its owner reads. */
    url: string;
    /** The zone of the `Workspace`, in which the moments read. */
    timeZone: string;
};

/** The "Auditoria" tab of a `Device`: its events, 50 a page, read from the JSON of the tab. */
export default function AuditTab({ url, timeZone }: Props) {
    const { t } = useI18n();
    const http = useHttp<object, AuditPage>();
    const { param, setParams } = useQuery();
    const page = Math.max(1, Math.trunc(Number(param('page'))) || 1);
    const setPage = (next: number) => setParams({ page: next === 1 ? null : String(next) });
    const [attempt, setAttempt] = useState(0);
    const [data, setData] = useState<AuditPage | null>(null);
    const [unavailable, setUnavailable] = useState(false);

    useEffect(() => {
        // An answer that arrives after another page was asked for is not what the list shows.
        let stale = false;
        http.get(`${url}?page=${page}`).then(
            (response) => {
                if (!stale) {
                    setData(response);
                    setUnavailable(false);
                }
            },
            () => {
                if (!stale) {
                    setData(null);
                    setUnavailable(true);
                }
            },
        );

        return () => {
            stale = true;
        };
    }, [url, page, attempt]);

    return (
        <section className="flex max-w-4xl flex-col gap-3">
            {unavailable && <ReadFailure text={t('audit.unavailable')} onRetry={() => setAttempt(attempt + 1)} />}
            {data !== null && data.rows.length === 0 && <p className="text-sm text-muted">{t('audit.empty')}</p>}
            {data !== null && data.rows.length > 0 && <AuditEntries rows={data.rows} timeZone={timeZone} />}
            <nav className="flex items-center justify-between gap-2 text-sm">
                <button
                    type="button"
                    disabled={page === 1}
                    onClick={() => setPage(page - 1)}
                    className="min-h-11 rounded-lg px-3 font-medium hover:bg-canvas disabled:opacity-40"
                >
                    {t('audit.previous')}
                </button>
                <span className="text-muted">{t('audit.page', { page })}</span>
                <button
                    type="button"
                    disabled={!data?.has_more}
                    onClick={() => setPage(page + 1)}
                    className="min-h-11 rounded-lg px-3 font-medium hover:bg-canvas disabled:opacity-40"
                >
                    {t('audit.next')}
                </button>
            </nav>
        </section>
    );
}
