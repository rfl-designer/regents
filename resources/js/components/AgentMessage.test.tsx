import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test, vi } from 'vite-plus/test';

import { offersFolder, statusLine, WorkGroup } from '@/components/AgentMessage';
import { translate } from '@/lib/i18n';
import type { ProjectedPart, RunPayload } from '@/types/runs';

vi.mock('@inertiajs/react', () => ({
    usePage: () => ({ props: { locale: 'pt-BR' }, url: '/' }),
    Link: 'a',
    router: {},
    useHttp: () => ({}),
}));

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

const step = (file_path: string, state: 'completed' | 'running' | 'failed' = 'completed'): ProjectedPart => ({
    type: 'tool',
    name: 'Read',
    input: { file_path },
    state,
    output: null,
    open: state === 'running',
});
const plan: ProjectedPart = {
    type: 'plan',
    items: [
        { text: 'Ler', state: 'completed' },
        { text: 'Editar', state: 'in_progress' },
    ],
    open: false,
};

test('the work of a reply reads as one closed line, with its failures and its plan', () => {
    const parts = [step('src/a.ts'), step('src/b.ts', 'failed'), plan];
    const html = renderToStaticMarkup(
        <WorkGroup parts={parts} indexes={[0, 1, 2]} active={false} stopped={false} approvals={[]} />,
    );

    expect(html).toContain('aria-expanded="false"');
    expect(html).toContain('Leu 2 arquivos');
    expect(html).toContain('1 falhou');
    expect(html).toContain('plano 1/2');
    expect(html).not.toContain('a.ts');
});

test('while the Run works, the line shows the current step', () => {
    const parts = [step('src/a.ts'), step('resources/css/app.css', 'running')];
    const html = renderToStaticMarkup(
        <WorkGroup parts={parts} indexes={[0, 1]} active stopped={false} approvals={[]} />,
    );

    expect(html).toContain('Leitura');
    expect(html).toContain('app.css');
    expect(html).not.toContain('Leu 2 arquivos');
});

test('a Run that a Member stopped has no failed tools: they were cut', () => {
    const html = renderToStaticMarkup(
        <WorkGroup parts={[step('src/a.ts', 'failed')]} indexes={[0]} active={false} stopped approvals={[]} />,
    );

    expect(html).not.toContain('falhou');
});
