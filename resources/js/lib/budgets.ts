import { knownZone } from '@/lib/routines';
import { type Locale, translate } from '@/lib/i18n';
import type { BudgetWindow } from '@/types/budgets';

/** "at 00:00" for a daily window; a weekly or monthly one also says the day: "on Dec 14 at 00:00". In the zone of the `Workspace`. */
export function resetsWhen(window: BudgetWindow, iso: string, timezone: string, locale: Locale): string {
    const at = new Date(iso);
    const zone = knownZone(timezone);
    const time = new Intl.DateTimeFormat(locale, { timeStyle: 'short', hourCycle: 'h23', timeZone: zone }).format(at);
    if (window === 'daily') {
        return translate(locale, 'budget.resets_daily', { time });
    }
    const date = new Intl.DateTimeFormat(locale, {
        day: 'numeric',
        month: locale === 'en' ? 'short' : '2-digit',
        timeZone: zone,
    }).format(at);

    return translate(locale, 'budget.resets_dated', { date, time });
}
