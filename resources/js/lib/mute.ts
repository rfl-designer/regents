import { formatDate, type Locale } from '@/lib/i18n';

const CLOCK: Intl.DateTimeFormatOptions = { hour: '2-digit', minute: '2-digit' };
const DAY: Intl.DateTimeFormatOptions = { weekday: 'short', day: '2-digit', month: '2-digit' };

/** "14:30" in the zone of the browser, with the day in front when the end is not today. */
export function untilLabel(iso: string, now: Date = new Date(), locale: Locale = 'pt-BR'): string {
    const end = new Date(iso);
    const sameDay = end.toDateString() === now.toDateString();

    return sameDay
        ? formatDate(locale, end, CLOCK)
        : `${formatDate(locale, end, DAY)} ${formatDate(locale, end, CLOCK)}`;
}
