import { Form, Head, usePage } from '@inertiajs/react';
import { useEffect } from 'react';

import AuthLayout from '@/layouts/AuthLayout';
import { focusFirstInvalid } from '@/lib/formErrors';
import { useI18n } from '@/lib/i18n';

const input =
    'min-h-11 w-full rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

/** The server never sees the hash, so a tap on `/login#approval-62` keeps it here for the shell after the login. */
export const LOGIN_HASH = 'regents.login-hash';

export default function Login() {
    const { t } = useI18n();
    const { status } = usePage<{ status?: string | null }>().props;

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
            <Head title={t('auth.sign_in')} />
            <h1 className="mb-6 font-display text-xl font-semibold">{t('auth.sign_in')}</h1>
            {status && (
                <p role="status" className="mb-4 text-sm text-muted">
                    {status}
                </p>
            )}
            <Form
                action="/login"
                method="post"
                resetOnError={['password']}
                options={{ preserveScroll: 'errors' }}
                onError={focusFirstInvalid}
                className="flex flex-col gap-4"
            >
                {({ errors, processing }) => (
                    <>
                        <label className="flex flex-col gap-1.5 text-sm font-medium">
                            {t('auth.email')}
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
                            {t('auth.password')}
                            <input
                                name="password"
                                type="password"
                                autoComplete="current-password"
                                required
                                className={input}
                            />
                        </label>
                        {errors.email && (
                            <p role="alert" className="text-sm text-danger">
                                {errors.email}
                            </p>
                        )}
                        <label className="flex min-h-11 items-center gap-3 text-sm">
                            <input
                                name="remember"
                                type="checkbox"
                                value="1"
                                defaultChecked
                                className="size-5 accent-accent"
                            />
                            {t('auth.remember')}
                        </label>
                        <button
                            type="submit"
                            disabled={processing}
                            className="min-h-11 scroll-mb-4 rounded-lg bg-accent px-4 font-medium text-on-accent press disabled:opacity-60"
                        >
                            {t('auth.sign_in')}
                        </button>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}
