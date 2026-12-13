import { expect, test } from 'vite-plus/test';

import { statusLine } from '@/components/AgentMessage';
import { translate } from '@/lib/i18n';
import type { RunPayload } from '@/types/runs';

const queued = (wait_reason: RunPayload['wait_reason']) => ({ status: 'queued', wait_reason }) as RunPayload;

test('a queued Run of a busy conversation reads "a conversa está ocupada"', () => {
    expect(statusLine(queued('session_busy'), (key) => translate('pt-BR', key))).toBe(
        'Na fila — a conversa está ocupada',
    );
    expect(statusLine(queued('session_busy'), (key) => translate('en', key))).toBe('Queued — the conversation is busy');
});
