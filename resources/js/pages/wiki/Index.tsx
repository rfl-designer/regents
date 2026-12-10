import { Head, Link, router, usePage } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useState } from 'react';

import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import ShellLayout, { BackToList, LockIcon } from '@/layouts/ShellLayout';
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
const row = 'flex min-h-11 flex-col justify-center rounded-lg px-2 py-1 hover:bg-canvas';

function ScopeMark({ scope }: { scope: WikiScope | undefined }) {
    return (
        <span aria-hidden="true" className="mr-1 font-mono text-muted">
            {scope?.visibility === 'private' ? <LockIcon /> : '#'}
        </span>
    );
}

export default function Index({ pages, scopes, channel, q, results }: Props) {
    const { t, date } = useI18n();
    const { shell } = usePage<{ shell: Shell }>().props;
    const base = `/workspaces/${shell.workspace.id}/wiki`;
    const [query, setQuery] = useState(q);
    useStreamEvent('wiki.updated', () => router.reload({ only: ['pages', 'results'] }));
    const scopeOf = (id: number | null) => scopes.find((scope) => scope.id === id);
    const chosen = scopeOf(channel);
    const groups = new Map<number | null, WikiListed[]>(chosen ? [[chosen.id, []]] : []);
    for (const page of pages) {
        groups.set(page.channel_id, [...(groups.get(page.channel_id) ?? []), page]);
    }
    // With a channel chosen, its pages come first; otherwise the Workspace comes first.
    const sorted = [...groups].sort(([a], [b]) =>
        chosen ? Number(b === chosen.id) - Number(a === chosen.id) : Number(a !== null) - Number(b !== null),
    );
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

    return (
        <>
            <Head title="Wiki" />
            <header className="flex min-h-14 items-center gap-2 border-b border-line px-2 min-[821px]:px-4">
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
                <h1 className="truncate font-display text-lg font-semibold">Wiki</h1>
                <Link
                    href={`${base}/create${channel ? `?channel=${channel}` : ''}`}
                    className="ml-auto flex min-h-11 shrink-0 items-center rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas"
                >
                    {t('wiki.new_page')}
                </Link>
            </header>
            <div className="flex max-w-3xl flex-col gap-6 overflow-y-auto p-4">
                <p className="max-w-prose text-sm text-muted">{t('wiki.intro')}</p>
                <div className="flex flex-wrap items-end gap-3">
                    <form
                        onSubmit={search}
                        role="search"
                        className="flex min-w-0 flex-1 basis-64 flex-col gap-1 text-sm"
                    >
                        <label htmlFor="wiki-search" className="font-medium">
                            {t('wiki.search')}
                        </label>
                        <div className="flex gap-2">
                            <input
                                id="wiki-search"
                                type="search"
                                value={query}
                                onChange={(event) => setQuery(event.target.value)}
                                placeholder={t('wiki.search_placeholder')}
                                className="min-h-11 w-full min-w-0 rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30"
                            />
                            <button
                                type="submit"
                                className="flex min-h-11 shrink-0 items-center rounded-lg border border-line px-4 font-medium hover:bg-canvas"
                            >
                                {t('wiki.search')}
                            </button>
                        </div>
                    </form>
                    <label className="flex min-w-0 flex-1 basis-48 flex-col gap-1 text-sm">
                        <span className="font-medium">{t('wiki.scope')}</span>
                        <select
                            value={channel ?? ''}
                            onChange={(event) =>
                                visit({ channel: event.target.value ? Number(event.target.value) : null })
                            }
                            className="min-h-11 rounded-lg border border-line bg-canvas px-3 text-base text-ink"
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
                {results && (
                    <section className="flex flex-col gap-1" aria-labelledby="wiki-results">
                        <div className="flex flex-wrap items-center gap-2">
                            <h2
                                id="wiki-results"
                                className="min-w-0 flex-1 break-words font-display text-base font-semibold"
                            >
                                {results.length === 0
                                    ? t('wiki.none_for', { q })
                                    : results.length >= 20
                                      ? t('wiki.top_20', { q })
                                      : t('wiki.found', { count: results.length, q })}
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
                        <ul className="flex flex-col">
                            {results.map((entry) => (
                                <li key={entry.id}>
                                    <Link href={`${base}/${entry.id}`} className={row}>
                                        <span className="break-words text-sm font-medium">{entry.title}</span>
                                        <span className="line-clamp-2 break-words text-xs text-muted">
                                            {entry.channel_name ? `#${entry.channel_name}` : 'Workspace'} ·{' '}
                                            {entry.summary}
                                        </span>
                                    </Link>
                                </li>
                            ))}
                        </ul>
                    </section>
                )}
                {results ? null : pages.length === 0 && !chosen ? (
                    <p className="rounded-xl border border-dashed border-line p-6 text-center text-sm text-muted">
                        {t('wiki.no_pages')}
                    </p>
                ) : (
                    sorted.map(([id, entries]) => {
                        const scope = scopeOf(id);

                        return (
                            <section key={id ?? 'workspace'} className="flex flex-col gap-1">
                                <h2 className="break-words font-display text-base font-semibold">
                                    {id === null ? (
                                        'Workspace'
                                    ) : (
                                        <>
                                            <ScopeMark scope={scope} />
                                            {scope?.name ?? entries[0]?.channel_name}
                                        </>
                                    )}
                                </h2>
                                {entries.length === 0 ? (
                                    <p className="px-2 text-sm text-muted">
                                        {t('wiki.channel_empty')}{' '}
                                        <Link href={`${base}/create?channel=${id}`} className="text-accent underline">
                                            {t('wiki.create_first')}
                                        </Link>
                                    </p>
                                ) : (
                                    <ul className="flex flex-col">
                                        {entries.map((entry) => (
                                            <li key={entry.id}>
                                                <Link href={`${base}/${entry.id}`} className={row}>
                                                    <span className="break-words text-sm font-medium">
                                                        {entry.title}
                                                    </span>
                                                    <span className="line-clamp-2 break-words text-xs text-muted">
                                                        {entry.summary}
                                                    </span>
                                                    <span className="text-xs text-muted">
                                                        {authorName(entry.author, entry.by_agent, t('wiki.someone'))} ·{' '}
                                                        {date(entry.updated_at)}
                                                    </span>
                                                </Link>
                                            </li>
                                        ))}
                                    </ul>
                                )}
                            </section>
                        );
                    })
                )}
            </div>
        </>
    );
}

Index.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
