import { router, useForm } from '@inertiajs/react';
import { useState } from 'react';

export type Manual = { until: string; forever: boolean } | null;
export type Schedule = { from: string; to: string; days: number[] } | null;

const WEEK = [
    [1, 'Seg'],
    [2, 'Ter'],
    [3, 'Qua'],
    [4, 'Qui'],
    [5, 'Sex'],
    [6, 'Sáb'],
    [7, 'Dom'],
] as const;

const PRESETS: { label: string; body: { minutes: number } | { until: 'tomorrow' | 'forever' } }[] = [
    { label: '30 min', body: { minutes: 30 } },
    { label: '1 h', body: { minutes: 60 } },
    { label: '2 h', body: { minutes: 120 } },
    { label: 'Até amanhã 08:00', body: { until: 'tomorrow' } },
    { label: 'Até eu desligar', body: { until: 'forever' } },
];

const button =
    'flex min-h-11 items-center justify-center rounded-lg border border-line px-4 text-sm font-medium transition-colors duration-200 ease-ui hover:bg-canvas disabled:cursor-not-allowed disabled:opacity-60 aria-busy:animate-pulse';

const field =
    'min-h-11 rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

/** "15:30", "amanhã, 08:00" or "12/12, 08:00" on the clock of `timezone`. */
function endLabel(iso: string, timezone: string, now: Date = new Date()): string {
    const day = new Intl.DateTimeFormat('pt-BR', { dateStyle: 'short', timeZone: timezone });
    const clock = new Intl.DateTimeFormat('pt-BR', { timeStyle: 'short', timeZone: timezone });
    const end = new Date(iso);
    const tomorrow = new Date(now.getTime() + 24 * 60 * 60 * 1000);

    if (day.format(end) === day.format(now)) {
        return clock.format(end);
    }
    if (day.format(end) === day.format(tomorrow)) {
        return `amanhã, ${clock.format(end)}`;
    }

    return `${new Intl.DateTimeFormat('pt-BR', { day: '2-digit', month: '2-digit', timeZone: timezone }).format(end)}, ${clock.format(end)}`;
}

function status(manual: Manual, schedule: Schedule, timezone: string, scheduleUntil: string | null): string {
    if (manual?.forever) {
        return 'Ligado até você desligar.';
    }
    const dailyLasts = scheduleUntil && (!manual || Date.parse(scheduleUntil) > Date.parse(manual.until));

    if (schedule && dailyLasts) {
        return `Ligado agora pelo horário diário, até ${schedule.to}.`;
    }
    if (manual) {
        return `Ligado até ${endLabel(manual.until, timezone)}.`;
    }

    return schedule ? 'Desligado agora. O horário diário abaixo liga e desliga sozinho.' : 'Desligado.';
}

export default function DoNotDisturbSettings({
    manual,
    schedule,
    timezone,
    scheduleUntil,
}: {
    manual: Manual;
    schedule: Schedule;
    timezone: string;
    /** The end of the daily window that holds now, or null. */
    scheduleUntil: string | null;
}) {
    const form = useForm({
        from: schedule?.from ?? '22:00',
        to: schedule?.to ?? '07:00',
        days: schedule?.days ?? [1, 2, 3, 4, 5],
    });
    const [busy, setBusy] = useState<string | null>(null);
    const keep = {
        preserveScroll: true,
        onFinish: () => setBusy(null),
    };
    const send = (label: string, run: () => void) => {
        setBusy(label);
        run();
    };
    const toggle = (day: number) =>
        form.setData(
            'days',
            form.data.days.includes(day) ? form.data.days.filter((d) => d !== day) : [...form.data.days, day],
        );

    return (
        <section aria-labelledby="dnd-title" className="flex flex-col gap-4 rounded-xl border border-line bg-panel p-4">
            <div>
                <h2 id="dnd-title" className="font-display text-base font-semibold">
                    Não perturbe
                </h2>
                <p className="text-sm text-muted">
                    Nenhuma notificação sai enquanto o período vale, nem pedido de aprovação. O que chegou nele não é
                    enviado depois. Dentro do Regents, tudo continua igual.
                </p>
            </div>
            <div className="flex flex-col gap-2">
                <p role="status" className="text-sm font-medium">
                    {status(manual, schedule, timezone, scheduleUntil)}
                </p>
                <div className="flex flex-wrap gap-2">
                    {PRESETS.map((preset) => (
                        <button
                            key={preset.label}
                            type="button"
                            onClick={() => send(preset.label, () => router.put('/do-not-disturb', preset.body, keep))}
                            disabled={busy !== null}
                            aria-busy={busy === preset.label}
                            className={button}
                        >
                            {preset.label}
                        </button>
                    ))}
                    {manual && (
                        <button
                            type="button"
                            onClick={() => send('off', () => router.delete('/do-not-disturb', keep))}
                            disabled={busy !== null}
                            aria-busy={busy === 'off'}
                            className={`${button} text-danger`}
                        >
                            Desligar
                        </button>
                    )}
                </div>
            </div>
            <form
                onSubmit={(event) => {
                    event.preventDefault();
                    form.put('/do-not-disturb/schedule', keep);
                }}
                className="flex flex-col gap-3 border-t border-line pt-4"
            >
                <h3 className="text-sm font-medium">Horário diário</h3>
                <div className="flex flex-wrap items-end gap-3">
                    <label className="flex flex-col gap-1 text-sm text-muted">
                        Início
                        <input
                            type="time"
                            value={form.data.from}
                            onChange={(event) => form.setData('from', event.target.value)}
                            className={field}
                        />
                    </label>
                    <label className="flex flex-col gap-1 text-sm text-muted">
                        Fim
                        <input
                            type="time"
                            value={form.data.to}
                            onChange={(event) => form.setData('to', event.target.value)}
                            className={field}
                        />
                    </label>
                </div>
                <p className="text-xs text-muted">
                    Se o fim vem antes do início, o período passa da meia-noite e vale pelo dia em que começa.
                </p>
                <fieldset className="flex flex-wrap gap-2">
                    <legend className="sr-only">Dias da semana</legend>
                    {WEEK.map(([day, label]) => (
                        <label
                            key={day}
                            className="flex min-h-11 min-w-11 cursor-pointer items-center justify-center rounded-lg border border-line px-3 text-sm has-[:checked]:border-accent has-[:checked]:text-accent has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-accent/40"
                        >
                            <input
                                type="checkbox"
                                checked={form.data.days.includes(day)}
                                onChange={() => toggle(day)}
                                className="sr-only"
                            />
                            {label}
                        </label>
                    ))}
                </fieldset>
                {(form.errors.from || form.errors.days) && (
                    <p role="alert" className="text-sm text-danger">
                        {form.errors.from ?? form.errors.days}
                    </p>
                )}
                <div className="flex flex-wrap gap-2">
                    <button
                        type="submit"
                        disabled={form.processing}
                        aria-busy={form.processing}
                        className="flex min-h-11 items-center rounded-lg bg-accent px-4 text-sm font-medium text-on-accent transition-colors duration-200 ease-ui hover:bg-accent/85 disabled:cursor-not-allowed disabled:opacity-60 aria-busy:animate-pulse"
                    >
                        {schedule ? 'Salvar horário' : 'Ligar horário'}
                    </button>
                    {schedule && (
                        <button
                            type="button"
                            onClick={() => send('schedule', () => router.delete('/do-not-disturb/schedule', keep))}
                            disabled={busy !== null}
                            aria-busy={busy === 'schedule'}
                            className={`${button} text-danger`}
                        >
                            Desligar horário
                        </button>
                    )}
                </div>
            </form>
        </section>
    );
}
