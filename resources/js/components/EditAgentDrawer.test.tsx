import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test, vi } from 'vite-plus/test';

import { EditForm } from '@/components/EditAgentDrawer';

vi.mock('@inertiajs/react', () => ({
    usePage: () => ({ props: { locale: 'pt-BR' } }),
    useForm: (initial: object) => ({ data: initial, errors: {}, processing: false }),
    router: {},
    Link: 'a',
}));

function render(isMaestro: boolean) {
    return renderToStaticMarkup(
        <EditForm
            workspaceId={1}
            agent={{
                id: 7,
                name: isMaestro ? 'maestro' : 'nora',
                description: 'Chief of Staff',
                cli: 'claude',
                model: null,
                kit: isMaestro
                    ? { shape: 'maestro', color: 'pink', eyes: 'grain' }
                    : { shape: 'square', color: 'pink', eyes: 'grain' },
                root: '/work',
                autonomy: 'supervised',
                autonomy_cap: 'edits_allowed',
                is_maestro: isMaestro,
            }}
            folders={['/work']}
            inventory={null}
            usedKits={[]}
            onDone={() => {}}
        />,
    );
}

test('the drawer of the maestro has no name, description or kit field', () => {
    const html = render(true);

    expect(html).not.toContain('name="name"');
    expect(html).not.toContain('name="description"');
    expect(html).not.toContain('Kit Aro');
    expect(html).toContain('name="model"');
});

test('the drawer of another agent keeps the name, description and kit fields', () => {
    const html = render(false);

    expect(html).toContain('name="name"');
    expect(html).toContain('name="description"');
    expect(html).toContain('Kit Aro');
});
