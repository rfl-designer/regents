import { expect, test } from 'vite-plus/test';

import { untilLabel } from '@/lib/mute';

const now = new Date(2026, 11, 9, 10, 0);

test('the end today shows only the hour', () => {
    expect(untilLabel(new Date(2026, 11, 9, 14, 30).toISOString(), now)).toBe('14:30');
});

test('the end on another day puts the day in front', () => {
    expect(untilLabel(new Date(2026, 11, 10, 8, 0).toISOString(), now)).toMatch(/10\/12.* 08:00$/);
});

test('the day in front follows the language', () => {
    expect(untilLabel(new Date(2026, 11, 10, 8, 0).toISOString(), now, 'en')).toMatch(/Thu.*12\/10.*08:00 AM$/);
});
