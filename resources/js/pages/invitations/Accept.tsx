import { Form, Head, Link, usePage } from '@inertiajs/react';

import { useId } from 'react';

import type { Enrollment } from '@/components/AccountAccess';
import SignupTotp, { StatusNotice } from '@/components/SignupTotp';
import AuthLayout from '@/layouts/AuthLayout';
import { focusFirstInvalid } from '@/lib/formErrors';
import { useI18n } from '@/lib/i18n';

type Props = {
    workspace: string;
    role: 'admin' | 'member';
    signed_in: boolean;
    tailscale_login: string | null;
    /** Only through Funnel, after the details and before the account exists. */
    enrollment?: Enrollment;
};

const ROLE_LABELS = { admin: 'Admin', member: 'Member' };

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

export default function Accept({ workspace, role, signed_in, tailscale_login, enrollment }: Props) {
    const { t } = useI18n();

    return (
        <AuthLayout>
            <Head title={t('invitation_accept.title', { workspace })} />
            <h1 className="font-display text-xl font-semibold [overflow-wrap:anywhere]">
                {t('invitation_accept.heading', { workspace })}
            </h1>
            <p className="mt-2 mb-6 text-sm text-muted">{t('invitation_accept.intro', { role: ROLE_LABELS[role] })}</p>
            {enrollment ? (
                <SignupTotp enrollment={enrollment} />
            ) : (
                <AcceptForm signed_in={signed_in} tailscale_login={tailscale_login} />
            )}
        </AuthLayout>
    );
}

function AcceptForm({ signed_in, tailscale_login }: Pick<Props, 'signed_in' | 'tailscale_login'>) {
    const { t } = useI18n();
    const { url } = usePage();

    return (
        <>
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
                        {!signed_in && (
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
                            </>
                        )}
                        {tailscale_login && (
                            <label className="flex min-h-11 items-start gap-3 text-sm">
                                <input
                                    type="checkbox"
                                    name="link_tailscale"
                                    value="1"
                                    defaultChecked
                                    className="mt-0.5 size-5 shrink-0 accent-accent"
                                />
                                <span className="min-w-0 break-words">
                                    {t('invitation_accept.link_tailscale', { login: tailscale_login })}
                                    <span className="block text-muted">
                                        {t('invitation_accept.link_tailscale_hint')}
                                    </span>
                                </span>
                            </label>
                        )}
                        {errors.form && (
                            <p role="alert" className="text-sm text-danger">
                                {errors.form}
                            </p>
                        )}
                        <button
                            type="submit"
                            disabled={processing}
                            className="min-h-11 scroll-mb-4 rounded-lg bg-accent px-4 font-medium text-on-accent press disabled:opacity-60"
                        >
                            {signed_in ? t('invitation_accept.accept') : t('invitation_accept.create_and_accept')}
                        </button>
                    </>
                )}
            </Form>
            {!signed_in && (
                <Link
                    href="/login"
                    className="mt-4 flex min-h-11 items-center justify-center text-sm font-medium text-accent hover:underline"
                >
                    {t('invitation_accept.have_account')}
                </Link>
            )}
        </>
    );
}
