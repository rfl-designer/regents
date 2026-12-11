import { expect, test } from 'vite-plus/test';

import { durationSeconds, runDetailsText } from '@/lib/runDetails';
import type { RunDetails } from '@/types/runs';

const failed: RunDetails = {
    id: 171,
    trigger: 'message',
    agent_name: 'nora',
    device_name: 'mac-da-ana',
    cli: 'claude',
    model: 'claude-haiku-5-5',
    status: 'failed',
    cause: null,
    error: 'token vencido',
    stderr: 'apiKeyHelper falhou: token vencido',
    exit_code: 1,
    tokens: { input: 1200, cache_write: 300, cache_read: 50, output: 40 },
    triggered_at: '2026-12-10T14:03:00Z',
    started_at: '2026-12-10T14:03:02Z',
    finished_at: '2026-12-10T14:03:12Z',
    retry_block: null,
    last_retry: null,
};

const SAO_PAULO = 'America/Sao_Paulo';

test('the copy is the panel in plain text, with the end of the stderr in a code block', () => {
    expect(runDetailsText('pt-BR', failed, SAO_PAULO)).toBe(
        [
            'Status: Falhou',
            'Gatilho: Message',
            'Agent: nora',
            'Device: mac-da-ana',
            'CLI: claude',
            'Modelo: claude-haiku-5-5',
            'Disparado: 10/12/2026, 11:03:00',
            'Início: 10/12/2026, 11:03:02',
            'Fim: 10/12/2026, 11:03:12',
            'Duração: 10 s',
            'Código de saída: 1',
            'Entrada: 1.200',
            'Escrita no cache: 300',
            'Leitura do cache: 50',
            'Saída: 40',
            'Erro: token vencido',
            'Fim do stderr:',
            '```',
            'apiKeyHelper falhou: token vencido',
            '```',
        ].join('\n'),
    );
});

test('the copy has the labels of the English panel', () => {
    const lines = runDetailsText('en', failed, 'UTC').split('\n');

    expect(lines).toContain('Status: Failed');
    expect(lines).toContain('Trigger: Message');
    expect(lines).toContain('Duration: 10 s');
    expect(lines).toContain('Exit code: 1');
    expect(lines).toContain('Error: token vencido');
    expect(lines).toContain('End of stderr:');
});

test('a value the run does not have reads as a dash, and an empty stderr says so', () => {
    const bare: RunDetails = {
        ...failed,
        model: null,
        error: null,
        stderr: null,
        exit_code: null,
        started_at: null,
        finished_at: null,
    };
    const lines = runDetailsText('pt-BR', bare, SAO_PAULO).split('\n');

    expect(lines).toContain('Modelo: —');
    expect(lines).toContain('Início: —');
    expect(lines).toContain('Fim: —');
    expect(lines).toContain('Duração: —');
    expect(lines).toContain('Código de saída: —');
    expect(lines).toContain('Erro: —');
    expect(lines).toContain('Fim do stderr: sem stderr');
    expect(lines).not.toContain('```');
});

test('a stderr that holds a fence gets a longer fence, so the block does not close early', () => {
    const fenced: RunDetails = { ...failed, stderr: 'saída com ``` dentro' };
    const lines = runDetailsText('pt-BR', fenced, SAO_PAULO).split('\n');

    expect(lines.slice(-3)).toEqual(['````', 'saída com ``` dentro', '````']);
});

test('the duration is the difference of the two clocks that the panel shows', () => {
    expect(durationSeconds({ started_at: '2026-12-10T14:03:02.900Z', finished_at: '2026-12-10T14:03:12.100Z' })).toBe(
        10,
    );
});
