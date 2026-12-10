import { type Key, type Locale, translate } from '@/lib/i18n';
import type { FiringStatus } from '@/types/routines';

export type Preset = 'hourly' | 'daily' | 'weekdays' | 'weekly' | 'advanced';

export const PRESETS: { value: Preset; label: Key }[] = [
    { value: 'hourly', label: 'routines.preset_hourly' },
    { value: 'daily', label: 'routines.preset_daily' },
    { value: 'weekdays', label: 'routines.preset_weekdays' },
    { value: 'weekly', label: 'routines.preset_weekly' },
    { value: 'advanced', label: 'routines.preset_advanced' },
];

const DEFAULT_TIME = '09:00';
const DAYS: Partial<Record<Preset, string>> = { daily: '*', weekdays: '1-5', weekly: '1' };

/** The cron of a preset, with its "HH:MM"; `advanced` is the text as typed. */
export function cronOf(preset: Preset, time: string, advanced: string): string {
    if (preset === 'hourly') {
        return '0 * * * *';
    }
    if (preset === 'advanced') {
        return advanced.trim();
    }
    const [hour = '0', minute = '0'] = time.split(':');

    return `${Number(minute)} ${Number(hour)} * * ${DAYS[preset]}`;
}

/** The preset a stored cron belongs to; any other cron is `advanced`. */
export function presetOf(cron: string): { preset: Preset; time: string } {
    if (cron === '0 * * * *') {
        return { preset: 'hourly', time: DEFAULT_TIME };
    }
    const match = /^(\d{1,2}) (\d{1,2}) \* \* (\*|1-5|1)$/.exec(cron.trim());
    const preset = match && (Object.keys(DAYS) as Preset[]).find((key) => DAYS[key] === match[3]);
    if (!match || !preset || Number(match[1]) > 59 || Number(match[2]) > 23) {
        return { preset: 'advanced', time: DEFAULT_TIME };
    }

    return { preset, time: `${match[2].padStart(2, '0')}:${match[1].padStart(2, '0')}` };
}

/** "em 2 h", "em 15 min", "em 3 d": the time left until `iso`. */
export function relativeIn(iso: string, now: Date = new Date(), locale: Locale = 'pt-BR'): string {
    const minutes = Math.floor((new Date(iso).getTime() - now.getTime()) / 60_000);
    if (minutes < 0) {
        return translate(locale, 'time.now');
    }
    if (minutes < 1) {
        return translate(locale, 'time.in_less_than_minute');
    }
    if (minutes < 60) {
        return translate(locale, 'time.in_minutes', { count: minutes });
    }
    if (minutes < 1440) {
        return translate(locale, 'time.in_hours', { count: Math.floor(minutes / 60) });
    }

    return translate(locale, 'time.in_days', { count: Math.floor(minutes / 1440) });
}

export const STATUS_LABEL: Record<FiringStatus, Key> = {
    pending: 'routines.status_pending',
    running: 'routines.status_running',
    completed: 'routines.status_completed',
    failed: 'routines.status_failed',
    stopped: 'routines.status_stopped',
    stopped_by_budget: 'routines.status_stopped_by_budget',
    skipped: 'routines.status_skipped',
    dropped: 'routines.status_dropped',
};

/** Theme tokens only: `ok` has none in the theme, so a finished `Firing` stays neutral. */
export const STATUS_CLASS: Record<FiringStatus, string> = {
    pending: 'border-line text-muted',
    running: 'border-accent text-accent',
    completed: 'border-line text-ink',
    failed: 'border-danger text-danger',
    stopped: 'border-(--warn-border) bg-(--warn-badge-bg) text-(--warn-fg)',
    stopped_by_budget: 'border-danger text-danger',
    skipped: 'border-line text-muted',
    dropped: 'border-(--warn-border) bg-(--warn-badge-bg) text-(--warn-fg)',
};

/** The weekday, day and hour of a moment, in the `Workspace` timezone: "seg 14/12 09:00". */
export function whenIn(iso: string, timezone: string, locale: Locale = 'pt-BR'): string {
    const parts = Object.fromEntries(
        new Intl.DateTimeFormat(locale, {
            weekday: 'short',
            day: '2-digit',
            month: '2-digit',
            hour: '2-digit',
            minute: '2-digit',
            hourCycle: 'h23',
            timeZone: knownZone(timezone),
        })
            .formatToParts(new Date(iso))
            .map((part) => [part.type, part.value]),
    );

    const date = locale === 'en' ? `${parts.month}/${parts.day}` : `${parts.day}/${parts.month}`;

    return `${parts.weekday.replace('.', '')} ${date} ${parts.hour}:${parts.minute}`;
}

/** `timezone` when this browser can format with it; otherwise `undefined`, the browser's own zone. */
export function knownZone(timezone: string): string | undefined {
    try {
        return timezone
            ? new Intl.DateTimeFormat(undefined, { timeZone: timezone }).resolvedOptions().timeZone
            : undefined;
    } catch {
        return undefined;
    }
}
