import { expect, test } from 'vite-plus/test';

import { offersFolder, statusLine } from '@/components/AgentMessage';
import { translate } from '@/lib/i18n';
import type { RunPayload } from '@/types/runs';

const queued = (wait_reason: RunPayload['wait_reason']) => ({ status: 'queued', wait_reason }) as RunPayload;

test('a queued Run of a busy conversation reads "a conversa está ocupada"', () => {
    expect(statusLine(queued('session_busy'), (key) => translate('pt-BR', key))).toBe(
        'Na fila — a conversa está ocupada',
    );
    expect(statusLine(queued('session_busy'), (key) => translate('en', key))).toBe('Queued — the conversation is busy');
});

test('a queued Run held by the grant cap reads "aguardando vaga no Device"', () => {
    expect(statusLine(queued('cap_reached'), (key) => translate('pt-BR', key))).toBe(
        'Na fila — aguardando vaga no Device',
    );
    expect(statusLine(queued('cap_reached'), (key) => translate('en', key))).toBe(
        'Queued — waiting for a slot on the Device',
    );
});

test('only a Run that waits for its folder offers the Pastas popover, and only to who sees it', () => {
    const none = [{ root: null, outside: false }];
    expect(offersFolder(queued('root_busy'), none)).toBe(true);
    expect(offersFolder(queued('root_busy'), [{ root: '/r/x', outside: true }])).toBe(true);
    expect(offersFolder(queued('root_busy'), null)).toBe(false);
    expect(offersFolder(queued('root_busy'), undefined)).toBe(false);
    expect(offersFolder(queued('session_busy'), none)).toBe(false);
    expect(offersFolder({ status: 'running', wait_reason: 'root_busy' } as RunPayload, none)).toBe(false);
});

test('a Channel whose folder is in force offers nothing: its Agents wait for each other there', () => {
    expect(offersFolder(queued('root_busy'), [{ root: '/r/x', outside: false }])).toBe(false);
});
