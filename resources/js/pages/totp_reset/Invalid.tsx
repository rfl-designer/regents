import { Head } from '@inertiajs/react';

import AuthLayout from '@/layouts/AuthLayout';
import { useI18n } from '@/lib/i18n';

export default function Invalid() {
    const { t } = useI18n();

    return (
        <AuthLayout>
            <Head title={t('totp_reset.invalid_title')} />
            <h1 className="mb-3 font-display text-xl font-semibold">{t('totp_reset.invalid_title')}</h1>
            <p role="alert" className="text-sm text-muted">
                {t('totp_reset.invalid_body')}
            </p>
        </AuthLayout>
    );
}
