import { Form, Head, Link, usePage } from '@inertiajs/react';

import AuthLayout from '@/layouts/AuthLayout';
import { useI18n } from '@/lib/i18n';
import { queryParam } from '@/lib/query';

const input =
    'min-h-11 w-full rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

export default function Create({ has_workspace }: { has_workspace: boolean }) {
    const { t } = useI18n();
    const deviceApproved = queryParam(usePage().url, 'device_approved') === '1';

    return (
        <AuthLayout>
            <Head title={t('workspace.create')} />
            {deviceApproved && (
                <p role="status" className="mb-4 rounded-lg border border-line bg-canvas p-3 text-sm">
                    {t('workspace.device_approved')}
                </p>
            )}
            <h1 className="mb-6 font-display text-xl font-semibold">{t('workspace.create')}</h1>
            <Form action="/workspaces" method="post" className="flex flex-col gap-4">
                {({ errors, processing }) => (
                    <>
                        <label className="flex flex-col gap-1.5 text-sm font-medium">
                            {t('common.name')}
                            <input name="name" required maxLength={80} autoFocus className={input} />
                        </label>
                        {errors.name && (
                            <p role="alert" className="text-sm text-danger">
                                {errors.name}
                            </p>
                        )}
                        <button
                            type="submit"
                            disabled={processing}
                            className="min-h-11 rounded-lg bg-accent px-4 font-medium text-on-accent press disabled:opacity-60"
                        >
                            {t('common.create')}
                        </button>
                        {has_workspace && (
                            <Link
                                href="/"
                                className="flex min-h-11 items-center justify-center text-sm text-muted hover:text-ink"
                            >
                                {t('common.back')}
                            </Link>
                        )}
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}
