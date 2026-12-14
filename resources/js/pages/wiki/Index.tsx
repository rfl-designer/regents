import { Head, Link, router, usePage } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useState } from 'react';

import { PageIcon } from '@/components/WikiBody';
import WikiTree, { groupByScope, ScopeMark, TreeToggle, useWikiTree } from '@/components/WikiTree';
import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import ShellLayout, { BackToList } from '@/layouts/ShellLayout';
import { useI18n } from '@/lib/i18n';
import type { Shell } from '@/types/shell';
import { authorName, type WikiEntry, type WikiListed, type WikiScope } from '@/types/wiki';

type Props = {
    pages: WikiListed[];
    scopes: WikiScope[];
    channel: number | null;
    q: string;
    results: WikiEntry[] | null;
};

const back = 'flex min-h-11 min-w-0 items-center gap-1 rounded-lg px-2 text-sm text-muted hover:text-ink';
const row =
    'grid min-h-12 grid-cols-1 items-center gap-x-3 border-b border-line px-2 py-1.5 hover:bg-panel min-[640px]:grid-cols-[minmax(0,1fr)_10rem_11rem]';
const RECENT = 3;

function scopeLabel(page: WikiEntry) {
    return page.channel_name ? `#${page.channel_name}` : 'Workspace';
}

export default function Index({ pages, scopes, channel, q, results }: Props) {
    const { t, date } = useI18n();
    const { shell } = usePage<{ shell: Shell }>().props;
    const base = `/workspaces/${shell.workspace.id}/wiki`;
    const [query, setQuery] = useState(q);
    const [tree, toggleTree] = useWikiTree();
    useStreamEvent('wiki.updated', () => router.reload({ only: ['pages', 'results'] }));
    const chosen = scopes.find((scope) => scope.id === channel);
    const chosenEmpty = chosen && !pages.some((page) => page.channel_id === chosen.id);
    const recent = [...pages].sort((a, b) => b.updated_at.localeCompare(a.updated_at)).slice(0, RECENT);
    const ordered = groupByScope(pages, scopes, chosen?.id ?? null).flatMap((group) => group.pages);
    const visit = (data: { channel?: number | null; q?: string }) => {
        const next = { channel: channel ?? undefined, q: q || undefined, ...data };
        router.get(
            base,
            Object.fromEntries(
                Object.entries(next).filter(([, value]) => value !== undefined && value !== null && value !== ''),
            ),
            { preserveScroll: true },
        );
    };
    const search = (event: FormEvent) => {
        event.preventDefault();
        visit({ q: query.trim() });
    };
    const meta = (page: WikiListed) =>
        `${authorName(page.author, page.by_agent, t('wiki.someone'))} · ${date(page.updated_at, { dateStyle: 'medium' })}`;
    const heading = results
        ? results.length === 0
            ? t('wiki.none_for', { q })
            : results.length >= 20
              ? t('wiki.top_20', { q })
              : t('wiki.found', { count: results.length, q })
        : '';

    return (
        <>
            <Head title="Wiki" />
            <header className="flex min-h-14 shrink-0 items-center gap-1 border-b border-line px-2 min-[821px]:px-4">
                {chosen ? (
                    <Link href={`/workspaces/${shell.workspace.id}/channels/${chosen.id}`} className={back}>
                        <span aria-hidden="true">←</span>
                        <span className="truncate">
                            {chosen.visibility === 'private' ? chosen.name : `#${chosen.name}`}
                        </span>
                    </Link>
                ) : (
                    <BackToList className={`${back} min-[821px]:hidden`} />
                )}
                <TreeToggle open={tree} onToggle={toggleTree} />
                <h1 className="truncate px-1 font-display text-lg font-semibold">Wiki</h1>
                <Link
                    href={`${base}/create${channel ? `?channel=${channel}` : ''}`}
                    className="ml-auto flex min-h-11 shrink-0 items-center rounded-lg border border-line bg-panel px-4 text-sm font-medium hover:bg-canvas"
                >
                    {t('wiki.new_page')}
                </Link>
            </header>
            <div className="flex min-h-0 flex-1">
                {tree && <WikiTree pages={pages} scopes={scopes} base={base} chosen={chosen?.id ?? null} />}
                <div className="min-w-0 flex-1 overflow-y-auto overscroll-contain">
                    <div className="mx-auto flex max-w-5xl flex-col gap-8 px-4 pt-5 pb-16 min-[821px]:px-8">
                        <div className="flex flex-col gap-3">
                            <p className="max-w-prose text-sm text-muted">{t('wiki.intro')}</p>
                            <div className="flex flex-wrap items-center gap-2">
                                <form
                                    onSubmit={search}
                                    role="search"
                                    className="flex min-w-0 flex-1 basis-64 gap-2 text-sm"
                                >
                                    <label htmlFor="wiki-search" className="sr-only">
                                        {t('wiki.search')}
                                    </label>
                                    <input
                                        id="wiki-search"
                                        type="search"
                                        value={query}
                                        onChange={(event) => setQuery(event.target.value)}
                                        placeholder={t('wiki.search_placeholder')}
                                        className="min-h-11 w-full min-w-0 rounded-lg border border-line bg-canvas px-3 text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30"
                                    />
                                    <button
                                        type="submit"
                                        className="flex min-h-11 shrink-0 items-center rounded-lg border border-line bg-panel px-4 font-medium hover:bg-canvas"
                                    >
                                        {t('wiki.search')}
                                    </button>
                                </form>
                                <label className="flex min-w-0 flex-1 basis-48 text-sm">
                                    <span className="sr-only">{t('wiki.scope')}</span>
                                    <select
                                        value={channel ?? ''}
                                        onChange={(event) =>
                                            visit({ channel: event.target.value ? Number(event.target.value) : null })
                                        }
                                        className="select-chevron min-h-11 w-full min-w-0 rounded-lg border border-line pl-3 text-ink"
                                    >
                                        <option value="">{t('wiki.all_scopes')}</option>
                                        {scopes.map((scope) => (
                                            <option key={scope.id} value={scope.id}>
                                                {t('wiki.workspace_and', {
                                                    scope:
                                                        scope.visibility === 'private'
                                                            ? t('wiki.scope_private', { name: scope.name })
                                                            : `#${scope.name}`,
                                                })}
                                            </option>
                                        ))}
                                    </select>
                                </label>
                            </div>
                        </div>
                        {results ? (
                            <section className="flex flex-col gap-2" aria-labelledby="wiki-results">
                                <div className="flex flex-wrap items-center gap-2">
                                    <h2
                                        id="wiki-results"
                                        className="min-w-0 flex-1 break-words font-display text-base font-semibold"
                                    >
                                        {heading}
                                    </h2>
                                    <button
                                        type="button"
                                        onClick={() => {
                                            setQuery('');
                                            visit({ q: '' });
                                        }}
                                        className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink"
                                    >
                                        {t('wiki.clear_search')}
                                    </button>
                                </div>
                                <ul className="flex flex-col border-t border-line">
                                    {results.map((entry) => (
                                        <li key={entry.id}>
                                            <Link
                                                href={`${base}/${entry.id}`}
                                                className="flex min-h-12 flex-col justify-center border-b border-line px-2 py-2 hover:bg-panel"
                                            >
                                                <span className="break-words text-sm font-medium">{entry.title}</span>
                                                <span className="line-clamp-2 break-words text-xs text-muted">
                                                    {scopeLabel(entry)} · {entry.summary}
                                                </span>
                                            </Link>
                                        </li>
                                    ))}
                                </ul>
                            </section>
                        ) : pages.length === 0 && !chosen ? (
                            <p className="rounded-xl border border-dashed border-line p-6 text-center text-sm text-muted">
                                {t('wiki.no_pages')}
                            </p>
                        ) : (
                            <>
                                {recent.length > 0 && (
                                    <section className="flex flex-col gap-3" aria-labelledby="wiki-recent">
                                        <h2 id="wiki-recent" className="font-display text-sm font-semibold">
                                            {t('wiki.recent')}
                                        </h2>
                                        <ul className="-mx-4 flex snap-x snap-mandatory scroll-px-4 gap-3 overflow-x-auto px-4 pb-1 [scrollbar-width:none] min-[821px]:mx-0 min-[821px]:grid min-[821px]:grid-cols-[repeat(auto-fill,minmax(12rem,1fr))] min-[821px]:overflow-visible min-[821px]:px-0">
                                            {recent.map((page) => (
                                                <li
                                                    key={page.id}
                                                    className="w-[78%] shrink-0 snap-start min-[821px]:w-auto"
                                                >
                                                    <Link
                                                        href={`${base}/${page.id}`}
                                                        className="flex h-full min-h-36 flex-col gap-1.5 rounded-xl border border-line bg-panel p-3.5 transition-[border-color,box-shadow] duration-150 ease-ui hover:border-muted/40 hover:shadow-[0_4px_12px_rgb(15_23_42/0.06)]"
                                                    >
                                                        <span className="flex min-w-0 items-center gap-1 text-xs text-muted">
                                                            <PageIcon />
                                                            <span className="truncate">{scopeLabel(page)}</span>
                                                        </span>
                                                        <span className="line-clamp-2 font-display text-[15px] leading-snug font-semibold [overflow-wrap:anywhere]">
                                                            {page.title}
                                                        </span>
                                                        <span className="line-clamp-3 text-[13px] text-muted [overflow-wrap:anywhere]">
                                                            {page.summary}
                                                        </span>
                                                        <span className="mt-auto truncate pt-1 text-xs text-muted">
                                                            {meta(page)}
                                                        </span>
                                                    </Link>
                                                </li>
                                            ))}
                                        </ul>
                                    </section>
                                )}
                                <section className="flex flex-col gap-3" aria-labelledby="wiki-all">
                                    <h2 id="wiki-all" className="font-display text-sm font-semibold">
                                        {t('wiki.all_pages')}{' '}
                                        <span className="font-sans font-normal text-muted tabular-nums">
                                            {pages.length}
                                        </span>
                                    </h2>
                                    {chosenEmpty && (
                                        <p className="text-sm text-muted">
                                            {t('wiki.channel_empty')}{' '}
                                            <Link
                                                href={`${base}/create?channel=${chosen.id}`}
                                                className="text-accent underline"
                                            >
                                                {t('wiki.create_first')}
                                            </Link>
                                        </p>
                                    )}
                                    <ul className="flex flex-col border-t border-line">
                                        {ordered.map((page) => (
                                            <li key={page.id}>
                                                <Link href={`${base}/${page.id}`} className={row}>
                                                    <span className="truncate text-sm font-medium" title={page.title}>
                                                        {page.title}
                                                    </span>
                                                    <span className="hidden truncate text-xs text-muted min-[640px]:block">
                                                        <ScopeMark
                                                            group={{
                                                                id: page.channel_id,
                                                                scope: scopes.find(
                                                                    (scope) => scope.id === page.channel_id,
                                                                ),
                                                            }}
                                                        />
                                                        {page.channel_name ?? 'Workspace'}
                                                    </span>
                                                    <span className="truncate text-xs text-muted">
                                                        <span className="min-[640px]:hidden">
                                                            {scopeLabel(page)} ·{' '}
                                                        </span>
                                                        {meta(page)}
                                                    </span>
                                                </Link>
                                            </li>
                                        ))}
                                    </ul>
                                </section>
                            </>
                        )}
                    </div>
                </div>
            </div>
        </>
    );
}

Index.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
