import { Head } from '@inertiajs/react';

import AuthLayout from '@/layouts/AuthLayout';
import { useI18n } from '@/lib/i18n';

export default function Invalid() {
    const { t } = useI18n();

    return (
        <AuthLayout>
            <Head title={t('setup.invalid_title')} />
            <h1 className="mb-3 font-display text-xl font-semibold">{t('setup.invalid_title')}</h1>
            <p role="alert" className="text-sm text-muted">
                {t('setup.invalid_body')}
            </p>
            <code className="mt-3 block rounded-lg border border-line bg-canvas px-3 py-2 font-mono text-sm">
                sudo regents setup-link
            </code>
        </AuthLayout>
    );
}
