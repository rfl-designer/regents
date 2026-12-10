import { router, useForm } from '@inertiajs/react';
import { useState } from 'react';

import { formatDate, type Key, type Locale, translate, useI18n } from '@/lib/i18n';

export type Manual = { until: string; forever: boolean } | null;
export type Schedule = { from: string; to: string; days: number[] } | null;

const WEEK = [
    [1, 'dndset.mon'],
    [2, 'dndset.tue'],
    [3, 'dndset.wed'],
    [4, 'dndset.thu'],
    [5, 'dndset.fri'],
    [6, 'dndset.sat'],
    [7, 'dndset.sun'],
] as const;

const PRESETS: { label: Key; body: { minutes: number } | { until: 'tomorrow' | 'forever' } }[] = [
    { label: 'dndset.preset_30', body: { minutes: 30 } },
    { label: 'dndset.preset_60', body: { minutes: 60 } },
    { label: 'dndset.preset_120', body: { minutes: 120 } },
    { label: 'dndset.preset_tomorrow', body: { until: 'tomorrow' } },
    { label: 'dndset.preset_forever', body: { until: 'forever' } },
];

const button =
    'flex min-h-11 items-center justify-center rounded-lg border border-line px-4 text-sm font-medium transition-colors duration-200 ease-ui hover:bg-canvas disabled:cursor-not-allowed disabled:opacity-60 aria-busy:animate-pulse';

const field =
    'min-h-11 rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

/** "15:30", "amanhã, 08:00" or "12/12, 08:00" on the clock of `timezone`. */
function endLabel(locale: Locale, iso: string, timezone: string, now: Date = new Date()): string {
    const day = (value: Date) => formatDate(locale, value, { dateStyle: 'short', timeZone: timezone });
    const end = new Date(iso);
    const clock = formatDate(locale, end, { timeStyle: 'short', timeZone: timezone });
    const tomorrow = new Date(now.getTime() + 24 * 60 * 60 * 1000);

    if (day(end) === day(now)) {
        return clock;
    }
    if (day(end) === day(tomorrow)) {
        return translate(locale, 'dndset.tomorrow', { time: clock });
    }

    return `${formatDate(locale, end, { day: '2-digit', month: '2-digit', timeZone: timezone })}, ${clock}`;
}

function status(
    locale: Locale,
    manual: Manual,
    schedule: Schedule,
    timezone: string,
    scheduleUntil: string | null,
): string {
    if (manual?.forever) {
        return translate(locale, 'dndset.status_forever');
    }
    const dailyLasts = scheduleUntil && (!manual || Date.parse(scheduleUntil) > Date.parse(manual.until));

    if (schedule && dailyLasts) {
        return translate(locale, 'dndset.status_schedule', { to: schedule.to });
    }
    if (manual) {
        return translate(locale, 'dndset.status_until', { end: endLabel(locale, manual.until, timezone) });
    }

    return translate(locale, schedule ? 'dndset.status_off_schedule' : 'dndset.status_off');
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
    const { t, locale } = useI18n();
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
                    {t('dndset.title')}
                </h2>
                <p className="text-sm text-muted">{t('dndset.intro')}</p>
            </div>
            <div className="flex flex-col gap-2">
                <p role="status" className="text-sm font-medium">
                    {status(locale, manual, schedule, timezone, scheduleUntil)}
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
                            {t(preset.label)}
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
                            {t('dndset.turn_off')}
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
                <h3 className="text-sm font-medium">{t('dndset.daily')}</h3>
                <div className="flex flex-wrap items-end gap-3">
                    <label className="flex flex-col gap-1 text-sm text-muted">
                        {t('dndset.start')}
                        <input
                            type="time"
                            value={form.data.from}
                            onChange={(event) => form.setData('from', event.target.value)}
                            className={field}
                        />
                    </label>
                    <label className="flex flex-col gap-1 text-sm text-muted">
                        {t('dndset.end')}
                        <input
                            type="time"
                            value={form.data.to}
                            onChange={(event) => form.setData('to', event.target.value)}
                            className={field}
                        />
                    </label>
                </div>
                <p className="text-xs text-muted">{t('dndset.overnight')}</p>
                <fieldset className="flex flex-wrap gap-2">
                    <legend className="sr-only">{t('dndset.days')}</legend>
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
                            {t(label)}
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
                        {schedule ? t('dndset.save_schedule') : t('dndset.turn_on_schedule')}
                    </button>
                    {schedule && (
                        <button
                            type="button"
                            onClick={() => send('schedule', () => router.delete('/do-not-disturb/schedule', keep))}
                            disabled={busy !== null}
                            aria-busy={busy === 'schedule'}
                            className={`${button} text-danger`}
                        >
                            {t('dndset.turn_off_schedule')}
                        </button>
                    )}
                </div>
            </form>
        </section>
    );
}
