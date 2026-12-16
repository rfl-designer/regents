import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test, vi } from 'vite-plus/test';

import { StatusNotice } from '@/components/SignupTotp';

const page = vi.hoisted(() => ({ props: {} as Record<string, unknown> }));

vi.mock('@inertiajs/react', () => ({
    usePage: () => ({ props: page.props, url: '/setup/token' }),
    useForm: () => ({}),
}));

test('the form that follows a refused sign-up says why: the email got an account before the code', () => {
    page.props = { errors: { email: 'Este e-mail já tem conta.' } };

    const html = renderToStaticMarkup(<StatusNotice />);

    expect(html).toContain('Este e-mail já tem conta.');
    expect(html).toContain('role="alert"');
});

test('the notice shows the status the server flashed', () => {
    page.props = { status: 'O tempo para o código acabou. Preencha os dados de novo.', errors: {} };

    const html = renderToStaticMarkup(<StatusNotice />);

    expect(html).toContain('O tempo para o código acabou.');
    expect(html).toContain('role="status"');
});

test('a page without status or errors shows no notice', () => {
    page.props = { errors: {} };

    expect(renderToStaticMarkup(<StatusNotice />)).toBe('');
});
