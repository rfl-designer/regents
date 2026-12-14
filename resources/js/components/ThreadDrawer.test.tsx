import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test, vi } from 'vite-plus/test';

import ThreadDrawer, { type ThreadData } from '@/components/ThreadDrawer';
import type { MessagePayload } from '@/types/messages';

vi.mock('@inertiajs/react', () => ({
    usePage: () => ({
        props: { locale: 'pt-BR', shell: { workspace: { id: 1 }, member: { id: 2, name: 'Rafael' } } },
        url: '/',
    }),
    Link: 'a',
    router: {},
    useHttp: () => ({}),
}));

const parent = {
    id: 9,
    channel_id: 3,
    sequence: 1,
    author: { type: 'member', member_id: 2, name: 'Rafael' },
    body: 'Mensagem de origem',
    attachments: [],
    client_id: null,
    created_at: '2026-12-14T02:00:00Z',
    edited_at: null,
    deleted_at: null,
    run: null,
    parts: null,
    last_event_sequence: null,
    approvals: null,
    conversation: { thread_parent_message_id: null },
    thread: null,
} as unknown as MessagePayload;

const thread: ThreadData = {
    parent,
    id: null,
    agent_ids: [],
    messages: [],
    has_older: false,
    read_marker: null,
    notification_level: null,
};

function render(page: boolean) {
    return renderToStaticMarkup(
        <ThreadDrawer
            thread={thread}
            rootUrl="/workspaces/1/channels/3"
            rootLabel="#geral"
            closedNotice={null}
            agents={[]}
            members={[]}
            composer={null}
            pausedNotice={null}
            page={page}
            onPage={() => {}}
            onClose={() => {}}
        />,
    );
}

test('the drawer of a Thread offers to open it as a page', () => {
    const html = render(false);

    expect(html).toContain('<dialog');
    expect(html).toContain('<h2 id="thread-title"');
    expect(html).toContain('aria-label="Abrir a Thread em página"');
});

test('the page of a Thread has its own title and offers to go back to the drawer', () => {
    const html = render(true);

    expect(html).not.toContain('<dialog');
    expect(html).toContain('<h1 id="thread-title"');
    expect(html).toContain('aria-label="Voltar ao painel"');
});
