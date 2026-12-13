import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test, vi } from 'vite-plus/test';

import { RunCapField, runCapBody } from '@/components/NewGrant';

vi.mock('@inertiajs/react', () => ({
    usePage: () => ({ props: { locale: 'en' } }),
    Link: 'a',
    useForm: () => ({}),
}));

test('the cap field shows its label, its help and the error', () => {
    const html = renderToStaticMarkup(
        <RunCapField value="2" error="The cap is a whole number from 1." onChange={() => {}} />,
    );

    expect(html).toContain('Simultaneous Runs');
    expect(html).toContain('Empty: no cap.');
    expect(html).toContain('value="2"');
    expect(html).toContain('The cap is a whole number from 1.');
});

test('an empty cap goes to the server as null and a number as a number', () => {
    expect(runCapBody({ run_cap: '  ' })).toEqual({ run_cap: null });
    expect(runCapBody({ run_cap: '3' })).toEqual({ run_cap: 3 });
});
