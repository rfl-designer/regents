import { Form, Head, Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import type { InvitationItem } from '@/components/Invitations';
import MemberAvatar from '@/components/MemberAvatar';
import ShellLayout, { BackToList } from '@/layouts/ShellLayout';
import { useI18n } from '@/lib/i18n';
import type { MemberRole, Shell } from '@/types/shell';

type MemberItem = { id: number; name: string; role: MemberRole; can_remove: boolean };

type Props = { members: MemberItem[]; pending_invitations: InvitationItem[]; can_change_roles: boolean };

const ROLE_LABELS: Record<MemberRole, string> = { owner: 'Owner', admin: 'Admin', member: 'Member' };

const button = 'flex min-h-11 shrink-0 items-center rounded-lg px-4 text-sm font-medium';

export default function Index({ members, pending_invitations, can_change_roles }: Props) {
    const { t, date } = useI18n();
    const { shell, errors } = usePage<{ shell: Shell; errors: Record<string, string> }>().props;
    const base = `/workspaces/${shell.workspace.id}/members`;

    return (
        <>
            <Head title={t('common.members')} />
            <header className="flex min-h-14 items-center gap-2 border-b border-line px-2 min-[821px]:px-4">
                <BackToList className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink min-[821px]:hidden" />
                <h1 className="truncate font-display text-lg font-semibold">{shell.workspace.name}</h1>
            </header>
            <nav
                aria-label={t('workspace_nav.label')}
                className="flex gap-1 border-b border-line px-2 min-[821px]:px-4"
            >
                <Link
                    href={base}
                    aria-current="page"
                    className="flex min-h-11 items-center border-b-2 border-accent px-3 text-sm font-medium"
                >
                    {t('common.members')}
                </Link>
                {shell.member.role !== 'member' && (
                    <Link
                        href={`/workspaces/${shell.workspace.id}/invitations`}
                        className="flex min-h-11 items-center border-b-2 border-transparent px-3 text-sm text-muted hover:text-ink"
                    >
                        {t('invitations.title')}
                    </Link>
                )}
                {shell.member.role !== 'member' && (
                    <Link
                        href={`/workspaces/${shell.workspace.id}/audit-events`}
                        className="flex min-h-11 items-center border-b-2 border-transparent px-3 text-sm text-muted hover:text-ink"
                    >
                        {t('audit.title')}
                    </Link>
                )}
            </nav>
            {errors.form && (
                <p role="alert" className="mx-4 mt-3 text-sm text-danger">
                    {errors.form}
                </p>
            )}
            <ul className="flex flex-col overflow-y-auto p-2 min-[821px]:p-4">
                {members.map((member) => (
                    <li
                        key={member.id}
                        className="flex min-h-14 flex-wrap items-center gap-3 border-b border-line px-2 py-1.5 last:border-b-0"
                    >
                        <MemberAvatar memberId={member.id} name={member.name} size={32} />
                        <span className="min-w-0 flex-1 truncate">
                            {member.name}
                            {member.id === shell.member.id && <span className="text-muted"> {t('members.you')}</span>}
                        </span>
                        {can_change_roles ? (
                            <Form action={`${base}/${member.id}`} method="put" className="flex items-center gap-2">
                                {({ processing }) => (
                                    <>
                                        <label className="sr-only" htmlFor={`role-${member.id}`}>
                                            {t('members.role_of', { name: member.name })}
                                        </label>
                                        <select
                                            id={`role-${member.id}`}
                                            name="role"
                                            defaultValue={member.role}
                                            className="min-h-11 rounded-lg border border-line bg-canvas px-2 text-sm"
                                        >
                                            {Object.entries(ROLE_LABELS).map(([value, label]) => (
                                                <option key={value} value={value}>
                                                    {label}
                                                </option>
                                            ))}
                                        </select>
                                        <button
                                            type="submit"
                                            disabled={processing}
                                            className={`${button} border border-line hover:bg-panel disabled:opacity-60`}
                                        >
                                            {t('members.change')}
                                        </button>
                                    </>
                                )}
                            </Form>
                        ) : (
                            <span className="text-sm text-muted">{ROLE_LABELS[member.role]}</span>
                        )}
                        {member.can_remove && member.id !== shell.member.id && (
                            <Form
                                action={`${base}/${member.id}`}
                                method="delete"
                                onBefore={() => window.confirm(t('members.remove_confirm', { name: member.name }))}
                            >
                                {({ processing }) => (
                                    <button
                                        type="submit"
                                        disabled={processing}
                                        aria-label={t('members.remove_named', { name: member.name })}
                                        className={`${button} text-danger hover:bg-panel disabled:opacity-60`}
                                    >
                                        {t('members.remove')}
                                    </button>
                                )}
                            </Form>
                        )}
                    </li>
                ))}
                {pending_invitations.map((invitation) => (
                    <li
                        key={`invitation-${invitation.id}`}
                        className="flex min-h-14 flex-wrap items-center gap-x-3 border-b border-line px-2 py-1.5 text-sm text-(--warn-fg) last:border-b-0"
                    >
                        <span className="min-w-0 flex-1">
                            {t('members.invited', { role: ROLE_LABELS[invitation.role] })}
                        </span>
                        <span>{t('invitations.one_use', { when: date(invitation.expires_at) })}</span>
                    </li>
                ))}
                {members.length === 1 && (
                    <li className="flex flex-wrap items-center gap-3 p-2 text-sm text-muted">
                        {t('members.alone')}
                        {shell.member.role !== 'member' && (
                            <Link
                                href={`/workspaces/${shell.workspace.id}/invitations`}
                                className={`${button} border border-line text-ink hover:bg-panel`}
                            >
                                {t('guide.invitation')}
                            </Link>
                        )}
                    </li>
                )}
            </ul>
        </>
    );
}

Index.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
