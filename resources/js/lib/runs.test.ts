import { expect, test } from 'vite-plus/test';

import { briefError, budgetNoticeAgent, refusalOf } from '@/lib/runs';

test('the message of the footer is the first line of the error', () => {
    expect(briefError('apiKeyHelper falhou: token vencido\n    at helper.js:3')).toBe(
        'apiKeyHelper falhou: token vencido',
    );
});

test('a long first line is cut at 140 characters, the ellipsis included', () => {
    const cut = briefError('x'.repeat(300));

    expect(cut).toBe(`${'x'.repeat(139)}…`);
    expect(cut?.length).toBe(140);
});

test('an error with no text gives no message', () => {
    expect(briefError(null)).toBeNull();
    expect(briefError('   \n  ')).toBeNull();
});

test('a refused retry says why, in the words of the server', () => {
    const refused = { response: { data: JSON.stringify({ error: '@nora está pausado.' }) } };

    expect(refusalOf(refused, 'fallback')).toBe('@nora está pausado.');
});

test('a refusal without a reason in its body gets the fallback', () => {
    expect(refusalOf(new Error('network down'), 'fallback')).toBe('fallback');
    expect(refusalOf({ response: { data: '<html>' } }, 'fallback')).toBe('fallback');
});

test('a Budget notice names its Agent, in pt and in en', () => {
    expect(budgetNoticeAgent('@nora não rodou: Budget diário esgotado (122.855 / 100.000) · volta às 00:00')).toBe(
        'nora',
    );
    expect(
        budgetNoticeAgent('@nora did not run: daily Device Budget exhausted (12,400 / 12,000) · back at 08:00'),
    ).toBe('nora');
});

test('another notice names no Agent', () => {
    expect(budgetNoticeAgent('@nora não rodou: o acesso do Device foi revogado (Routine diária)')).toBeNull();
    expect(budgetNoticeAgent('Ana entrou no canal.')).toBeNull();
});
