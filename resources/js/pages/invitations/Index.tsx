import { Form, Head, Link, usePage } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import ShellLayout, { useShowChannelList } from '@/layouts/ShellLayout';
import type { Shell } from '@/types/shell';

type InvitationRole = 'admin' | 'member';

type InvitationStatus = 'pending' | 'accepted' | 'expired' | 'revoked';

type InvitationItem = { id: number; role: InvitationRole; created_by: string; status: InvitationStatus };

type Props = { invitations: InvitationItem[]; can_invite_admins: boolean };

const ROLE_LABELS: Record<InvitationRole, string> = { admin: 'Admin', member: 'Member' };

const STATUS_LABELS: Record<InvitationStatus, string> = {
    pending: 'Pendente',
    accepted: 'Aceito',
    expired: 'Expirado',
    revoked: 'Revogado',
};

const button = 'flex min-h-11 shrink-0 items-center rounded-lg px-4 text-sm font-medium';

export default function Index({ invitations, can_invite_admins }: Props) {
    const { props, flash } = usePage<{ shell: Shell; errors: Record<string, string> }>();
    const { shell, errors } = props;
    const link = flash.invitation_link as string | undefined;
    const showChannelList = useShowChannelList();
    const [copied, setCopied] = useState(false);
    const base = `/workspaces/${shell.workspace.id}`;

    return (
        <>
            <Head title="Convites" />
            <header className="flex min-h-14 items-center gap-2 border-b border-line px-2 min-[821px]:px-4">
                <button
                    type="button"
                    onClick={showChannelList}
                    className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink min-[821px]:hidden"
                >
                    ← Voltar
                </button>
                <h1 className="truncate font-display text-lg font-semibold">{shell.workspace.name}</h1>
            </header>
            <nav aria-label="Seções do Workspace" className="flex gap-1 border-b border-line px-2 min-[821px]:px-4">
                <Link
                    href={`${base}/members`}
                    className="flex min-h-11 items-center border-b-2 border-transparent px-3 text-sm text-muted hover:text-ink"
                >
                    Membros
                </Link>
                <Link
                    href={`${base}/invitations`}
                    aria-current="page"
                    className="flex min-h-11 items-center border-b-2 border-accent px-3 text-sm font-medium"
                >
                    Convites
                </Link>
            </nav>
            <div className="flex flex-col gap-3 overflow-y-auto p-2 min-[821px]:p-4">
                <Form
                    action={`${base}/invitations`}
                    method="post"
                    onSuccess={() => setCopied(false)}
                    className="flex flex-wrap items-center gap-2 px-2"
                >
                    {({ processing }) => (
                        <>
                            <label className="text-sm" htmlFor="invitation-role">
                                Convidar como
                            </label>
                            <select
                                id="invitation-role"
                                name="role"
                                defaultValue="member"
                                className="min-h-11 rounded-lg border border-line bg-canvas px-2 text-sm"
                            >
                                {can_invite_admins && <option value="admin">Admin</option>}
                                <option value="member">Member</option>
                            </select>
                            <button
                                type="submit"
                                disabled={processing}
                                className={`${button} bg-accent text-on-accent disabled:opacity-60`}
                            >
                                Criar link de convite
                            </button>
                        </>
                    )}
                </Form>
                {link && (
                    <div className="flex flex-col gap-2 rounded-lg border border-line bg-panel p-3">
                        <p className="text-sm text-muted">
                            Copie o link agora. Ele aparece só uma vez e vale por 7 dias.
                        </p>
                        <div className="flex flex-wrap gap-2">
                            <input
                                readOnly
                                value={link}
                                aria-label="Link do convite"
                                onFocus={(event) => event.currentTarget.select()}
                                className="min-h-11 min-w-0 flex-1 rounded-lg border border-line bg-canvas px-3 text-sm"
                            />
                            <button
                                type="button"
                                onClick={() => navigator.clipboard.writeText(link).then(() => setCopied(true))}
                                className={`${button} border border-line hover:bg-canvas`}
                            >
                                {copied ? 'Copiado' : 'Copiar link'}
                            </button>
                        </div>
                    </div>
                )}
                {errors.form && (
                    <p role="alert" className="px-2 text-sm text-danger">
                        {errors.form}
                    </p>
                )}
                <ul className="flex flex-col">
                    {invitations.map((invitation) => (
                        <li
                            key={invitation.id}
                            className="flex min-h-14 flex-wrap items-center gap-3 border-b border-line px-2 py-1.5 last:border-b-0"
                        >
                            <span className="min-w-0 flex-1 truncate">
                                {ROLE_LABELS[invitation.role]}
                                <span className="text-muted"> · criado por {invitation.created_by}</span>
                            </span>
                            <span className="text-sm text-muted">{STATUS_LABELS[invitation.status]}</span>
                            {invitation.status === 'pending' && (
                                <Form
                                    action={`${base}/invitations/${invitation.id}`}
                                    method="delete"
                                    onBefore={() => window.confirm('Revogar este convite?')}
                                >
                                    {({ processing }) => (
                                        <button
                                            type="submit"
                                            disabled={processing}
                                            className={`${button} text-danger hover:bg-panel disabled:opacity-60`}
                                        >
                                            Revogar
                                        </button>
                                    )}
                                </Form>
                            )}
                        </li>
                    ))}
                </ul>
            </div>
        </>
    );
}

Index.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
