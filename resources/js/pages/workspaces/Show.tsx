import { Head, Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import ShellLayout from '@/layouts/ShellLayout';
import { useI18n } from '@/lib/i18n';
import type { Shell } from '@/types/shell';

export default function Show() {
    const { t } = useI18n();
    const { shell } = usePage<{ shell: Shell }>().props;

    return (
        <>
            <Head title={shell.workspace.name} />
            <section className="flex flex-1 flex-col items-center justify-center gap-4 p-6 text-center">
                <p className="text-muted">{t('workspace.no_channels')}</p>
                <Link
                    href={`/workspaces/${shell.workspace.id}/channels`}
                    className="flex min-h-11 items-center rounded-lg bg-accent px-4 font-medium text-on-accent press"
                >
                    {t('channels.browse')}
                </Link>
            </section>
        </>
    );
}

Show.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
