import { router, usePage } from '@inertiajs/react';
import { useEffect, useState } from 'react';

const OFFLINE = 'Sem conexão com o servidor. Nada foi gravado; o que você escreveu continua na tela. Tente de novo.';

/** What the last action did (the `notice` the server flashes), or the warning that a request never reached the server. */
export default function Notice() {
    const { flash } = usePage();
    const [shown, setShown] = useState<{ text: string; alert: boolean } | null>(null);
    useEffect(() => {
        if (typeof flash.notice === 'string') {
            setShown({ text: flash.notice, alert: false });
        }
    }, [flash]);
    useEffect(
        () =>
            router.on('networkError', (event) => {
                event.preventDefault();
                setShown({ text: OFFLINE, alert: true });
            }),
        [],
    );
    useEffect(() => {
        if (!shown || shown.alert) {
            return;
        }
        const timer = setTimeout(() => setShown(null), 5000);

        return () => clearTimeout(timer);
    }, [shown]);

    return (
        <div aria-live="polite" className="pointer-events-none fixed inset-x-0 bottom-20 z-50 flex justify-center px-4">
            {shown && (
                <p
                    role={shown.alert ? 'alert' : 'status'}
                    className={`pointer-events-auto flex max-w-xl items-center gap-2 rounded-lg border bg-panel py-1 pr-1 pl-4 text-sm text-ink shadow-lg ${shown.alert ? 'border-danger' : 'border-line'}`}
                >
                    <span className="min-w-0 flex-1">{shown.text}</span>
                    <button
                        type="button"
                        onClick={() => setShown(null)}
                        className="flex min-h-11 shrink-0 items-center rounded-lg px-3 text-muted hover:text-ink"
                    >
                        Fechar
                    </button>
                </p>
            )}
        </div>
    );
}
