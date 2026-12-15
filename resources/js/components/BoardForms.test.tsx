import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test, vi } from 'vite-plus/test';

import { StyleSelect } from '@/components/BoardForms';

vi.mock('@inertiajs/react', () => ({
    usePage: () => ({ props: { locale: 'pt-BR' } }),
    Link: 'a',
    router: {},
    useForm: () => ({}),
}));

test('the select of the style offers alinhar and desbravar, with the value chosen', () => {
    const html = renderToStaticMarkup(<StyleSelect value="alinhar" onChange={() => {}} />);

    const options = [...html.matchAll(/<option value="([^"]+)"( selected="")?[^>]*>([^<]*)<\/option>/g)].map(
        (match) => [match[1], match[3], Boolean(match[2])],
    );
    expect(options).toEqual([
        ['alinhar', 'alinhar', true],
        ['desbravar', 'desbravar', false],
    ]);
});
