import { router, useHttp } from '@inertiajs/react';
import { useId, useState } from 'react';

import { untilLabel } from '@/lib/mute';
import type { EffectiveLevel, NotificationLevel } from '@/types/shell';

const CHOICES: { level: NotificationLevel; label: string; hint: string }[] = [
    { level: 'all', label: 'Todas', hint: 'Avisa de toda Message nova' },
    { level: 'mentions', label: 'Menções', hint: 'Avisa só quando mencionarem você' },
    { level: 'nothing', label: 'Nada', hint: 'Não avisa desta conversa' },
];

const LABEL: Record<NotificationLevel, string> = { all: 'Todas', mentions: 'Menções', nothing: 'Nada' };

export function BellIcon({ off }: { off: boolean }) {
    return (
        <svg
            width="16"
            height="16"
            viewBox="0 0 16 16"
            fill="none"
            aria-hidden="true"
            className="shrink-0 stroke-current"
            strokeWidth="1.5"
            strokeLinecap="round"
            strokeLinejoin="round"
        >
            <path d="M4 11V7a4 4 0 0 1 8 0v4l1 1.5H3L4 11Z" />
            <path d="M6.5 14a1.5 1.5 0 0 0 3 0" />
            {off && <path d="M2 2l12 12" />}
        </svg>
    );
}

/** The bell in the header of a conversation: the level that counts for the `Member`, and where to change it. */
export default function NotificationBell({ url, initial }: { url: string; initial: EffectiveLevel }) {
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

    const status =
        value.level === 'nothing' && value.until ? `Silenciada até ${untilLabel(value.until)}` : LABEL[value.level];

    return (
        <>
            <button
                type="button"
                popoverTarget={id}
                aria-label={`Avisos desta conversa: ${status}${value.is_default ? ', padrão' : ''}`}
                className="flex min-h-11 min-w-11 items-center justify-center gap-1.5 rounded-lg px-3 text-sm text-muted hover:text-ink"
            >
                <BellIcon off={value.level === 'nothing'} />
                <span aria-hidden="true" className="max-w-40 truncate">
                    {status}
                </span>
            </button>
            <div
                id={id}
                popover="auto"
                aria-label="Avisos desta conversa"
                className="inset-auto top-14 right-2 m-0 w-[min(20rem,calc(100vw-1rem))] rounded-xl border border-line bg-panel p-2 text-ink shadow-lg"
            >
                <p className="px-2 pt-1 pb-1 text-xs font-medium uppercase tracking-wide text-muted">
                    Avisar nesta conversa
                </p>
                <div role="radiogroup" aria-label="Nível de aviso" className="flex flex-col">
                    {CHOICES.map((choice) => (
                        <label
                            key={choice.level}
                            className="flex min-h-11 cursor-pointer items-center gap-3 rounded-lg px-2 text-sm hover:bg-canvas"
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
                                    {choice.label}
                                    {value.level === choice.level && value.is_default && (
                                        <span className="ml-1.5 text-xs font-normal text-muted">padrão</span>
                                    )}
                                </span>
                                <span className="text-xs text-muted">{choice.hint}</span>
                            </span>
                        </label>
                    ))}
                </div>
                {!value.is_default && (
                    <button
                        type="button"
                        onClick={reset}
                        disabled={http.processing}
                        className="mt-1 flex min-h-11 w-full items-center rounded-lg px-2 text-left text-sm text-muted hover:bg-canvas hover:text-ink disabled:opacity-60"
                    >
                        Voltar ao padrão
                    </button>
                )}
                {failed && (
                    <p role="alert" className="px-2 py-1 text-sm text-danger">
                        Não deu para salvar. Tente de novo.
                    </p>
                )}
            </div>
        </>
    );
}
