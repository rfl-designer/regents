import { Form, Head, usePage } from '@inertiajs/react';

import { useId } from 'react';

import type { Enrollment } from '@/components/AccountAccess';
import SignupTotp, { StatusNotice } from '@/components/SignupTotp';
import AuthLayout from '@/layouts/AuthLayout';
import { focusFirstInvalid } from '@/lib/formErrors';
import { useI18n } from '@/lib/i18n';

const input =
    'min-h-11 w-full rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

function Field({
    label,
    error,
    hint,
    ...props
}: React.ComponentProps<'input'> & { label: string; error?: string; hint?: string }) {
    const note = useId();

    return (
        <div className="flex flex-col gap-1.5 text-sm font-medium">
            <label className="flex flex-col gap-1.5">
                {label}
                <input
                    required
                    aria-invalid={error ? true : undefined}
                    aria-describedby={error || hint ? note : undefined}
                    className={input}
                    {...props}
                />
            </label>
            {error ? (
                <span id={note} role="alert" className="font-normal text-danger">
                    {error}
                </span>
            ) : (
                hint && (
                    <span id={note} className="font-normal text-muted">
                        {hint}
                    </span>
                )
            )}
        </div>
    );
}

/** `enrollment`: only through Funnel, after the details and before the account exists. */
export default function Show({ enrollment }: { enrollment?: Enrollment }) {
    const { t } = useI18n();
    const { url } = usePage();

    return (
        <AuthLayout>
            <Head title={t('setup.title')} />
            <h1 className="font-display text-xl font-semibold">{t('setup.heading')}</h1>
            {enrollment ? (
                <div className="mt-6">
                    <SignupTotp enrollment={enrollment} />
                </div>
            ) : (
                <SetupForm url={url} />
            )}
        </AuthLayout>
    );
}

function SetupForm({ url }: { url: string }) {
    const { t } = useI18n();

    return (
        <>
            <p className="mt-2 mb-6 text-sm text-muted">{t('setup.intro')}</p>
            <StatusNotice />
            <Form
                action={url}
                method="post"
                resetOnError={['password']}
                options={{ preserveScroll: 'errors' }}
                onError={focusFirstInvalid}
                className="flex flex-col gap-4"
            >
                {({ errors, processing, clearErrors }) => (
                    <>
                        <Field
                            label={t('auth.your_name')}
                            name="name"
                            autoComplete="name"
                            maxLength={80}
                            autoFocus
                            error={errors.name}
                        />
                        <Field
                            label={t('auth.email_login')}
                            name="email"
                            type="email"
                            autoComplete="email"
                            error={errors.email}
                        />
                        <Field
                            label={t('auth.password')}
                            name="password"
                            type="password"
                            autoComplete="new-password"
                            minLength={12}
                            maxLength={128}
                            hint={t('auth.password_hint')}
                            onChange={() => clearErrors('password')}
                            error={errors.password}
                        />
                        <Field
                            label={t('setup.workspace_name')}
                            name="workspace_name"
                            maxLength={80}
                            hint={t('setup.workspace_hint')}
                            error={errors.workspace_name}
                        />
                        <button
                            type="submit"
                            disabled={processing}
                            className="min-h-11 scroll-mb-4 rounded-lg bg-accent px-4 font-medium text-on-accent press disabled:opacity-60"
                        >
                            {t('setup.submit')}
                        </button>
                    </>
                )}
            </Form>
        </>
    );
}
