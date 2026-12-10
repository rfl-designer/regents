import { router, useHttp } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import { useI18n } from '@/lib/i18n';
import { leaveHere, pushState, saveId, savedId, subscribeHere } from '@/lib/push';

export type BrowserItem = { id: number; browser: string; created_at: string; last_success_at: string | null };

const DAY: Intl.DateTimeFormatOptions = { dateStyle: 'short' };

/** The first subscription of a browser profile can take long; past this the person hears that it failed. */
const ACTIVATE_TIMEOUT_MS = 15_000;
/** The confirmation push is a queued job: the list is read again after it, for its "Último envio". */
const CONFIRMATION_RELOAD_MS = 3_000;

function withTimeout<T>(promise: Promise<T>, ms: number): Promise<T> {
    return Promise.race([promise, new Promise<T>((_, reject) => setTimeout(() => reject(new Error('timeout')), ms))]);
}

const button =
    'flex min-h-11 shrink-0 items-center justify-center rounded-lg px-4 text-sm font-medium transition-colors duration-200 ease-ui disabled:cursor-not-allowed disabled:opacity-60 aria-busy:animate-pulse';

export default function NotificationBrowsers({ browsers }: { browsers: BrowserItem[] }) {
    const { t, date } = useI18n();
    const http = useHttp<object, { subscription: BrowserItem }>();
    const [state, setState] = useState(pushState);
    const [failed, setFailed] = useState(false);
    const [revoking, setRevoking] = useState<number | null>(null);
    const [activating, setActivating] = useState(false);
    const here = savedId();
    const listed = browsers.some((browser) => browser.id === here);

    useEffect(() => {
        const recheck = () => document.visibilityState === 'visible' && setState(pushState());
        document.addEventListener('visibilitychange', recheck);
        return () => document.removeEventListener('visibilitychange', recheck);
    }, []);

    const activate = async () => {
        setFailed(false);
        setActivating(true);
        try {
            const body = await withTimeout(subscribeHere(), ACTIVATE_TIMEOUT_MS);
            http.transform(() => body);
            const saved = await withTimeout(http.post('/push/subscriptions'), ACTIVATE_TIMEOUT_MS);
            saveId(saved.subscription.id);
            router.reload({ only: ['subscriptions', 'shell'] });
            setTimeout(() => router.reload({ only: ['subscriptions'] }), CONFIRMATION_RELOAD_MS);
        } catch {
            setState(pushState());
            setFailed(true);
        } finally {
            setActivating(false);
        }
    };

    const revoke = async (browser: BrowserItem) => {
        setRevoking(browser.id);
        try {
            await http.delete(`/push/subscriptions/${browser.id}`);
            if (browser.id === here) {
                saveId(null);
                await leaveHere();
            }
            router.reload({ only: ['subscriptions', 'shell'] });
        } finally {
            setRevoking(null);
        }
    };

    return (
        <section
            aria-labelledby="browsers-title"
            className="flex flex-col gap-3 rounded-xl border border-line bg-panel p-4"
        >
            <h2 id="browsers-title" className="font-display text-base font-semibold">
                {t('browsers.title')}
            </h2>
            {browsers.length === 0 ? (
                <p className="text-sm text-muted">{t('browsers.none')}</p>
            ) : (
                <ul className="flex flex-col">
                    {browsers.map((browser) => (
                        <li
                            key={browser.id}
                            className="flex min-h-14 flex-wrap items-center gap-3 border-b border-line py-1.5 last:border-b-0"
                        >
                            <span className="min-w-0 flex-1">
                                <span className="block truncate">
                                    {browser.browser}
                                    {browser.id === here && <span className="text-muted"> {t('browsers.this')}</span>}
                                </span>
                                <span className="block text-xs text-muted">
                                    {t('browsers.since', {
                                        since: date(browser.created_at, DAY),
                                        last: browser.last_success_at
                                            ? date(browser.last_success_at)
                                            : t('browsers.never_sent'),
                                    })}
                                </span>
                            </span>
                            <button
                                type="button"
                                onClick={() => void revoke(browser)}
                                disabled={http.processing}
                                aria-busy={revoking === browser.id}
                                aria-label={t('browsers.revoke_named', { name: browser.browser })}
                                className={`${button} text-danger hover:bg-canvas`}
                            >
                                {revoking === browser.id ? t('browsers.revoking') : t('browsers.revoke')}
                            </button>
                        </li>
                    ))}
                </ul>
            )}
            {state === 'needs-install' && (
                <div className="rounded-lg border border-(--warn-border) bg-(--warn-bg) p-3 text-sm">
                    <p className="font-medium text-(--warn-fg)">{t('browsers.ios_title')}</p>
                    <ol className="mt-1 list-decimal pl-5 text-muted">
                        <li>{t('browsers.ios_share')}</li>
                        <li>{t('browsers.ios_add')}</li>
                        <li>{t('browsers.ios_open')}</li>
                    </ol>
                </div>
            )}
            {state === 'denied' && (
                <p role="alert" className="text-sm text-(--warn-fg)">
                    {t('browsers.denied')}
                </p>
            )}
            {state === 'unsupported' && <p className="text-sm text-muted">{t('browsers.unsupported')}</p>}
            {failed && state === 'ready' && (
                <p role="alert" className="text-sm text-danger">
                    {t('browsers.failed')}
                </p>
            )}
            {!listed && (
                <button
                    type="button"
                    onClick={() => void activate()}
                    disabled={state !== 'ready' || activating || http.processing}
                    aria-busy={activating}
                    className={`${button} self-start bg-accent text-on-accent hover:bg-accent/85`}
                >
                    {activating ? t('browsers.activating') : t('browsers.activate')}
                </button>
            )}
        </section>
    );
}
