import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test, vi } from 'vite-plus/test';

import ChannelRoots, { type ChannelRootRow } from '@/components/ChannelRoots';

vi.mock('@inertiajs/react', () => ({
    usePage: () => ({ props: { locale: 'pt-BR' } }),
    router: {},
}));

const row = (overrides: Partial<ChannelRootRow>): ChannelRootRow => ({
    device_id: 1,
    device_name: 'mac-da-ana',
    folders: ['/r'],
    root: null,
    outside: false,
    agents_outside: [],
    ...overrides,
});

const render = (rows: ChannelRootRow[]) => renderToStaticMarkup(<ChannelRoots url="/w/1/channels/2" rows={rows} />);

const count = (html: string, text: string) => html.split(text).length - 1;

const text = (html: string) => html.replace(/<[^>]+>/g, '');

test('a row without a folder says that each Agent uses its own root', () => {
    const html = render([row({})]);

    expect(html).toContain('mac-da-ana');
    expect(html).toContain('usa a raiz de cada Agent');
    expect(html).not.toContain('fora das pastas do DeviceGrant');
});

test('an outside folder shows as text with the warning and the Agents that use their own root', () => {
    const html = render([row({ root: '/work/x', outside: true, agents_outside: ['revisor', 'dev'] })]);

    expect(text(html)).toContain('/work/x');
    expect(html).toContain('<option value="" disabled="" selected="">Escolha uma pasta</option>');
    expect(html).toMatch(/<button type="button" disabled=""[^>]*>Salvar<\/button>/);
    expect(html).toContain('fora das pastas do DeviceGrant: os Agents usam a própria raiz');
    expect(html).toContain('revisor usa a própria raiz');
    expect(html).toContain('dev usa a própria raiz');
    expect(html).not.toContain('usa a raiz de cada Agent');
});

test('a folder inside the grant starts the picker on its folder and subfolder', () => {
    const html = render([row({ folders: ['/r', '/r/api'], root: '/r/api/src' })]);

    expect(html).toContain('<option value="/r/api" selected="">');
    expect(html).toContain('value="src"');
});

test('the git note shows once, whatever the number of rows', () => {
    const html = render([row({}), row({ device_id: 2, device_name: 'notebook' })]);

    expect(count(html, 'As Tasks só ganham worktree quando a pasta é um repositório git com origin.')).toBe(1);
});

test('without a Device the section says where the folders come from', () => {
    const html = render([]);

    expect(html).toContain('Nenhuma Device tem DeviceGrant neste Workspace.');
    expect(count(render([row({})]), 'Nenhuma Device tem DeviceGrant')).toBe(0);
});

test('a long folder shows its end in the picker and breaks only after a slash', () => {
    const html = render([row({ folders: ['/Users/ana/Projects/regents'], root: '/Users/ana/Projects/regents/api' })]);

    expect(html).toContain('>…/Projects/regents</option>');
    expect(html).toContain('/<wbr/><span class="inline-block max-w-full truncate align-bottom">api</span>');
});
