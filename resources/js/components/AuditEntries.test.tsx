import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test, vi } from 'vite-plus/test';

import AuditEntries from '@/components/AuditEntries';

vi.mock('@inertiajs/react', () => ({
    usePage: () => ({ props: { locale: 'pt-BR' } }),
    Link: 'a',
}));

function render(instructions: string) {
    return renderToStaticMarkup(
        <AuditEntries
            timeZone="UTC"
            rows={[
                {
                    id: 1,
                    author: 'Ana',
                    subject_type: 'agent',
                    action: 'updated',
                    subject_name: 'nora',
                    before: { instructions: null },
                    after: { instructions },
                    created_at: '2026-12-10T12:00:00Z',
                    href: null,
                    via: [],
                },
            ]}
        />,
    );
}

test('a short text of several lines keeps its line breaks', () => {
    expect(render('Revise os PRs.\n\n- Responda curto.')).toMatch(
        /<p class="[^"]*whitespace-pre-wrap[^"]*"><span class="block select-none">Instruções, depois: <\/span>Revise os PRs\.\n\n- Responda curto\.<\/p>/,
    );
});

test('a long text reads cut and closed, without the line breaks', () => {
    const html = render(`início\n${'a'.repeat(200)}\nfim`);

    expect(html).toContain('Ver tudo');
    // The short "antes" line keeps the class; the cut "depois" line does not.
    expect(html).not.toMatch(/<p class="[^"]*whitespace-pre-wrap[^"]*">(<span[^>]*>)?Instruções, depois/);
});
