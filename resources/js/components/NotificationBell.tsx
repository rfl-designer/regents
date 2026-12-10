import { router, useHttp } from '@inertiajs/react';
import { useId, useState } from 'react';

import { BellIcon } from '@/components/Icons';
import { type Key, useI18n } from '@/lib/i18n';
import { untilLabel } from '@/lib/mute';
import type { EffectiveLevel, NotificationLevel } from '@/types/shell';

const CHOICES: { level: NotificationLevel; label: Key; hint: Key }[] = [
    { level: 'all', label: 'bell.all', hint: 'bell.all_hint' },
    { level: 'mentions', label: 'bell.mentions', hint: 'bell.mentions_hint' },
    { level: 'nothing', label: 'bell.nothing', hint: 'bell.nothing_hint' },
];

const LABEL: Record<NotificationLevel, Key> = { all: 'bell.all', mentions: 'bell.mentions', nothing: 'bell.nothing' };

/** The bell in the header of a conversation: the level that counts for the `Member`, and where to change it. */
export default function NotificationBell({ url, initial }: { url: string; initial: EffectiveLevel }) {
    const { t, locale } = useI18n();
    const id = useId();
    const http = useHttp<{ level: NotificationLevel }, EffectiveLevel>();
    const [value, setValue] = useState(initial);
    const [source, setSource] = useState(initial);
    const [failed, setFailed] = useState(false);
    if (source !== initial) {
        setSource(initial);
        setValue(initial);
    }

    const done = (next: EffectiveLevel | undefined) => {
        if (next) {
            setValue(next);
            setFailed(false);
            // The sidebar bolds and counts by the level: it reads the new one.
            router.reload({ only: ['shell'] });
        }
    };
    const choose = (level: NotificationLevel) => {
        http.transform(() => ({ level }));
        http.put(`${url}/notification-level`).then(done, () => setFailed(true));
    };
    const reset = () => {
        http.delete(`${url}/notification-level`).then(done, () => setFailed(true));
    };

    const until = value.level === 'nothing' && value.until ? untilLabel(value.until, new Date(), locale) : null;
    const status = until ? t('bell.silenced_until', { when: until }) : t(LABEL[value.level]);

    return (
        <>
            <button
                type="button"
                popoverTarget={id}
                aria-label={t(value.is_default ? 'bell.aria_default' : 'bell.aria', { status })}
                aria-busy={http.processing}
                className="flex min-h-11 min-w-11 items-center justify-center gap-1.5 rounded-lg px-3 text-sm text-muted transition-colors duration-200 ease-ui hover:bg-canvas hover:text-ink aria-busy:animate-pulse"
            >
                <BellIcon off={value.level === 'nothing'} />
                <span aria-hidden="true" className={`max-w-40 truncate ${until ? '' : 'max-[400px]:hidden'}`}>
                    {until ? t('bell.until', { when: until }) : status}
                </span>
            </button>
            <div
                id={id}
                popover="auto"
                aria-label={t('bell.popover')}
                className="inset-auto top-14 right-2 m-0 w-[min(20rem,calc(100vw-1rem))] rounded-xl max-sm:inset-x-2 max-sm:w-auto border border-line bg-panel p-2 text-ink shadow-lg"
            >
                <p className="px-2 pt-1 pb-1 text-xs font-medium uppercase tracking-wide text-muted">
                    {t('bell.notify_here')}
                </p>
                <div role="radiogroup" aria-label={t('bell.level')} className="flex flex-col">
                    {CHOICES.map((choice) => (
                        <label
                            key={choice.level}
                            className="flex min-h-11 cursor-pointer items-center gap-3 rounded-lg px-2 text-sm transition-colors duration-200 ease-ui hover:bg-canvas has-[:disabled]:cursor-progress has-[:disabled]:opacity-60"
                        >
                            <input
                                type="radio"
                                name={`level-${id}`}
                                checked={value.level === choice.level}
                                disabled={http.processing}
                                onChange={() => choose(choice.level)}
                                className="size-4 shrink-0 accent-accent"
                            />
                            <span className="flex min-w-0 flex-col leading-tight">
                                <span className="font-medium">
                                    {t(choice.label)}
                                    {value.level === choice.level && value.is_default && (
                                        <span className="ml-1.5 text-xs font-normal text-muted">
                                            {t('bell.default')}
                                        </span>
                                    )}
                                </span>
                                <span className="text-xs text-muted">{t(choice.hint)}</span>
                            </span>
                        </label>
                    ))}
                </div>
                {!value.is_default && (
                    <button
                        type="button"
                        onClick={reset}
                        disabled={http.processing}
                        className="mt-1 flex min-h-11 w-full items-center rounded-lg px-2 text-left text-sm text-muted transition-colors duration-200 ease-ui hover:bg-canvas hover:text-ink disabled:cursor-progress disabled:opacity-60"
                    >
                        {t('bell.reset')}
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
