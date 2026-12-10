import { router, useHttp } from '@inertiajs/react';
import { useId, useRef, useState } from 'react';

import { MoreIcon } from '@/components/Icons';
import { type Key, useI18n } from '@/lib/i18n';
import type { EffectiveLevel } from '@/types/shell';

const MUTES: { label: Key; duration?: '1h' | '8h' | 'tomorrow' }[] = [
    { label: 'mute.for_1h', duration: '1h' },
    { label: 'mute.for_8h', duration: '8h' },
    { label: 'mute.until_tomorrow', duration: 'tomorrow' },
    { label: 'mute.until_back' },
];

const MENU_WIDTH = 240;
const MENU_HEIGHT = 5 * 44 + 8 + 28;

/**
 * The "⋯" of a sidebar item: silences the conversation for a time, or turns it back on. `current` is the conversation
 * the page shows, whose bell must read the change too.
 */
export default function MuteMenu({
    url,
    name,
    muted,
    current,
}: {
    url: string;
    name: string;
    muted: boolean;
    current: boolean;
}) {
    const { t } = useI18n();
    const id = useId();
    const menu = useRef<HTMLDivElement>(null);
    const http = useHttp<{ level: 'nothing'; for?: string }, EffectiveLevel>();
    const [place, setPlace] = useState({ top: 0, left: 0 });
    const [failed, setFailed] = useState(false);

    const open = (button: HTMLElement) => {
        const box = button.getBoundingClientRect();
        const below = box.bottom + 4 + MENU_HEIGHT <= window.innerHeight;
        setPlace({
            top: below ? box.bottom + 4 : Math.max(8, box.top - 4 - MENU_HEIGHT),
            left: Math.max(8, Math.min(box.right - MENU_WIDTH, window.innerWidth - MENU_WIDTH - 8)),
        });
        setFailed(false);
    };
    const done = (next: EffectiveLevel | undefined) => {
        if (next) {
            menu.current?.hidePopover();
            router.reload({ only: current ? ['shell', 'conversation'] : ['shell'] });
        }
    };
    const mute = (duration?: string) => {
        http.transform(() => (duration ? { level: 'nothing', for: duration } : { level: 'nothing' }));
        http.put(`${url}/notification-level`).then(done, () => setFailed(true));
    };
    const unmute = () => http.delete(`${url}/notification-level`).then(done, () => setFailed(true));
    const item =
        'flex min-h-11 w-full items-center rounded-lg px-2 text-left text-sm text-ink transition-colors duration-200 ease-ui hover:bg-canvas disabled:cursor-progress disabled:opacity-60';

    return (
        <>
            <button
                type="button"
                popoverTarget={id}
                onClick={(event) => open(event.currentTarget)}
                aria-label={t('mute.label', { name })}
                className={`flex size-11 shrink-0 items-center justify-center rounded-lg text-muted transition-colors duration-200 ease-ui hover:bg-canvas hover:text-ink group-has-[:popover-open]:text-ink ${current ? '' : 'pointer-fine:opacity-0 pointer-fine:group-focus-within:opacity-100 pointer-fine:group-hover:opacity-100 pointer-fine:group-has-[:popover-open]:opacity-100'}`}
            >
                <MoreIcon />
            </button>
            <div
                id={id}
                ref={menu}
                popover="auto"
                aria-label={t('mute.label', { name })}
                style={{ top: place.top, left: place.left, width: MENU_WIDTH }}
                className="fixed inset-auto m-0 rounded-xl border border-line bg-panel p-1 text-ink shadow-lg"
            >
                <p className="px-2 pt-1 pb-1 text-xs font-medium uppercase tracking-wide text-muted">
                    {t('mute.label', { name })}
                </p>
                {MUTES.map((choice) => (
                    <button
                        key={choice.label}
                        type="button"
                        disabled={http.processing}
                        onClick={() => mute(choice.duration)}
                        className={item}
                    >
                        {t(choice.label)}
                    </button>
                ))}
                {muted && (
                    <button type="button" disabled={http.processing} onClick={unmute} className={`${item} font-medium`}>
                        {t('mute.unmute')}
                    </button>
                )}
                {failed && (
                    <p role="alert" className="px-2 py-1 text-sm text-danger">
                        {t('mute.failed')}
                    </p>
                )}
            </div>
        </>
    );
}
