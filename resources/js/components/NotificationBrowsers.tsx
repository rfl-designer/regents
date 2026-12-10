import { router, useHttp } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import { leaveHere, pushState, saveId, savedId, subscribeHere } from '@/lib/push';

export type BrowserItem = { id: number; browser: string; created_at: string; last_success_at: string | null };

const day = new Intl.DateTimeFormat('pt-BR', { dateStyle: 'short' });
const moment = new Intl.DateTimeFormat('pt-BR', { dateStyle: 'short', timeStyle: 'short' });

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
                Navegadores com notificação
            </h2>
            {browsers.length === 0 ? (
                <p className="text-sm text-muted">Nenhum navegador recebe notificação ainda.</p>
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
                                    {browser.id === here && <span className="text-muted"> (este)</span>}
                                </span>
                                <span className="block text-xs text-muted">
                                    Desde {day.format(new Date(browser.created_at))} · Último envio:{' '}
                                    {browser.last_success_at
                                        ? moment.format(new Date(browser.last_success_at))
                                        : 'Nenhum envio ainda'}
                                </span>
                            </span>
                            <button
                                type="button"
                                onClick={() => void revoke(browser)}
                                disabled={http.processing}
                                aria-busy={revoking === browser.id}
                                aria-label={`Revogar ${browser.browser}`}
                                className={`${button} text-danger hover:bg-canvas`}
                            >
                                {revoking === browser.id ? 'Revogando…' : 'Revogar'}
                            </button>
                        </li>
                    ))}
                </ul>
            )}
            {state === 'needs-install' && (
                <div className="rounded-lg border border-(--warn-border) bg-(--warn-bg) p-3 text-sm">
                    <p className="font-medium text-(--warn-fg)">No iPhone, instale o Regents antes.</p>
                    <ol className="mt-1 list-decimal pl-5 text-muted">
                        <li>Toque em Compartilhar, na barra do Safari.</li>
                        <li>Toque em &quot;Adicionar à Tela de Início&quot;.</li>
                        <li>Abra o Regents pelo ícone novo e volte a esta tela.</li>
                    </ol>
                </div>
            )}
            {state === 'denied' && (
                <p role="alert" className="text-sm text-(--warn-fg)">
                    O navegador bloqueou as notificações do Regents. Libere-as nas configurações do site e tente de
                    novo.
                </p>
            )}
            {state === 'unsupported' && (
                <p className="text-sm text-muted">Este navegador não recebe notificações push.</p>
            )}
            {failed && state === 'ready' && (
                <p role="alert" className="text-sm text-danger">
                    Não foi possível ativar. Tente de novo.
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
                    {activating ? 'Ativando…' : 'Ativar neste navegador'}
                </button>
            )}
        </section>
    );
}
