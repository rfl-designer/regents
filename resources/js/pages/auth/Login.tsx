import { Form, Head } from '@inertiajs/react';
import { useEffect } from 'react';

import AuthLayout from '@/layouts/AuthLayout';

const input =
    'min-h-11 w-full rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

/** The server never sees the hash, so a tap on `/login#approval-62` keeps it here for the shell after the login. */
export const LOGIN_HASH = 'regents.login-hash';

export default function Login() {
    useEffect(() => {
        try {
            if (window.location.hash) {
                sessionStorage.setItem(LOGIN_HASH, window.location.hash);
            }
        } catch {
            // Without storage the login lands on the conversation, without the card in view.
        }
    }, []);

    return (
        <AuthLayout>
            <Head title="Entrar" />
            <h1 className="mb-6 font-display text-xl font-semibold">Entrar</h1>
            <Form action="/login" method="post" resetOnError={['password']} className="flex flex-col gap-4">
                {({ errors, processing }) => (
                    <>
                        <label className="flex flex-col gap-1.5 text-sm font-medium">
                            E-mail
                            <input
                                name="email"
                                type="email"
                                autoComplete="email"
                                required
                                autoFocus
                                className={input}
                            />
                        </label>
                        <label className="flex flex-col gap-1.5 text-sm font-medium">
                            Senha
                            <input
                                name="password"
                                type="password"
                                autoComplete="current-password"
                                required
                                className={input}
                            />
                        </label>
                        <label className="flex min-h-11 items-center gap-3 text-sm">
                            <input
                                name="remember"
                                type="checkbox"
                                value="1"
                                defaultChecked
                                className="size-5 accent-accent"
                            />
                            Lembrar-me
                        </label>
                        {errors.email && (
                            <p role="alert" className="text-sm text-danger">
                                {errors.email}
                            </p>
                        )}
                        <button
                            type="submit"
                            disabled={processing}
                            className="min-h-11 rounded-lg bg-accent px-4 font-medium text-on-accent disabled:opacity-60"
                        >
                            Entrar
                        </button>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}
