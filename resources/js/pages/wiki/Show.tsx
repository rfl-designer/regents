import { Head, Link, router, usePage } from '@inertiajs/react';
import { type ReactNode, useRef, useState } from 'react';

import WikiBody, { type WikiLink } from '@/components/WikiBody';
import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import ShellLayout, { LockIcon } from '@/layouts/ShellLayout';
import { useI18n } from '@/lib/i18n';
import type { Shell } from '@/types/shell';
import {
    authorName,
    type WikiEntry,
    type WikiPage,
    type WikiRevision,
    type WikiScope,
    type WikiUpdate,
} from '@/types/wiki';

type Viewing = { revision: number; title: string; summary: string; content: string; created_at: string };

type Props = {
    page: WikiPage;
    viewing: Viewing | null;
    links: WikiLink[];
    backlinks: WikiEntry[];
    revisions: WikiRevision[];
    /** The `Channel` whose `Message` opened the page: the way back goes to that conversation. */
    from: WikiScope | null;
};

const button =
    'flex min-h-11 shrink-0 items-center rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas disabled:opacity-60';

export default function Show({ page, viewing, links, backlinks, revisions, from }: Props) {
    const { t, date } = useI18n();
    const { shell, errors } = usePage<{ shell: Shell; errors: Record<string, string> }>().props;
    const base = `/workspaces/${shell.workspace.id}/wiki`;
    const url = `${base}/${page.id}`;
    const [busy, setBusy] = useState(false);
    const [gone, setGone] = useState(false);
    // The event of a write this tab made races the redirect of that write: the redirect wins.
    const acting = useRef(false);
    useStreamEvent<WikiUpdate>('wiki.updated', (update) => {
        if (update.id !== page.id || acting.current) {
            return;
        }
        if (update.deleted) {
            setGone(true);
        } else {
            router.reload();
        }
    });
    const shown = viewing ?? page;
    const pending = {
        onStart: () => {
            acting.current = true;
            setBusy(true);
        },
        onFinish: () => {
            acting.current = false;
            setBusy(false);
        },
        preserveScroll: true,
    };
    const restore = (revision: number) =>
        window.confirm(t('wiki.restore_confirm', { revision, current: page.revision })) &&
        router.post(`${url}/restorations`, { revision, base_revision: page.revision }, pending);
    const destroy = () => {
        if (window.confirm(t('wiki.destroy_confirm', { title: page.title }))) {
            router.delete(url, { ...pending, data: { base_revision: page.revision } });
        }
    };

    return (
        <>
            <Head title={page.title} />
            <header className="flex min-h-14 items-center border-b border-line px-2 min-[821px]:px-4">
                <div className="flex w-full max-w-3xl items-center gap-2">
                    <Link
                        href={
                            from
                                ? `/workspaces/${shell.workspace.id}/channels/${from.id}`
                                : page.channel_id
                                  ? `${base}?channel=${page.channel_id}`
                                  : base
                        }
                        className="flex min-h-11 min-w-0 items-center gap-1 rounded-lg px-2 text-sm text-muted hover:text-ink"
                    >
                        <span aria-hidden="true">←</span>
                        <span className="truncate">
                            {from ? (from.visibility === 'private' ? from.name : `#${from.name}`) : 'Wiki'}
                        </span>
                    </Link>
                    {!viewing && !gone && (
                        <Link href={`${url}/edit`} className={`${button} ml-auto`}>
                            {t('common.edit')}
                        </Link>
                    )}
                </div>
            </header>
            <div className="flex max-w-3xl flex-col gap-6 overflow-y-auto p-4">
                {gone && (
                    <p role="status" className="rounded-lg border border-danger p-3 text-sm">
                        {t('wiki.deleted_now')}{' '}
                        <Link href={base} className="underline">
                            {t('wiki.back')}
                        </Link>
                    </p>
                )}
                {viewing && (
                    <div
                        role="status"
                        className="flex flex-wrap items-center gap-2 rounded-lg border border-line bg-panel p-3 text-sm"
                    >
                        <span className="min-w-0 flex-1 basis-56">
                            {t('wiki.viewing', {
                                revision: viewing.revision,
                                date: date(viewing.created_at),
                                current: page.revision,
                            })}
                        </span>
                        <Link href={url} className={button}>
                            {t('wiki.see_current')}
                        </Link>
                        <button
                            type="button"
                            disabled={busy || gone}
                            onClick={() => restore(viewing.revision)}
                            className={button}
                        >
                            {t('wiki.restore_this')}
                        </button>
                    </div>
                )}
                {errors.base_revision && (
                    <p role="alert" className="text-sm text-danger">
                        {errors.base_revision}
                    </p>
                )}
                <section className="flex flex-col gap-1">
                    <h1 className="break-words font-display text-2xl font-semibold">{shown.title}</h1>
                    <p className="max-w-prose break-words text-base">{shown.summary}</p>
                    <p className="text-sm text-muted">
                        {page.channel_name ? (
                            <>
                                <span aria-hidden="true" className="mr-0.5 font-mono">
                                    {page.channel_visibility === 'private' ? <LockIcon /> : '#'}
                                </span>
                                {page.channel_name}
                            </>
                        ) : (
                            'Workspace'
                        )}{' '}
                        · {t('wiki.revision_of', { revision: shown.revision })}
                        {!viewing && page.revised_by && (
                            <>
                                {' '}
                                {t('wiki.saved_by')}{' '}
                                <span className="font-medium text-ink">
                                    {authorName(page.revised_by.name, page.revised_by.by_agent, t('wiki.someone'))}
                                </span>
                            </>
                        )}
                        {!viewing && ` · ${date(page.updated_at)}`}
                    </p>
                </section>
                <article className="border-t border-line pt-4">
                    {shown.content.trim() ? (
                        <WikiBody
                            content={shown.content}
                            title={shown.title}
                            links={links}
                            workspaceId={shell.workspace.id}
                            channelId={page.channel_id}
                        />
                    ) : (
                        <p className="text-sm text-muted">{t('wiki.no_content')}</p>
                    )}
                </article>
                <section className="flex flex-col gap-1">
                    <h2 className="font-display text-base font-semibold">{t('wiki.cited_by')}</h2>
                    {backlinks.length === 0 ? (
                        <p className="break-words text-sm text-muted">
                            {t('wiki.no_citations', { title: page.title })}
                        </p>
                    ) : (
                        <ul className="flex flex-col">
                            {backlinks.map((entry) => (
                                <li key={entry.id}>
                                    <Link
                                        href={`${base}/${entry.id}`}
                                        className="flex min-h-11 flex-col justify-center rounded-lg px-2 py-1 hover:bg-canvas"
                                    >
                                        <span className="break-words text-sm font-medium">{entry.title}</span>
                                        <span className="line-clamp-2 text-xs text-muted">{entry.summary}</span>
                                    </Link>
                                </li>
                            ))}
                        </ul>
                    )}
                </section>
                <section className="flex flex-col gap-1">
                    <h2 className="font-display text-base font-semibold">{t('wiki.revisions')}</h2>
                    {revisions.length >= 100 && <p className="text-sm text-muted">{t('wiki.revisions_limit')}</p>}
                    <ul className="flex flex-col">
                        {revisions.map((revision) => {
                            const current = revision.revision === page.revision;

                            return (
                                <li key={revision.revision}>
                                    <Link
                                        href={current ? url : `${url}?revision=${revision.revision}`}
                                        aria-current={revision.revision === shown.revision ? 'page' : undefined}
                                        className="flex min-h-11 flex-col justify-center rounded-lg px-2 py-1 hover:bg-canvas aria-[current=page]:bg-canvas"
                                    >
                                        <span className="text-sm">
                                            <span className="font-medium">
                                                {t('wiki.revision', { revision: revision.revision })}
                                            </span>
                                            {current && ` ${t('wiki.current')}`} ·{' '}
                                            {authorName(revision.author, revision.by_agent, t('wiki.someone'))}
                                        </span>
                                        <span className="line-clamp-2 break-words text-xs text-muted">
                                            {date(revision.created_at)} · {revision.title}
                                        </span>
                                    </Link>
                                </li>
                            );
                        })}
                    </ul>
                </section>
                {!viewing && !gone && (
                    <div className="border-t border-line pt-4">
                        <button type="button" disabled={busy} onClick={destroy} className={`${button} text-danger`}>
                            {t('wiki.delete_page')}
                        </button>
                    </div>
                )}
            </div>
        </>
    );
}

Show.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
