import { useForm, usePage } from '@inertiajs/react';

import { useEffect, useRef, useState } from 'react';

import { type Enrollment, TotpEnrollment } from '@/components/AccountAccess';
import { useI18n } from '@/lib/i18n';

/**
 * The TOTP step of a page without a session: a sign-up through Funnel (an Invitation or a setup link) or a Link de
 * recadastro. Nothing is saved before the right code, so the page sends the code to `<this URL>/<action>`.
 */
export default function SignupTotp({
    enrollment,
    action = 'totp',
    title,
    intro,
}: {
    enrollment: Enrollment;
    action?: string;
    title?: string;
    intro?: string;
}) {
    const { t } = useI18n();
    const { url } = usePage();
    const form = useForm({ code: '' });
    const codeField = useRef<HTMLInputElement>(null);
    const start = useRef<HTMLParagraphElement>(null);

    useEffect(() => start.current?.focus(), []);

    const send = () =>
        form.post(`${url.split('?')[0]}/${action}`, {
            preserveScroll: true,
            // A refused code is gone and the field waits for the next one.
            onError: () => {
                form.reset('code');
                window.setTimeout(() => {
                    codeField.current?.focus();
                    // The focus stops at the field; the retry button below it must stay in reach too.
                    codeField.current?.form
                        ?.querySelector('button[type="submit"]')
                        ?.scrollIntoView({ block: 'nearest' });
                });
            },
        });

    return (
        <section aria-labelledby="signup-totp-title" className="flex flex-col gap-4">
            <div>
                <h2 id="signup-totp-title" className="font-display text-lg font-semibold">
                    {title ?? t('totp_signup.title')}
                </h2>
                <p className="mt-1 text-sm text-muted">{intro ?? t('totp_signup.intro')}</p>
            </div>
            <TotpEnrollment
                enrollment={enrollment}
                code={form.data.code}
                onCode={(code) => form.setData('code', code)}
                error={form.errors.code}
                processing={form.processing}
                onSubmit={send}
                fieldRef={codeField}
                startRef={start}
                stacked
            />
        </section>
    );
}

/**
 * The notice above the form: the status the server flashed, such as the end of the time for the code, and the email
 * error of a sign-up that the code refused. The email error is read once, when the form appears; later errors show
 * on their own field.
 */
export function StatusNotice() {
    const { status, errors } = usePage<{ status?: string | null; errors?: { email?: string } }>().props;
    const [refusedEmail] = useState(errors?.email);

    return (
        <>
            {status && (
                <p role="status" className="mb-4 text-sm text-muted">
                    {status}
                </p>
            )}
            {refusedEmail && (
                <p role="alert" className="mb-4 text-sm text-danger">
                    {refusedEmail}
                </p>
            )}
        </>
    );
}
