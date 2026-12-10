const CLOCK = new Intl.DateTimeFormat('pt-BR', { hour: '2-digit', minute: '2-digit' });
const DAY = new Intl.DateTimeFormat('pt-BR', { weekday: 'short', day: '2-digit', month: '2-digit' });

/** "14:30" in the zone of the browser, with the day in front when the end is not today. */
export function untilLabel(iso: string, now: Date = new Date()): string {
    const end = new Date(iso);
    const sameDay = end.toDateString() === now.toDateString();

    return sameDay ? CLOCK.format(end) : `${DAY.format(end)} ${CLOCK.format(end)}`;
}
