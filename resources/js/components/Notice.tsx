import { router, usePage } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';

import { translate, useI18n } from '@/lib/i18n';

/** What the last action did (the `notice` the server flashes), or the warning that a request never reached the server. */
export default function Notice() {
    const { locale, t } = useI18n();
    const { flash } = usePage();
    const [shown, setShown] = useState<{ text: string; alert: boolean } | null>(null);
    const region = useRef<HTMLDivElement>(null);
    // A popover is in the top layer: shown again after an open modal `<dialog>`, it sits above it, not under its backdrop.
    useEffect(() => {
        const element = region.current;
        if (!element || !('showPopover' in element)) {
            return;
        }
        if (element.matches(':popover-open')) {
            element.hidePopover();
        }
        if (shown) {
            element.showPopover();
        }
    }, [shown]);
    useEffect(() => {
        if (typeof flash.notice === 'string') {
            setShown({ text: flash.notice, alert: false });
        }
    }, [flash]);
    useEffect(
        () =>
            router.on('networkError', (event) => {
                event.preventDefault();
                setShown({ text: translate(locale, 'common.offline'), alert: true });
            }),
        [locale],
    );
    useEffect(() => {
        if (!shown || shown.alert) {
            return;
        }
        const timer = setTimeout(() => setShown(null), 5000);

        return () => clearTimeout(timer);
    }, [shown]);

    return (
        <div
            ref={region}
            popover="manual"
            aria-live="polite"
            className="pointer-events-none fixed inset-x-0 top-auto bottom-20 z-50 m-0 hidden w-auto max-w-none justify-center overflow-visible border-0 bg-transparent p-0 px-4 open:flex"
        >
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
                        {t('common.close')}
                    </button>
                </p>
            )}
        </div>
    );
}
