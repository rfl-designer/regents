import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test, vi } from 'vite-plus/test';

import { AgentForm } from '@/components/NewAgentDrawer';

const page = vi.hoisted(() => ({ instructions: '' }));

vi.mock('@inertiajs/react', () => ({
    usePage: () => ({ props: { locale: 'pt-BR' } }),
    useForm: (initial: object) => ({
        data: { ...initial, name: 'nora', instructions: page.instructions },
        errors: {},
        processing: false,
    }),
    useHttp: () => ({ processing: false }),
    router: {},
    Link: 'a',
}));

const ready = { installed: true, version: '2.0.1', logged_in: true };

function render(instructions: string) {
    page.instructions = instructions;

    return renderToStaticMarkup(
        <AgentForm
            workspaceId={1}
            onCancel={() => {}}
            onCreated={() => {}}
            data={{
                form_id: 'abc',
                suggested_kit: { shape: 'square', color: 'pink', eyes: 'grain' },
                used_kits: [],
                default_channel: null,
                instructions_limit: 8192,
                grants: [
                    {
                        id: 1,
                        owner_name: 'Ana',
                        folders: ['/srv/api'],
                        autonomy_cap: 'edits_allowed',
                        device: { id: 1, name: 'mac', state: 'online' },
                        inventory: { claude: ready, codex: ready, agy: ready, mcp_servers: [] },
                    },
                ],
            }}
        />,
    );
}

const createButton = (html: string) => /<button type="submit"[^>]*>/.exec(html)?.[0];

test('the create button is free with 8192 bytes of instructions and blocked with 8193', () => {
    const whole = 'é'.repeat(4096);

    const fits = render(`  ${whole}\n`);
    const over = render(`${whole}a`);

    expect(createButton(fits)).not.toContain('disabled=""');
    expect(fits).toContain('8.192 de 8.192 bytes');
    expect(createButton(over)).toContain('disabled=""');
    expect(over).toContain('8.193 de 8.192 bytes');
});
