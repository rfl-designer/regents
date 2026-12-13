import { Head, Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import ShellLayout, { BackToList } from '@/layouts/ShellLayout';
import { useI18n } from '@/lib/i18n';
import type { Shell } from '@/types/shell';

type PublicChannel = { id: number; name: string; is_participant: boolean };

export default function Index({ channels }: { channels: PublicChannel[] }) {
    const { t } = useI18n();
    const { shell } = usePage<{ shell: Shell }>().props;
    const base = `/workspaces/${shell.workspace.id}/channels`;
    const action = 'flex min-h-11 shrink-0 items-center rounded-lg px-4 text-sm font-medium';

    return (
        <>
            <Head title={t('channels.browse')} />
            <header className="flex min-h-14 items-center gap-2 border-b border-line px-2 min-[821px]:px-4">
                <BackToList className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink min-[821px]:hidden" />
                <h1 className="truncate font-display text-lg font-semibold">{t('channels.browse')}</h1>
            </header>
            <ul className="flex flex-col overflow-y-auto p-2 min-[821px]:p-4">
                {channels.length === 0 && <li className="p-4 text-muted">{t('channels.none_public')}</li>}
                {channels.map((channel) => (
                    <li
                        key={channel.id}
                        className="flex min-h-14 items-center gap-3 border-b border-line px-2 last:border-b-0"
                    >
                        <span className="min-w-0 flex-1 truncate">
                            <span aria-hidden="true" className="mr-1 font-mono text-muted">
                                #
                            </span>
                            {channel.name}
                        </span>
                        {channel.is_participant ? (
                            <Link
                                href={`${base}/${channel.id}`}
                                aria-label={t('channels.open_named', { name: channel.name })}
                                className={`${action} border border-line hover:bg-panel`}
                            >
                                {t('channels.open')}
                            </Link>
                        ) : (
                            <Link
                                href={`${base}/${channel.id}/participation`}
                                method="post"
                                as="button"
                                aria-label={t('channels.join_named', { name: channel.name })}
                                className={`${action} press bg-accent text-on-accent`}
                            >
                                {t('channels.join')}
                            </Link>
                        )}
                    </li>
                ))}
            </ul>
        </>
    );
}

Index.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
