import { Form, Head, router } from '@inertiajs/react';

import AuthLayout from '@/layouts/AuthLayout';
import { focusFirstInvalid } from '@/lib/formErrors';
import { useI18n } from '@/lib/i18n';

const input =
    'min-h-11 w-full rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

export default function TwoFactor({ signed_in, needs_enrollment }: { signed_in: boolean; needs_enrollment: boolean }) {
    const { t } = useI18n();
    const signOut = (
        <button
            type="button"
            onClick={() => router.delete('/logout')}
            className="min-h-11 rounded-lg px-4 text-sm font-medium text-muted underline press"
        >
            {t('two_factor.sign_out')}
        </button>
    );

    return (
        <AuthLayout>
            <Head title={t('two_factor.title')} />
            <h1 className="mb-6 font-display text-xl font-semibold">{t('two_factor.title')}</h1>
            {needs_enrollment ? (
                <div className="flex flex-col gap-4">
                    <p role="alert" className="text-sm">
                        {t('two_factor.needs_enrollment')}
                    </p>
                    {signOut}
                </div>
            ) : (
                <Form
                    action="/two-factor"
                    method="post"
                    resetOnError={['code']}
                    options={{ preserveScroll: 'errors' }}
                    onError={focusFirstInvalid}
                    className="flex flex-col gap-4"
                >
                    {({ errors, processing }) => (
                        <>
                            <p className="text-sm text-muted">{t('two_factor.intro')}</p>
                            <label className="flex flex-col gap-1.5 text-sm font-medium">
                                {t('two_factor.code')}
                                <input
                                    name="code"
                                    inputMode="numeric"
                                    autoComplete="one-time-code"
                                    pattern="[0-9]*"
                                    maxLength={6}
                                    required
                                    autoFocus
                                    className={input}
                                />
                            </label>
                            {errors.code && (
                                <p role="alert" className="text-sm text-danger">
                                    {errors.code}
                                </p>
                            )}
                            <button
                                type="submit"
                                disabled={processing}
                                className="min-h-11 scroll-mb-4 rounded-lg bg-accent px-4 font-medium text-on-accent press disabled:opacity-60"
                            >
                                {t('auth.sign_in')}
                            </button>
                            {signed_in && signOut}
                        </>
                    )}
                </Form>
            )}
        </AuthLayout>
    );
}
