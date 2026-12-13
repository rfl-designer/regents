import { router, usePage } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';

import { translate, useI18n } from '@/lib/i18n';

/**
 * What the last action did (the `notice` the server flashes), what it refused (the `error`), or the warning that a request
 * never reached the server. A refusal stays until the `Member` closes it, like the offline warning.
 */
export default function Notice() {
    const { locale, t } = useI18n();
    const { flash } = usePage();
    const [shown, setShownState] = useState<{ text: string; alert: boolean } | null>(null);
    // A modal `<dialog>` makes everything outside it inert, a top-layer popover too: clicks on it would land on the button under it.
    const [host, setHost] = useState<Element | null>(null);
    const setShown = (next: { text: string; alert: boolean } | null) => {
        if (next) {
            setHost([...document.querySelectorAll('dialog:modal')].at(-1) ?? null);
        }
        setShownState(next);
    };
    // The text stays while the notice fades out; `shown` is already null by then.
    const [kept, setKept] = useState(shown);
    if (shown && shown !== kept) {
        setKept(shown);
    }
    const region = useRef<HTMLDivElement>(null);
    useEffect(() => {
        if (!host) {
            return;
        }
        const leave = () => setHost(null);
        host.addEventListener('close', leave);

        return () => host.removeEventListener('close', leave);
    }, [host]);
    // The top layer puts it above the dialog it is in, and above that dialog's backdrop.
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
    }, [shown, host]);
    useEffect(() => {
        if (typeof flash.error === 'string') {
            setShown({ text: flash.error, alert: true });
        } else if (typeof flash.notice === 'string') {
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

    return createPortal(
        <div
            ref={region}
            popover="manual"
            aria-live="polite"
            data-edge={host ? 'top' : 'bottom'}
            className={`notice pointer-events-none fixed inset-x-0 z-50 ${host ? 'top-24 bottom-auto' : 'top-auto bottom-20'} m-0 hidden w-auto max-w-none justify-center overflow-visible border-0 bg-transparent p-0 px-4 open:flex`}
        >
            {kept && (
                <p
                    role={kept.alert ? 'alert' : 'status'}
                    className={`pointer-events-auto flex max-w-xl items-center gap-2 rounded-lg border bg-panel py-1 pr-1 pl-4 text-sm text-ink shadow-lg ${kept.alert ? 'border-danger' : 'border-line'}`}
                >
                    <span className="min-w-0 flex-1">{kept.text}</span>
                    <button
                        type="button"
                        onClick={() => setShown(null)}
                        className="flex min-h-11 shrink-0 items-center rounded-lg px-3 text-muted hover:text-ink"
                    >
                        {t('common.close')}
                    </button>
                </p>
            )}
        </div>,
        host ?? document.body,
    );
}
