import { Form, Head, usePage } from '@inertiajs/react';

import { useId } from 'react';

import type { Enrollment } from '@/components/AccountAccess';
import SignupTotp, { StatusNotice } from '@/components/SignupTotp';
import AuthLayout from '@/layouts/AuthLayout';
import { focusFirstInvalid } from '@/lib/formErrors';
import { useI18n } from '@/lib/i18n';

const input =
    'min-h-11 w-full rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

/** `enrollment`: after the password and before the new TOTP exists. */
export default function Show({ name, enrollment }: { name: string; enrollment?: Enrollment }) {
    const { t } = useI18n();

    return (
        <AuthLayout>
            <Head title={t('totp_reset.title')} />
            <h1 className="font-display text-xl font-semibold">{t('totp_reset.title')}</h1>
            {enrollment ? (
                <div className="mt-6">
                    <SignupTotp
                        enrollment={enrollment}
                        action="confirm"
                        title={t('totp_reset.enroll_title')}
                        intro={t('totp_reset.enroll_intro')}
                    />
                </div>
            ) : (
                <PasswordForm name={name} />
            )}
        </AuthLayout>
    );
}

function PasswordForm({ name }: { name: string }) {
    const { t } = useI18n();
    const { url } = usePage();
    const error = useId();

    return (
        <>
            <p className="mt-2 mb-6 text-sm wrap-anywhere text-muted">{t('totp_reset.intro', { name })}</p>
            <StatusNotice />
            <Form
                action={url}
                method="post"
                resetOnError={['password']}
                options={{ preserveScroll: 'errors' }}
                onError={focusFirstInvalid}
                className="flex flex-col gap-4"
            >
                {({ errors, processing }) => (
                    <>
                        <div className="flex flex-col gap-1.5 text-sm font-medium">
                            <label className="flex flex-col gap-1.5">
                                {t('auth.password')}
                                <input
                                    name="password"
                                    type="password"
                                    autoComplete="current-password"
                                    enterKeyHint="go"
                                    required
                                    autoFocus
                                    aria-invalid={errors.password ? true : undefined}
                                    aria-describedby={errors.password ? error : undefined}
                                    className={input}
                                />
                            </label>
                            {/* The line is always there, so a refused password does not push the button down. */}
                            <span id={error} role="alert" className="min-h-5 font-normal text-danger">
                                {errors.password}
                            </span>
                        </div>
                        <button
                            type="submit"
                            disabled={processing}
                            className="min-h-11 scroll-mb-4 rounded-lg bg-accent px-4 font-medium text-on-accent press disabled:opacity-60"
                        >
                            {t('totp_reset.submit')}
                        </button>
                    </>
                )}
            </Form>
        </>
    );
}
