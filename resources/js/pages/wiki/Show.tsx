import { Head, Link, router, usePage } from '@inertiajs/react';
import { type ReactNode, useLayoutEffect, useRef, useState } from 'react';

import WikiBody, { type WikiLink } from '@/components/WikiBody';
import WikiTree, { PANES, ScopeMark, TreeToggle, useWikiTree } from '@/components/WikiTree';
import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import ShellLayout from '@/layouts/ShellLayout';
import { useI18n } from '@/lib/i18n';
import type { Shell } from '@/types/shell';
import {
    authorName,
    type WikiEntry,
    type WikiListed,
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
    /** Every page the `Member` sees, for the tree. */
    pages: WikiListed[];
    scopes: WikiScope[];
};

type Section = { id: string; title: string; depth: number };

const button =
    'flex min-h-11 shrink-0 items-center rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas disabled:opacity-60';
const label = 'text-[11px] font-semibold tracking-wide text-muted uppercase';

export default function Show({ page, viewing, links, backlinks, revisions, from, pages, scopes }: Props) {
    const { t, date } = useI18n();
    const { shell, errors } = usePage<{ shell: Shell; errors: Record<string, string> }>().props;
    const base = `/workspaces/${shell.workspace.id}/wiki`;
    const url = `${base}/${page.id}`;
    const [busy, setBusy] = useState(false);
    const [gone, setGone] = useState(false);
    const [tree, toggleTree] = useWikiTree();
    const [outline, setOutline] = useState<Section[]>([]);
    const article = useRef<HTMLElement>(null);
    // The event of a write this tab made races the redirect of that write: the redirect wins.
    const acting = useRef(false);
    useStreamEvent<WikiUpdate>('wiki.updated', (update) => {
        if (acting.current) {
            return;
        }
        if (update.id !== page.id) {
            router.reload({ only: ['pages', 'backlinks', 'links'] });
        } else if (update.deleted) {
            setGone(true);
        } else {
            router.reload();
        }
    });
    const shown = viewing ?? page;
    // The ids come from the rendered headings, so the outline and the anchors never disagree.
    useLayoutEffect(() => {
        const headings = article.current?.querySelectorAll<HTMLElement>('h2[id], h3[id]') ?? [];
        setOutline(
            [...headings].map((heading) => ({
                id: heading.id,
                title: heading.textContent ?? '',
                depth: heading.tagName === 'H3' ? 3 : 2,
            })),
        );
    }, [shown.content]);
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
    const scope = {
        id: page.channel_id,
        scope: page.channel_visibility
            ? { id: page.channel_id ?? 0, name: '', visibility: page.channel_visibility }
            : undefined,
    };
    const editor =
        !viewing && page.revised_by
            ? authorName(page.revised_by.name, page.revised_by.by_agent, t('wiki.someone'))
            : null;
    const updated = date(viewing?.created_at ?? page.updated_at, { dateStyle: 'medium' });
    const backHref = from
        ? `/workspaces/${shell.workspace.id}/channels/${from.id}`
        : page.channel_id
          ? `${base}?channel=${page.channel_id}`
          : base;

    const properties = (
        <dl className="grid grid-cols-[6.5rem_minmax(0,1fr)] gap-x-3 text-[13px]">
            <dt className="flex min-h-8 items-center text-muted">{t('wiki.scope')}</dt>
            <dd className="flex min-h-8 min-w-0 items-center">
                <span className="truncate">
                    <ScopeMark group={scope} />
                    {page.channel_name ?? 'Workspace'}
                </span>
            </dd>
            {editor && (
                <>
                    <dt className="flex min-h-8 items-center text-muted">{t('wiki.edited_by')}</dt>
                    <dd className="flex min-h-8 min-w-0 items-center font-medium">
                        <span className="truncate">{editor}</span>
                    </dd>
                </>
            )}
            <dt className="flex min-h-8 items-center text-muted">{t('wiki.updated')}</dt>
            <dd className="flex min-h-8 items-center">{updated}</dd>
            <dt className="flex min-h-8 items-center text-muted">{t('wiki.revision_label')}</dt>
            <dd className="flex min-h-8 items-center tabular-nums">{shown.revision}</dd>
        </dl>
    );
    const citations = (
        <section className="flex flex-col gap-2">
            <h2 className={label}>{t('wiki.cited_by')}</h2>
            {backlinks.length === 0 ? (
                <p className="break-words text-[13px] text-muted">{t('wiki.no_citations', { title: page.title })}</p>
            ) : (
                <ul className="flex flex-col gap-1.5">
                    {backlinks.map((entry) => (
                        <li key={entry.id}>
                            <Link
                                href={`${base}/${entry.id}`}
                                className="flex min-h-11 flex-col justify-center rounded-lg border border-line px-3 py-2 hover:bg-canvas"
                            >
                                <span className="break-words text-[13px] font-semibold">{entry.title}</span>
                                <span className="truncate text-xs text-muted">{entry.summary}</span>
                            </Link>
                        </li>
                    ))}
                </ul>
            )}
        </section>
    );
    const history = (
        <details open={viewing !== null} className="group/revisions">
            <summary className="flex min-h-11 cursor-pointer list-none items-center gap-2 text-sm font-semibold [&::-webkit-details-marker]:hidden">
                <span
                    aria-hidden="true"
                    className="text-muted transition-[rotate] duration-150 ease-ui motion-reduce:transition-none group-open/revisions:rotate-90"
                >
                    ›
                </span>
                {t('wiki.revisions')}
                <span className="font-normal text-muted tabular-nums">{revisions.length}</span>
            </summary>
            {revisions.length >= 100 && <p className="text-xs text-muted">{t('wiki.revisions_limit')}</p>}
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
                                <span className="text-[13px]">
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
        </details>
    );
    const removal = !viewing && !gone && (
        <button type="button" disabled={busy} onClick={destroy} className={`${button} self-start text-danger`}>
            {t('wiki.delete_page')}
        </button>
    );

    return (
        <>
            <Head title={page.title} />
            <header className="flex min-h-14 shrink-0 items-center gap-1 border-b border-line px-2 min-[821px]:px-4">
                <Link
                    href={backHref}
                    className="flex min-h-11 min-w-0 shrink-0 items-center gap-1 rounded-lg px-2 text-sm text-muted hover:text-ink"
                >
                    <span aria-hidden="true">←</span>
                    <span className="max-w-40 truncate">
                        {from ? (from.visibility === 'private' ? from.name : `#${from.name}`) : 'Wiki'}
                    </span>
                </Link>
                <TreeToggle open={tree} onToggle={toggleTree} />
                <p className="hidden min-w-0 items-center gap-1.5 text-[13px] text-muted min-[821px]:flex">
                    <span aria-hidden="true">/</span>
                    <span className="shrink-0">
                        <ScopeMark group={scope} />
                        {page.channel_name ?? 'Workspace'}
                    </span>
                    <span aria-hidden="true">/</span>
                    <span className="truncate text-ink">{shown.title}</span>
                </p>
                {!viewing && !gone && (
                    <Link href={`${url}/edit`} className={`${button} ml-auto bg-panel`}>
                        {t('common.edit')}
                    </Link>
                )}
            </header>
            <div className="flex min-h-0 flex-1">
                {tree && <WikiTree pages={pages} scopes={scopes} base={base} current={page.id} />}
                <div className="min-w-0 flex-1 overflow-y-auto overscroll-contain bg-panel">
                    <div className="mx-auto flex max-w-[45rem] flex-col gap-4 px-4 pt-8 pb-16 min-[821px]:px-10 min-[821px]:pt-10">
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
                                className="flex flex-wrap items-center gap-2 rounded-lg border border-line bg-canvas p-3 text-sm"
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
                        <div className="flex flex-col gap-2.5">
                            <h1 className="font-display text-[28px] leading-tight font-bold tracking-tight [overflow-wrap:anywhere] min-[821px]:text-[32px]">
                                {shown.title}
                            </h1>
                            <p className="break-words text-base leading-relaxed text-muted">{shown.summary}</p>
                        </div>
                        <details
                            className={`group/details rounded-lg border border-line px-3 ${tree ? '' : 'min-[1100px]:hidden'}`}
                        >
                            <summary className="flex min-h-11 cursor-pointer list-none items-center gap-2 text-[13px] text-muted [&::-webkit-details-marker]:hidden">
                                <span className="min-w-0 truncate">
                                    {[editor, updated, t('wiki.revision_short', { revision: shown.revision })]
                                        .filter(Boolean)
                                        .join(' · ')}
                                </span>
                                <span className="ml-auto shrink-0">
                                    {t('wiki.details')}{' '}
                                    <span
                                        aria-hidden="true"
                                        className="inline-block transition-[rotate] duration-150 ease-ui motion-reduce:transition-none group-open/details:rotate-90"
                                    >
                                        ›
                                    </span>
                                </span>
                            </summary>
                            <div className="flex flex-col gap-4 pb-3">
                                {properties}
                                {citations}
                                {history}
                                {removal}
                            </div>
                        </details>
                        <article id="wiki-article" ref={article} className="border-t border-line pt-6">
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
                    </div>
                </div>
                {!tree && (
                    <aside
                        aria-label={t('wiki.details')}
                        className={`hidden w-72 shrink-0 flex-col gap-6 overflow-y-auto overscroll-contain border-l border-line bg-panel p-5 ${PANES}`}
                    >
                        {properties}
                        {outline.length > 0 && (
                            <nav aria-labelledby="wiki-outline" className="flex flex-col gap-0.5">
                                <h2 id="wiki-outline" className={`${label} mb-1.5`}>
                                    {t('wiki.outline')}
                                </h2>
                                {outline.map((section) => (
                                    <a
                                        key={section.id}
                                        href={`#${section.id}`}
                                        onClick={(event) => {
                                            // A hash in the address would become an Inertia history entry.
                                            event.preventDefault();
                                            document.getElementById(section.id)?.scrollIntoView({ block: 'start' });
                                        }}
                                        className={`flex min-h-8 items-center rounded-md py-1 pr-2 text-[13px] text-muted hover:bg-canvas hover:text-ink ${section.depth === 3 ? 'pl-5' : 'pl-2'}`}
                                    >
                                        <span className="line-clamp-2">{section.title}</span>
                                    </a>
                                ))}
                            </nav>
                        )}
                        {citations}
                        {history}
                        {removal}
                    </aside>
                )}
            </div>
        </>
    );
}

Show.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
