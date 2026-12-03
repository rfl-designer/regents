import { Form, Head } from '@inertiajs/react';

import AuthLayout from '@/layouts/AuthLayout';

const input =
    'min-h-11 w-full rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

export default function Login() {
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
