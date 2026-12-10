import { Head } from '@inertiajs/react';

import AuthLayout from '@/layouts/AuthLayout';
import { useI18n } from '@/lib/i18n';

export default function Unavailable({ message }: { message: string }) {
    const { t } = useI18n();

    return (
        <AuthLayout>
            <Head title={t('invitation.unavailable')} />
            <h1 className="mb-3 font-display text-xl font-semibold">{t('invitation.unavailable')}</h1>
            <p role="alert" className="text-sm text-muted">
                {message} {t('invitation.unavailable_hint')}
            </p>
        </AuthLayout>
    );
}
