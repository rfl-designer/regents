import { Head, Link, router, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import AuditEntries from '@/components/AuditEntries';
import ShellLayout, { BackToList } from '@/layouts/ShellLayout';
import { AUDIT_SUBJECTS, auditQuery, auditSubjectLabel } from '@/lib/audit';
import { useI18n } from '@/lib/i18n';
import type { AuditAuthor, AuditFilters, AuditPage } from '@/types/audit';
import type { Shell } from '@/types/shell';

type Props = {
    audit: AuditPage;
    authors: AuditAuthor[];
    filters: AuditFilters;
    page: number;
};

const button = 'flex min-h-11 shrink-0 items-center rounded-lg px-4 text-sm font-medium';

/** The "Auditoria" of the `Workspace`: its configuration changes, for its `Owner` and `Admin`. */
export default function Index({ audit, authors, filters, page }: Props) {
    const { t } = useI18n();
    const { shell } = usePage<{ shell: Shell }>().props;
    const base = `/workspaces/${shell.workspace.id}/audit-events`;
    const filtered = auditQuery(filters, 1) !== '';
    const filter = (form: HTMLFormElement) => {
        const fields: Record<string, string> = {};
        for (const [name, value] of new FormData(form)) {
            if (typeof value === 'string' && value !== '') {
                fields[name] = value;
            }
        }
        // A date field changes at each digit of the year: "0020" is a year that the person is still writing.
        if ([fields.after, fields.before].some((date) => date?.startsWith('0'))) {
            return;
        }
        router.get(base, fields, { preserveState: true, preserveScroll: true, replace: true });
    };

    return (
        <>
            <Head title={t('audit.title')} />
            <header className="flex min-h-14 items-center gap-2 border-b border-line px-2 min-[821px]:px-4">
                <BackToList className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink min-[821px]:hidden" />
                <h1 className="truncate font-display text-lg font-semibold">{shell.workspace.name}</h1>
            </header>
            <nav
                aria-label={t('workspace_nav.label')}
                className="flex gap-1 border-b border-line px-2 min-[821px]:px-4"
            >
                <Link
                    href={`/workspaces/${shell.workspace.id}/members`}
                    className="flex min-h-11 items-center border-b-2 border-transparent px-3 text-sm text-muted hover:text-ink"
                >
                    {t('common.members')}
                </Link>
                <Link
                    href={`/workspaces/${shell.workspace.id}/invitations`}
                    className="flex min-h-11 items-center border-b-2 border-transparent px-3 text-sm text-muted hover:text-ink"
                >
                    {t('invitations.title')}
                </Link>
                <Link
                    href={base}
                    aria-current="page"
                    className="flex min-h-11 items-center border-b-2 border-accent px-3 text-sm font-medium"
                >
                    {t('audit.title')}
                </Link>
            </nav>
            <form
                onChange={(event) => filter(event.currentTarget)}
                onSubmit={(event) => event.preventDefault()}
                className="grid grid-cols-2 items-end gap-3 p-2 min-[821px]:p-4 sm:flex sm:flex-wrap"
            >
                <label className="flex min-w-0 flex-col gap-1 text-sm">
                    <span className="text-muted">{t('audit.filter_type')}</span>
                    <select
                        name="subject"
                        defaultValue={filters.subject ?? ''}
                        className="min-h-11 w-full rounded-lg border border-line bg-canvas px-2"
                    >
                        <option value="">{t('audit.all')}</option>
                        {AUDIT_SUBJECTS.map((subject) => (
                            <option key={subject} value={subject}>
                                {auditSubjectLabel(t, subject)}
                            </option>
                        ))}
                    </select>
                </label>
                <label className="flex min-w-0 flex-col gap-1 text-sm">
                    <span className="text-muted">{t('audit.filter_author')}</span>
                    <select
                        name="author"
                        defaultValue={filters.author ?? ''}
                        className="min-h-11 w-full rounded-lg border border-line bg-canvas px-2"
                    >
                        <option value="">{t('audit.all')}</option>
                        {authors.map((author) => (
                            <option key={author.id} value={author.id}>
                                {author.name}
                            </option>
                        ))}
                    </select>
                </label>
                <label className="flex min-w-0 flex-col gap-1 text-sm">
                    <span className="text-muted">{t('audit.filter_after')}</span>
                    <input
                        type="date"
                        name="after"
                        defaultValue={filters.after ?? ''}
                        className="min-h-11 w-full rounded-lg border border-line bg-canvas px-2"
                    />
                </label>
                <label className="flex min-w-0 flex-col gap-1 text-sm">
                    <span className="text-muted">{t('audit.filter_before')}</span>
                    <input
                        type="date"
                        name="before"
                        defaultValue={filters.before ?? ''}
                        className="min-h-11 w-full rounded-lg border border-line bg-canvas px-2"
                    />
                </label>
                {filtered && (
                    // Without `preserveState` the page mounts again, so the fields go back to empty.
                    <button type="button" onClick={() => router.get(base)} className={`${button} text-accent`}>
                        {t('audit.filter_clear')}
                    </button>
                )}
            </form>
            <div className="flex flex-col gap-3 px-2 pb-4 min-[821px]:px-4">
                {audit.rows.length === 0 ? (
                    <p className="text-sm text-muted">{t(filtered ? 'audit.empty_filtered' : 'audit.empty')}</p>
                ) : (
                    <AuditEntries rows={audit.rows} timeZone={shell.workspace.timezone} />
                )}
                <nav
                    aria-label={t('audit.title')}
                    className="flex max-w-4xl items-center justify-between gap-2 text-sm"
                >
                    {page > 1 ? (
                        <Link href={`${base}${auditQuery(filters, page - 1)}`} className={`${button} hover:bg-panel`}>
                            {t('audit.previous')}
                        </Link>
                    ) : (
                        <span />
                    )}
                    <span className="text-muted">{t('audit.page', { page })}</span>
                    {audit.has_more ? (
                        <Link href={`${base}${auditQuery(filters, page + 1)}`} className={`${button} hover:bg-panel`}>
                            {t('audit.next')}
                        </Link>
                    ) : (
                        <span />
                    )}
                </nav>
            </div>
        </>
    );
}

Index.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
