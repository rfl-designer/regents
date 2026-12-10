import { Head, Link, usePage } from '@inertiajs/react';

import { type Key, useI18n } from '@/lib/i18n';

interface Props {
    error: {
        status: number;
        message: string;
    };
}

const MESSAGES: Record<number, Key> = {
    403: 'error.403',
    404: 'error.404',
    419: 'error.419',
    429: 'error.429',
    500: 'error.500',
    503: 'error.503',
};

export default function Error({ error }: Props) {
    const { t } = useI18n();
    const { url } = usePage();
    const known = MESSAGES[error.status];
    const wiki = /^\/workspaces\/\d+\/wiki/.exec(url)?.[0];

    return (
        <>
            <Head title={known ? t('error.title', { status: error.status }) : error.message} />
            <div className="flex min-h-dvh items-center justify-center bg-canvas px-6 text-ink">
                <main className="flex max-w-md flex-col items-start gap-3">
                    <p className="font-mono text-sm text-muted">{error.status}</p>
                    <h1 className="font-display text-xl font-semibold">{known ? t(known) : error.message}</h1>
                    <Link
                        href={wiki ?? '/'}
                        className="flex min-h-11 items-center rounded-lg border border-line px-4 text-sm font-medium hover:bg-panel"
                    >
                        {wiki ? t('error.back_wiki') : t('error.back_home')}
                    </Link>
                </main>
            </div>
        </>
    );
}
