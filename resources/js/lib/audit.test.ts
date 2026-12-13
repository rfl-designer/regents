import { expect, test } from 'vite-plus/test';

import {
    auditChangeText,
    auditChangeTexts,
    auditChanges,
    auditQuery,
    auditSentence,
    auditSentenceParts,
    auditVia,
    cutText,
    valueText,
} from '@/lib/audit';
import { type Locale, type Params, translate } from '@/lib/i18n';
import type { AuditRow } from '@/types/audit';

const t = (locale: Locale) => (key: Parameters<typeof translate>[1], params?: Params) => translate(locale, key, params);

function row(fields: Partial<AuditRow> & Pick<AuditRow, 'subject_type' | 'action'>): AuditRow {
    return {
        id: 1,
        author: 'Ana',
        subject_name: 'nora',
        before: null,
        after: null,
        created_at: '2026-12-10T12:00:00Z',
        href: null,
        via: [],
        ...fields,
    };
}

test('a row reads as a sentence of its author, its action, its type and its name', () => {
    const created = row({ subject_type: 'agent', action: 'created' });

    expect(auditSentence(t('pt-BR'), created)).toBe('Ana criou Agent nora');
    expect(auditSentence(t('en'), created)).toBe('Ana created Agent nora');
});

test('a change through the maestro says so after the name, with each agent of the chain', () => {
    const through = row({ subject_type: 'agent', action: 'created', via: ['maestro', 'bela'] });

    expect(auditSentence(t('pt-BR'), through)).toBe('Ana criou Agent nora por meio de @maestro · @bela');
    expect(auditSentence(t('en'), through)).toBe('Ana created Agent nora via @maestro · @bela');
    // The page shows the chain apart from the linked sentence.
    expect(auditSentenceParts(t('pt-BR'), through).after).toBe('');
    expect(auditVia(t('pt-BR'), through)).toBe('por meio de @maestro · @bela');
});

test('the sentence splits around the name, so the name can be a link without changing the words', () => {
    const created = row({ subject_type: 'agent', action: 'created' });
    const { before, after } = auditSentenceParts(t('pt-BR'), created);

    expect(before).toBe('Ana criou Agent ');
    expect(after).toBe('');
    expect(`${before}${created.subject_name}${after}`).toBe(auditSentence(t('pt-BR'), created));
});

test('a budget change reads each value before and after, with the words of the language', () => {
    const budget = row({
        subject_type: 'agent_budget',
        action: 'updated',
        before: { budget_tokens: 50_000, budget_window: 'daily' },
        after: { budget_tokens: 200_000, budget_window: 'weekly' },
    });
    const texts = (locale: Locale) => auditChanges(budget).map((change) => auditChangeText(t(locale), locale, change));

    expect(texts('pt-BR')).toEqual([
        'Teto de tokens: 50.000 tokens → 200.000 tokens',
        'Janela do Budget: diário → semanal',
    ]);
    expect(texts('en')).toEqual(['Token ceiling: 50,000 tokens → 200,000 tokens', 'Budget window: daily → weekly']);
});

test('a pairing has no before, so each field shows only its value after', () => {
    const paired = row({
        subject_type: 'device',
        action: 'paired',
        subject_name: 'mac-da-ana',
        after: { name: 'mac-da-ana', state: 'online' },
    });

    expect(auditSentence(t('pt-BR'), paired)).toBe('Ana pareou Device mac-da-ana');
    expect(auditChanges(paired).map((change) => auditChangeText(t('pt-BR'), 'pt-BR', change))).toEqual([
        'Estado: online',
    ]);
});

test('a secret change says the name and shows no value, because the event has none', () => {
    const secret = row({ subject_type: 'agent_secret', action: 'value_changed', subject_name: 'VAULT_TOKEN' });

    expect(auditSentence(t('pt-BR'), secret)).toBe('Ana mudou o valor de AgentSecret VAULT_TOKEN');
    expect(auditChanges(secret)).toEqual([]);
});

test('a field that stays the same shows once, and a field that was empty reads as a dash', () => {
    const risk = row({
        subject_type: 'mcp_server',
        action: 'risk_changed',
        subject_name: 'github',
        before: { tool: 'get_issue', risk: null },
        after: { tool: 'get_issue', risk: 'approval' },
    });

    expect(auditChanges(risk).map((change) => auditChangeText(t('pt-BR'), 'pt-BR', change))).toEqual([
        'Ferramenta: get_issue',
        'Risco: — → pede aprovação',
    ]);
});

test('a row does not repeat what its sentence says: the name and the flag of its action', () => {
    const revoked = row({
        subject_type: 'invitation',
        action: 'revoked',
        subject_name: 'Member',
        before: { role: 'member', revoked: false },
        after: { role: 'member', revoked: true },
    });

    expect(auditSentence(t('en'), revoked)).toBe('Ana revoked Invitation Member');
    expect(auditChanges(revoked)).toEqual([]);
});

test('a new flag shows only when it is on, an empty field does not show, and a rename keeps both names', () => {
    const fields = (before: AuditRow['before'], after: AuditRow['after']) =>
        auditChanges(row({ subject_type: 'agent', action: 'updated', before, after })).map(({ field }) => field);

    expect(fields(null, { archived: false, default: true })).toEqual(['default']);
    expect(fields(null, { cron: '0 9 * * *', pause_reason: null })).toEqual(['cron']);
    expect(fields(null, { cli: 'claude', root: '' })).toEqual(['cli']);
    expect(fields({ name: 'lia' }, { name: 'nora' })).toEqual(['name']);
    expect(fields({ paused: true }, { paused: false })).toEqual(['paused']);
});

test('a deleted message says its channel and its date in the zone, and a hidden conversation says so', () => {
    const texts = (channel: string) =>
        auditChanges(
            row({
                subject_type: 'message',
                action: 'removed',
                before: { channel, sent_at: '2026-12-10T01:30:00Z' },
            }),
        ).map((change) => auditChangeText(t('pt-BR'), 'pt-BR', change, 'America/Sao_Paulo'));

    expect(texts('produto')).toEqual(['Channel: produto', 'Enviada em: 09/12/2026, 22:30']);
    expect(texts('regents:hidden')[0]).toBe('Channel: (oculto: só quem lê a conversa vê)');
});

test('a Routine of a conversation the reader does not read hides its name, and its changes still say what changed', () => {
    const hidden = 'regents:hidden';
    const edited = row({
        subject_type: 'routine',
        action: 'updated',
        subject_name: hidden,
        before: { instruction: hidden, cron: '0 9 * * *' },
        after: { instruction: hidden, cron: '0 8 * * *' },
    });
    const removed = row({
        subject_type: 'routine',
        action: 'removed',
        subject_name: hidden,
        before: { name: hidden, instruction: hidden },
    });

    expect(auditSentence(t('pt-BR'), edited)).toBe('Ana editou Routine (oculto: só quem lê a conversa vê)');
    expect(auditChanges(edited).map((change) => change.field)).toEqual(['instruction', 'cron']);
    expect(auditChanges(removed).map((change) => change.field)).toEqual(['instruction']);
});

test('a description is free text: the word of a choice reads as it was written', () => {
    expect(auditChangeText(t('pt-BR'), 'pt-BR', { field: 'description', after: 'admin' })).toBe('Descrição: admin');
    expect(auditChangeText(t('en'), 'en', { field: 'description', before: 'member', after: null })).toBe(
        'Description: member → —',
    );
});

test('a field the interface does not name shows its key, not a property of the object', () => {
    expect(valueText(t('pt-BR'), 'pt-BR', 'constructor', 'x')).toBe('x');
    expect(auditChangeText(t('pt-BR'), 'pt-BR', { field: 'nova_coisa', before: 1, after: 2 })).toBe(
        'nova_coisa: 1 → 2',
    );
});

test('a text over 160 characters loses its middle, so its start and its end read', () => {
    const { short, cut } = cutText(`início${'a'.repeat(200)}fim`);

    expect(cut).toBe(true);
    expect(short).toHaveLength(159);
    expect(short).toMatch(/^início.*…a*fim$/);
    expect(cutText('abc')).toEqual({ short: 'abc', cut: false });
});

test('a change that does not fit has one line for each value, and the new one is never cut away', () => {
    const texts = (after: string) =>
        auditChangeTexts(t('pt-BR'), 'pt-BR', { field: 'nova_coisa', before: 'a'.repeat(150), after });

    expect(texts('b'.repeat(150))).toEqual([
        `nova_coisa, antes: ${'a'.repeat(150)}`,
        `nova_coisa, depois: ${'b'.repeat(150)}`,
    ]);
    expect(auditChangeTexts(t('pt-BR'), 'pt-BR', { field: 'nova_coisa', before: 1, after: 2 })).toEqual([
        'nova_coisa: 1 → 2',
    ]);
});

test('a deleted Message reads as the Message of its author', () => {
    const removed = row({ subject_type: 'message', action: 'removed' });

    expect(auditSentence(t('pt-BR'), removed)).toBe('Ana apagou uma Message de nora');
});

test('the query of the audit keeps the filters and adds the page only past the first', () => {
    const filters = { subject: 'agent_budget', author: 7, after: '2026-12-01', before: null } as const;

    expect(auditQuery(filters, 2)).toBe('?subject=agent_budget&author=7&after=2026-12-01&page=2');
    expect(auditQuery({ subject: null, author: null, after: null, before: null }, 1)).toBe('');
});

test('a change of instructions has one line for each value even when short, and a short rename has one', () => {
    const texts = (field: string, before: string | null, after: string) =>
        auditChangeTexts(t('pt-BR'), 'pt-BR', { field, before, after });

    expect(texts('instructions', null, 'Revise.')).toEqual(['Instruções, antes: —', 'Instruções, depois: Revise.']);
    expect(texts('name', 'lia', 'nora')).toEqual(['Nome: lia → nora']);
    expect(auditChangeTexts(t('pt-BR'), 'pt-BR', { field: 'instructions', after: 'Revise.' })).toEqual([
        'Instruções: Revise.',
    ]);
});
