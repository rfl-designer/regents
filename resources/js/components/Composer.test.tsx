import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test, vi } from 'vite-plus/test';

import Composer from '@/components/Composer';

vi.mock('@inertiajs/react', () => ({
    usePage: () => ({ props: { locale: 'pt-BR' }, url: '/' }),
    Link: 'a',
    router: {},
    useHttp: () => ({}),
}));

test('a long placeholder stays on one line and ends with "…"', () => {
    const placeholder = 'Mensagem para #canal-com-um-nome-muito-longo-para-o-truncamento';
    const html = renderToStaticMarkup(
        <Composer draftKey="regents:draft:test" placeholder={placeholder} agents={[]} onSend={() => {}} />,
    );

    expect(html).not.toContain('placeholder=');
    expect(html).toContain(`aria-label="${placeholder}"`);
    expect(html).toMatch(new RegExp(`<span aria-hidden="true" class="[^"]*\\btruncate\\b[^"]*">${placeholder}</span>`));
});
