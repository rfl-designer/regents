import { expect, test } from 'vite-plus/test';

import { formatDate, type Key, type Params, translate, type Translate } from '@/lib/i18n';
import {
    briefError,
    budgetNoticeAgent,
    isMaestroUnboundNotice,
    clockOf,
    elapsed,
    groupParts,
    lastPlan,
    latestRun,
    refusalOf,
    retriesOf,
    retryEnding,
    workSummary,
} from '@/lib/runs';
import type { MessagePayload } from '@/types/messages';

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

test('the message of the footer ends at its sentence, not in the middle of the next one', () => {
    expect(briefError('O processo do CLI saiu com código 1. Veja o fim do stderr.')).toBe(
        'O processo do CLI saiu com código 1.',
    );
    expect(briefError('código 1 · apiKeyHelper falhou')).toBe('código 1');
    expect(briefError('leia config.toml antes')).toBe('leia config.toml antes');
});

test('an error with no text gives no message', () => {
    expect(briefError(null)).toBeNull();
    expect(briefError('   \n  ')).toBeNull();
});

test('a refused retry says why, in the words of the server', () => {
    const refused = { response: { data: JSON.stringify({ error: '@nora está pausado.' }) } };

    expect(refusalOf(refused, 'fallback')).toEqual({ text: '@nora está pausado.', budget: false });
});

test('a refusal without a reason in its body gets the fallback', () => {
    const fallback = { text: 'fallback', budget: false };

    expect(refusalOf(new Error('network down'), 'fallback')).toEqual(fallback);
    expect(refusalOf({ response: { data: '<html>' } }, 'fallback')).toEqual(fallback);
});

test('a refusal for the Budget says so, and the screen can lead to the adjustment', () => {
    const refused = { response: { data: JSON.stringify({ error: 'Budget esgotado.', budget_exhausted: true }) } };

    expect(refusalOf(refused, 'fallback')).toEqual({ text: 'Budget esgotado.', budget: true });
});

test('a Run points to its last retry, and a deleted reply does not count', () => {
    const reply = (id: number, retry_of_id: number | null, deleted_at: string | null = null) =>
        ({ id, deleted_at, run: { id, retry_of_id } }) as MessagePayload;
    const retries = retriesOf([reply(1, null), reply(2, 1), reply(3, 1), reply(4, 2, '2026-12-10T12:00:00Z')]);

    expect(retries.get(1)?.id).toBe(3);
    expect(retries.has(2)).toBe(false);
});

test('a retry of a retry counts for the first Run too', () => {
    const reply = (id: number, retry_of_id: number | null) => ({ id, run: { id, retry_of_id } }) as MessagePayload;
    const retries = retriesOf([reply(1, null), reply(2, 1), reply(3, null), reply(4, 2)]);

    expect(retries.get(1)?.id).toBe(4);
    expect(retries.get(2)?.id).toBe(4);
    expect(retries.has(3)).toBe(false);
});

test('the end of a retry is told by its own status, and a live retry has no end', () => {
    const t: Translate = (key, params) => [key, params?.when].join(' ');

    expect(retryEnding(t, 'completed', '20:28')).toBe('run.retry_completed 20:28');
    expect(retryEnding(t, 'failed', '20:28')).toBe('run.retry_ended_failed 20:28');
    expect(retryEnding(t, 'interrupted', '20:28')).toBe('run.retry_ended_interrupted 20:28');
    expect(retryEnding(t, 'stopped', '20:28')).toBe('run.retry_ended_stopped 20:28');
    expect(retryEnding(t, 'queued', '')).toBeNull();
    expect(retryEnding(t, 'running', '')).toBeNull();
});

test('the clock of a request has its date only on another day', () => {
    const format = (moment: string, options: Intl.DateTimeFormatOptions) =>
        formatDate('pt-BR', moment, { ...options, timeZone: 'America/Sao_Paulo' });

    expect(clockOf(format, '2026-12-10T14:03:00Z', '2026-12-10T15:00:00Z')).toBe('11:03');
    expect(clockOf(format, '2026-12-09T14:03:00Z', '2026-12-10T15:00:00Z')).toBe('09/12, 11:03');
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

test('the Run tab of a Task follows the newest Run, and a deleted reply or a Message of a person does not count', () => {
    const message = (id: number, run: boolean, deleted_at: string | null = null) =>
        ({ id, deleted_at, run: run ? { id } : null }) as MessagePayload;

    expect(latestRun([message(1, true), message(2, true), message(3, false)])?.id).toBe(2);
    expect(latestRun([message(1, true), message(2, true, '2026-12-11T12:00:00Z')])?.id).toBe(1);
    expect(latestRun([message(1, false)])).toBeUndefined();
});

test('the time of a running Run counts minutes and seconds from its start', () => {
    const start = '2026-12-11T12:00:00Z';

    expect(elapsed(start, Date.parse('2026-12-11T12:02:14Z'))).toBe('2:14');
    expect(elapsed(start, Date.parse('2026-12-11T12:00:05Z'))).toBe('0:05');
    expect(elapsed(start, Date.parse('2026-12-11T11:59:58Z'))).toBe('0:00');
    expect(elapsed(start, Date.parse('2026-12-11T13:02:14Z'))).toBe('1:02:14');
});

test('the notice of the maestro without a Device is known in pt and in en', () => {
    expect(isMaestroUnboundNotice('Um Owner ou Admin precisa ligar o maestro a um Device.')).toBe(true);
    expect(isMaestroUnboundNotice('An Owner or Admin needs to bind the maestro to a Device.')).toBe(true);
    expect(isMaestroUnboundNotice('Ana entrou no canal.')).toBe(false);
});

const read = (file_path: string) => ({
    type: 'tool' as const,
    name: 'Read',
    input: { file_path },
    state: 'completed' as const,
    output: null,
});
const tool = (name: string, input: unknown = {}) => ({
    type: 'tool' as const,
    name,
    input,
    state: 'completed' as const,
    output: null,
});
const say = (text: string) => ({ type: 'text' as const, text });
const think = { type: 'reasoning' as const, text: 'Preciso ler o componente.' };

test('the work between two texts is one segment, in the order of the parts', () => {
    expect(groupParts([think, read('a.ts'), tool('Bash'), say('Li.'), read('b.ts'), say('Pronto.')])).toEqual([
        { type: 'work', indexes: [0, 1, 2] },
        { type: 'text', index: 3 },
        { type: 'work', indexes: [4] },
        { type: 'text', index: 5 },
    ]);
});

test('an empty text and an unknown part do not cut the work', () => {
    expect(groupParts([read('a.ts'), say('  '), { type: 'unknown' }, read('b.ts')])).toEqual([
        { type: 'work', indexes: [0, 3] },
    ]);
});

test('the summary counts a file read twice once, and joins the work with "e"', () => {
    const t = (key: Key, params?: Params) => translate('pt-BR', key, params);
    const parts = [
        think,
        read('a.ts'),
        read('a.ts'),
        read('b.ts'),
        tool('Grep'),
        tool('Edit', { file_path: 'a.ts' }),
        tool('Bash'),
    ];

    expect(workSummary(parts, 'pt-BR', t)).toBe(
        'Pensou, leu 2 arquivos, fez 1 busca, editou 1 arquivo e rodou 1 comando',
    );
});

test('a tool that none of the 4 kinds names counts as a tool', () => {
    const t = (key: Key, params?: Params) => translate('en', key, params);

    expect(workSummary([tool('mcp__regents__wiki_read'), tool('mcp__github__create_issue')], 'en', t)).toBe(
        'Used 2 tools',
    );
});

test('a segment with only a plan says the plan changed, and the last plan is the one that counts', () => {
    const t = (key: Key, params?: Params) => translate('pt-BR', key, params);
    const first = { type: 'plan' as const, items: [{ text: 'Ler', state: 'in_progress' as const }] };
    const second = { type: 'plan' as const, items: [{ text: 'Ler', state: 'completed' as const }] };

    expect(workSummary([first, second], 'pt-BR', t)).toBe('Atualizou o plano');
    expect(lastPlan([first, read('a.ts'), second])).toEqual(second.items);
});
