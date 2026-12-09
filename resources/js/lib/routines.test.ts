import { expect, test } from 'vite-plus/test';

import { cronOf, knownZone, presetOf, relativeIn, whenIn } from '@/lib/routines';

test('presets build the cron of the server', () => {
    expect(cronOf('hourly', '09:00', '')).toBe('0 * * * *');
    expect(cronOf('daily', '09:05', '')).toBe('5 9 * * *');
    expect(cronOf('weekdays', '18:30', '')).toBe('30 18 * * 1-5');
    expect(cronOf('weekly', '07:00', '')).toBe('0 7 * * 1');
    expect(cronOf('advanced', '09:00', '*/20 * * * *')).toBe('*/20 * * * *');
});

test('a cron turns back into its preset and time', () => {
    expect(presetOf('0 * * * *')).toEqual({ preset: 'hourly', time: '09:00' });
    expect(presetOf('5 9 * * *')).toEqual({ preset: 'daily', time: '09:05' });
    expect(presetOf('30 18 * * 1-5')).toEqual({ preset: 'weekdays', time: '18:30' });
    expect(presetOf('0 7 * * 1')).toEqual({ preset: 'weekly', time: '07:00' });
    expect(presetOf('*/20 * * * *')).toEqual({ preset: 'advanced', time: '09:00' });
    expect(presetOf('0 25 * * *').preset).toBe('advanced');
});

test('the next hour is relative in pt-BR', () => {
    const now = new Date('2026-12-08T10:00:00Z');
    expect(relativeIn('2026-12-08T12:00:30Z', now)).toBe('em 2 h');
    expect(relativeIn('2026-12-08T10:15:00Z', now)).toBe('em 15 min');
    expect(relativeIn('2026-12-08T10:00:20Z', now)).toBe('em menos de 1 min');
    expect(relativeIn('2026-12-08T09:59:00Z', now)).toBe('agora');
    expect(relativeIn('2026-12-11T10:00:00Z', now)).toBe('em 3 d');
});

test('a zone the browser does not know falls back to the browser zone', () => {
    expect(knownZone('America/Sao_Paulo')).toBe('America/Sao_Paulo');
    expect(knownZone('Etc/Unknown')).toBeUndefined();
    expect(knownZone('')).toBeUndefined();
});

test('a moment of the schedule says the weekday, the day and the hour in the Workspace zone', () => {
    expect(whenIn('2026-12-14T12:00:00Z', 'America/Sao_Paulo')).toBe('seg 14/12 09:00');
});
