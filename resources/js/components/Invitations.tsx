import { Form, usePage } from '@inertiajs/react';
import { useState } from 'react';

import { type Key, useI18n } from '@/lib/i18n';

type InvitationRole = 'admin' | 'member';

type InvitationStatus = 'pending' | 'accepted' | 'expired' | 'revoked';

/** `link`: only while it is pending, and only for who may invite to that role. */
export type InvitationItem = {
    id: number;
    role: InvitationRole;
    created_by: string;
    status: InvitationStatus;
    link: string | null;
    expires_at: string;
};

const ROLE_LABELS: Record<InvitationRole, string> = { admin: 'Admin', member: 'Member' };

const STATUS_LABELS: Record<InvitationStatus, Key> = {
    pending: 'invitations.pending',
    accepted: 'invitations.accepted',
    expired: 'invitations.expired',
    revoked: 'invitations.revoked',
};

const button = 'flex min-h-11 shrink-0 items-center rounded-lg px-4 text-sm font-medium';

export function InvitationForm({ base, canInviteAdmins }: { base: string; canInviteAdmins: boolean }) {
    const { t } = useI18n();

    return (
        <Form
            action={`${base}/invitations`}
            method="post"
            options={{ preserveScroll: true }}
            className="flex flex-wrap items-center gap-2"
        >
            {({ processing }) => (
                <>
                    <label className="text-sm" htmlFor="invitation-role">
                        {t('invitations.invite_as')}
                    </label>
                    <select
                        id="invitation-role"
                        name="role"
                        defaultValue="member"
                        className="min-h-11 rounded-lg border border-line bg-canvas px-2 text-sm"
                    >
                        {canInviteAdmins && <option value="admin">Admin</option>}
                        <option value="member">Member</option>
                    </select>
                    <button
                        type="submit"
                        disabled={processing}
                        className={`${button} press bg-accent text-on-accent disabled:opacity-60`}
                    >
                        {t('invitations.create_link')}
                    </button>
                </>
            )}
        </Form>
    );
}

function CopyLink({ link }: { link: string }) {
    const { t } = useI18n();
    const [copied, setCopied] = useState(false);

    return (
        <div className="flex basis-full flex-wrap gap-2">
            <input
                readOnly
                value={link}
                aria-label={t('invitations.link')}
                onFocus={(event) => event.currentTarget.select()}
                className="min-h-11 min-w-0 flex-1 rounded-lg border border-line bg-canvas px-3 text-sm"
            />
            <button
                type="button"
                // Outside HTTPS the browser has no clipboard: the field selects itself, so the link copies by hand.
                onClick={() => navigator.clipboard?.writeText(link).then(() => setCopied(true))}
                className={`${button} border border-line hover:bg-canvas`}
            >
                {copied ? t('invitations.copied') : t('invitations.copy')}
            </button>
        </div>
    );
}

export function InvitationList({ base, invitations }: { base: string; invitations: InvitationItem[] }) {
    const { t, date } = useI18n();
    const { errors } = usePage<{ errors: Record<string, string> }>().props;

    return (
        <>
            {errors.form && (
                <p role="alert" className="text-sm text-danger">
                    {errors.form}
                </p>
            )}
            <ul className="flex flex-col">
                {invitations.map((invitation) => (
                    <li
                        key={invitation.id}
                        className="flex min-h-14 flex-wrap items-center gap-x-3 gap-y-2 border-b border-line py-2 last:border-b-0"
                    >
                        <span className="min-w-0 flex-1">
                            <span className="block truncate">
                                {ROLE_LABELS[invitation.role]}
                                <span className="text-muted">
                                    {' '}
                                    · {t('invitations.created_by', { name: invitation.created_by })}
                                </span>
                            </span>
                            {(invitation.status === 'pending' || invitation.status === 'expired') && (
                                <span className="block text-sm text-muted">
                                    {t(
                                        invitation.status === 'pending'
                                            ? 'invitations.one_use'
                                            : 'invitations.expired_on',
                                        { when: date(invitation.expires_at) },
                                    )}
                                </span>
                            )}
                        </span>
                        <span className="text-sm text-muted">{t(STATUS_LABELS[invitation.status])}</span>
                        {invitation.status === 'pending' && (
                            <Form
                                action={`${base}/invitations/${invitation.id}`}
                                method="delete"
                                options={{ preserveScroll: true }}
                                onBefore={() => window.confirm(t('invitations.revoke_confirm'))}
                            >
                                {({ processing }) => (
                                    <button
                                        type="submit"
                                        disabled={processing}
                                        className={`${button} text-danger hover:bg-panel disabled:opacity-60`}
                                    >
                                        {t('invitations.revoke')}
                                    </button>
                                )}
                            </Form>
                        )}
                        {invitation.link && <CopyLink link={invitation.link} />}
                    </li>
                ))}
            </ul>
        </>
    );
}
