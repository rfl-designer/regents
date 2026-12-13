import { expect, test } from 'vite-plus/test';

import { dictionaries } from '@/lib/dictionary';
import { formatDate, formatNumber, localeOf, translate } from '@/lib/i18n';

test('a text takes its values in the language that was asked', () => {
    expect(translate('pt-BR', 'composer.remove', { name: 'print.png' })).toBe('Remover print.png');
    expect(translate('en', 'composer.remove', { name: 'print.png' })).toBe('Remove print.png');
    expect(translate('en', 'shell.workspace_menu', { name: 'Orquestra' })).toBe('Orquestra menu');
});

test('a value that was not given stays visible, so the screen shows the mistake', () => {
    expect(translate('en', 'composer.remove')).toBe('Remove {name}');
});

test('a number value shows grouped as the language groups it', () => {
    expect(translate('pt-BR', 'shell.see_all', { count: 12400 })).toBe('Ver todos (12.400)');
    expect(translate('en', 'shell.see_all', { count: 12400 })).toBe('See all (12,400)');
});

test('a text of two forms takes the form that the count asks for in that language', () => {
    expect(translate('pt-BR', 'dnd.mentions', { count: 1 })).toBe('1 menção');
    expect(translate('pt-BR', 'dnd.mentions', { count: 3 })).toBe('3 menções');
    expect(translate('en', 'dnd.mentions', { count: 1 })).toBe('1 mention');
    expect(translate('en', 'dnd.mentions', { count: 0 })).toBe('0 mentions');
    expect(translate('pt-BR', 'devices.run_cap_line', { count: 1 })).toBe('Até 1 Run simultânea');
    expect(translate('en', 'devices.run_cap_line', { count: 3 })).toBe('Up to 3 simultaneous Runs');
});

test('the dates and the numbers follow the language', () => {
    expect(formatNumber('pt-BR', 1234.5)).toBe('1.234,5');
    expect(formatNumber('en', 1234.5)).toBe('1,234.5');
    const moment = '2026-12-10T15:30:00Z';
    const options = { dateStyle: 'short', timeStyle: 'short', timeZone: 'UTC' } as const;

    expect(formatDate('pt-BR', moment, options)).toBe('10/12/2026, 15:30');
    expect(formatDate('en', moment, options)).toBe('12/10/26, 3:30 PM');
});

test('a language the interface does not speak reads as Portuguese', () => {
    expect(localeOf('en')).toBe('en');
    expect(localeOf('fr')).toBe('pt-BR');
    expect(localeOf(undefined)).toBe('pt-BR');
});

test('every key of Portuguese has an English text with the same values and forms', () => {
    const placeholders = (text: string) => [...text.matchAll(/\{(\w+)\}/g)].map((match) => match[1]).sort();
    const ptBR = dictionaries['pt-BR'];
    const en = dictionaries.en;

    for (const key of Object.keys(ptBR) as (keyof typeof ptBR)[]) {
        expect(en[key], key).toBeTruthy();
        expect(placeholders(en[key]), key).toEqual(placeholders(ptBR[key]));
        expect(en[key].split('|').length, key).toBe(ptBR[key].split('|').length);
    }
    expect(Object.keys(en).length).toBe(Object.keys(ptBR).length);
});

test('each text takes the same values and has the same forms in both languages', () => {
    const shape = (text: string) => ({
        values: [...new Set(text.match(/\{\w+\}/g) ?? [])].sort(),
        forms: text.split('|').length,
    });

    for (const [key, text] of Object.entries(dictionaries['pt-BR'])) {
        expect(shape(dictionaries.en[key as keyof typeof dictionaries.en]), key).toEqual(shape(text));
    }
});
