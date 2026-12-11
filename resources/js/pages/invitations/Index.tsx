import { Head, Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { InvitationForm, type InvitationItem, InvitationList } from '@/components/Invitations';
import ShellLayout, { BackToList } from '@/layouts/ShellLayout';
import { useI18n } from '@/lib/i18n';
import type { Shell } from '@/types/shell';

type Props = { invitations: InvitationItem[]; can_invite_admins: boolean };

export default function Index({ invitations, can_invite_admins }: Props) {
    const { t } = useI18n();
    const { shell } = usePage<{ shell: Shell }>().props;
    const base = `/workspaces/${shell.workspace.id}`;

    return (
        <>
            <Head title={t('invitations.title')} />
            <header className="flex min-h-14 items-center gap-2 border-b border-line px-2 min-[821px]:px-4">
                <BackToList className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink min-[821px]:hidden" />
                <h1 className="truncate font-display text-lg font-semibold">{shell.workspace.name}</h1>
            </header>
            <nav
                aria-label={t('workspace_nav.label')}
                className="flex gap-1 border-b border-line px-2 min-[821px]:px-4"
            >
                <Link
                    href={`${base}/members`}
                    className="flex min-h-11 items-center border-b-2 border-transparent px-3 text-sm text-muted hover:text-ink"
                >
                    {t('common.members')}
                </Link>
                <Link
                    href={`${base}/invitations`}
                    aria-current="page"
                    className="flex min-h-11 items-center border-b-2 border-accent px-3 text-sm font-medium"
                >
                    {t('invitations.title')}
                </Link>
                {shell.member.role !== 'member' && (
                    <Link
                        href={`${base}/audit-events`}
                        className="flex min-h-11 items-center border-b-2 border-transparent px-3 text-sm text-muted hover:text-ink"
                    >
                        {t('audit.title')}
                    </Link>
                )}
            </nav>
            <div className="flex flex-col gap-3 overflow-y-auto p-4">
                <InvitationForm base={base} canInviteAdmins={can_invite_admins} />
                <InvitationList base={base} invitations={invitations} />
            </div>
        </>
    );
}

Index.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
