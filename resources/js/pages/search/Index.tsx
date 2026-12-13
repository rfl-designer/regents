import { Head, Link, router, usePage } from '@inertiajs/react';
import { type FormEvent, Fragment, type ReactNode, useEffect, useState } from 'react';

import { PaperclipIcon, SearchIcon } from '@/components/Icons';
import ShellLayout, { BackToList } from '@/layouts/ShellLayout';
import { isPreviewable } from '@/lib/attachments';
import { formatNumber, type Locale, useI18n } from '@/lib/i18n';
import { rememberSearch } from '@/lib/recentSearches';
import type { SearchResult } from '@/types/search';
import { authorName } from '@/types/search';
import type { Part } from '@/types/search';
import type { Shell } from '@/types/shell';

type Props = {
    q: string;
    channel: string;
    from: string;
    after: string;
    before: string;
    order: 'date' | 'relevance';
    page: number;
    here: number | null;
    searched: boolean;
    results: SearchResult[];
    has_more: boolean;
};

const field =
    'min-h-11 w-full min-w-0 rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';
const back = 'flex min-h-11 min-w-0 items-center gap-1 rounded-lg px-2 text-sm text-muted hover:text-ink';
const KIB = 1024;

function size(bytes: number, locale: Locale): string {
    if (bytes < KIB) {
        return `${bytes} B`;
    }
    const units = ['KB', 'MB', 'GB'];
    let value = bytes / KIB;
    let unit = 0;
    while (value >= KIB && unit < units.length - 1) {
        value /= KIB;
        unit += 1;
    }

    return `${formatNumber(locale, value, { maximumFractionDigits: 1 })} ${units[unit]}`;
}

/** The text with the words found in `<mark>`. React escapes the text: it never becomes HTML. */
/** `breakable` lets a file name break after `-`, `_` and `.` before it breaks inside a word. */
function Marked({ parts, breakable = false }: { parts: Part[]; breakable?: boolean }) {
    const text = (value: string) =>
        breakable
            ? value.split(/(?<=[-_.])/).map((piece, index) => (
                  <Fragment key={index}>
                      {index > 0 && <wbr />}
                      {piece}
                  </Fragment>
              ))
            : value;

    return (
        <>
            {parts.map((part, index) =>
                part.hit ? (
                    <mark key={index} className="rounded bg-accent/25 px-0.5 text-ink">
                        {text(part.text)}
                    </mark>
                ) : (
                    <span key={index}>{text(part.text)}</span>
                ),
            )}
        </>
    );
}

export default function Index(props: Props) {
    const { q, channel, from, after, before, order, page, here, searched, results, has_more } = props;
    const { shell } = usePage<{ shell: Shell }>().props;
    const { t } = useI18n();
    const base = `/workspaces/${shell.workspace.id}/search`;
    useEffect(() => {
        if (shell.recent_searches) {
            rememberSearch(shell.workspace.id, q);
        }
    }, [shell.recent_searches, shell.workspace.id, q]);
    const [form, setForm] = useState({ q, channel, from, after, before, order });
    const active = [channel, from, after, before].filter(Boolean).length + (order === 'relevance' ? 1 : 0);
    // On a phone the filters would push the first result below the fold: after a search they fold into one button.
    const [filtersOpen, setFiltersOpen] = useState(!searched);
    const folded = filtersOpen ? '' : 'compact:hidden short:hidden';
    const set = (name: keyof typeof form) => (event: { target: { value: string } }) =>
        setForm({ ...form, [name]: event.target.value });
    const visit = (data: Record<string, string | number | null | undefined>) =>
        router.get(base, Object.fromEntries(Object.entries({ here, ...data }).filter(([, value]) => value)), {
            preserveScroll: true,
        });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        visit({ ...form, q: form.q.trim(), order: form.order === 'relevance' ? 'relevance' : null });
    };
    const again = (changes: { page?: number }) =>
        visit({ q, channel, from, after, before, order: order === 'relevance' ? order : null, ...changes });

    return (
        <>
            <Head title={q ? t('search.title_for', { q }) : t('search.title')} />
            <header className="flex min-h-14 items-center gap-2 border-b border-line px-2 min-[821px]:px-4">
                <BackToList className={`${back} min-[821px]:hidden`} />
                <h1 className="truncate font-display text-lg font-semibold">{t('search.title')}</h1>
            </header>
            <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-4">
                <form onSubmit={submit} role="search" className="@container flex max-w-4xl flex-col gap-3">
                    <div className="flex gap-2">
                        <label htmlFor="search-q" className="sr-only">
                            {t('search.words')}
                        </label>
                        <input
                            id="search-q"
                            type="search"
                            // eslint-disable-next-line jsx-a11y/no-autofocus -- the page exists to type here.
                            autoFocus={!searched}
                            value={form.q}
                            onChange={set('q')}
                            placeholder={t('search.words_placeholder')}
                            className={field}
                        />
                        <button
                            type="submit"
                            className="flex min-h-11 shrink-0 items-center gap-2 rounded-lg bg-accent px-4 font-medium text-on-accent press"
                        >
                            <SearchIcon />
                            {t('search.submit')}
                        </button>
                    </div>
                    {!filtersOpen && (
                        <button
                            type="button"
                            aria-expanded={false}
                            aria-controls="search-filters"
                            onClick={() => setFiltersOpen(true)}
                            className="hidden min-h-11 self-start items-center rounded-lg border border-line px-3 text-sm text-muted transition-colors duration-200 ease-ui hover:text-ink compact:flex short:flex"
                        >
                            {active > 0 ? t('search.filters_active', { count: active }) : t('search.filters')}
                        </button>
                    )}
                    <div id="search-filters" className={`grid grid-cols-2 gap-3 @4xl:grid-cols-5 ${folded}`}>
                        <label className="flex min-w-0 flex-col gap-1 text-sm">
                            <span className="font-medium">{t('search.conversation')}</span>
                            <input
                                value={form.channel}
                                onChange={set('channel')}
                                placeholder={t('search.conversation_placeholder')}
                                className={field}
                            />
                        </label>
                        <label className="flex min-w-0 flex-col gap-1 text-sm">
                            <span className="font-medium">{t('search.author')}</span>
                            <input
                                value={form.from}
                                onChange={set('from')}
                                placeholder={t('search.author_placeholder')}
                                className={field}
                            />
                        </label>
                        <label className="flex min-w-0 flex-col gap-1 text-sm">
                            <span className="font-medium">{t('search.after')}</span>
                            <input type="date" value={form.after} onChange={set('after')} className={field} />
                        </label>
                        <label className="flex min-w-0 flex-col gap-1 text-sm">
                            <span className="font-medium">{t('search.before')}</span>
                            <input type="date" value={form.before} onChange={set('before')} className={field} />
                        </label>
                        <label className="col-span-2 flex min-w-0 flex-col gap-1 text-sm @4xl:col-span-1">
                            <span className="font-medium">{t('search.order')}</span>
                            <select value={form.order} onChange={set('order')} className={field}>
                                <option value="date">{t('search.order_date')}</option>
                                <option value="relevance">{t('search.order_relevance')}</option>
                            </select>
                        </label>
                    </div>
                    <p className={`text-xs text-muted ${folded}`}>
                        {t('search.help_before')} <code className="font-mono">{t('search.example_channel')}</code>,{' '}
                        <code className="font-mono">{t('search.example_author')}</code>,{' '}
                        <code className="font-mono">from:me</code>,{' '}
                        <code className="font-mono">{t('search.example_here')}</code>,{' '}
                        <code className="font-mono">after:2026-12-01</code> {t('search.help_and')}{' '}
                        <code className="font-mono">before:2026-12-31</code>
                        {t('search.help_after')}
                    </p>
                </form>
                {!searched ? (
                    <p className="max-w-prose text-sm text-muted">{t('search.intro')}</p>
                ) : results.length === 0 ? (
                    <p className="flex max-w-4xl flex-col items-center gap-2 rounded-xl border border-dashed border-line p-6 text-center text-sm text-muted">
                        <span className="flex size-10 items-center justify-center rounded-full bg-accent/10 text-accent">
                            <SearchIcon />
                        </span>
                        {page > 1 ? t('search.no_more') : t('search.none')}
                    </p>
                ) : (
                    <section aria-label={t('search.results')} className="flex max-w-4xl flex-col gap-1">
                        <ul className="flex flex-col divide-y divide-line">
                            {results.map((result) => (
                                <li key={result.id}>
                                    <Result result={result} />
                                </li>
                            ))}
                        </ul>
                        {(page > 1 || has_more) && (
                            <nav
                                aria-label={t('search.pages')}
                                className="flex items-center justify-between pt-2 text-sm"
                            >
                                {page > 1 ? (
                                    <button
                                        type="button"
                                        onClick={() => again({ page: page - 1 })}
                                        className="flex min-h-11 items-center rounded-lg border border-line px-4 hover:bg-canvas"
                                    >
                                        {t('search.previous')}
                                    </button>
                                ) : (
                                    <span />
                                )}
                                {has_more && (
                                    <button
                                        type="button"
                                        onClick={() => again({ page: page + 1 })}
                                        className="flex min-h-11 items-center rounded-lg border border-line px-4 hover:bg-canvas"
                                    >
                                        {t('search.next')}
                                    </button>
                                )}
                            </nav>
                        )}
                    </section>
                )}
            </div>
        </>
    );
}

function Result({ result }: { result: SearchResult }) {
    const { date, locale, t } = useI18n();

    return (
        <Link href={result.href} className="flex min-w-0 flex-col gap-1 rounded-lg px-2 py-3 hover:bg-canvas">
            <span className="flex flex-wrap items-baseline gap-x-2 text-xs text-muted">
                <span className="break-words font-medium text-ink">{result.conversation}</span>
                <span className="break-words">{authorName(result.author)}</span>
                <time dateTime={result.created_at}>{date(result.created_at)}</time>
                {result.edited_at && <span title={date(result.edited_at)}>{t('message.edited')}</span>}
            </span>
            {(result.snippet.parts.length > 0 || result.files.length === 0) && (
                <span className="break-words text-sm">
                    {result.snippet.before && '…'}
                    <Marked parts={result.snippet.parts} />
                    {result.snippet.after && '…'}
                </span>
            )}
            {result.files.length > 0 && (
                <span className="flex flex-wrap gap-2">
                    {result.files.map((file) => (
                        <span
                            key={file.id}
                            className="flex min-w-0 max-w-full items-center gap-2 rounded-md border border-line bg-panel py-1 pr-2 pl-1 text-xs"
                        >
                            {isPreviewable(file.content_type) ? (
                                <img
                                    src={file.url}
                                    alt=""
                                    loading="lazy"
                                    className="h-16 w-24 shrink-0 rounded bg-ink/5 object-contain"
                                />
                            ) : (
                                <span className="flex size-10 shrink-0 items-center justify-center rounded bg-canvas text-muted">
                                    <PaperclipIcon />
                                </span>
                            )}
                            <span className="min-w-0 [overflow-wrap:anywhere]">
                                <Marked parts={file.marked} breakable />
                            </span>
                            <span className="shrink-0 text-muted">{size(file.size, locale)}</span>
                        </span>
                    ))}
                </span>
            )}
        </Link>
    );
}

Index.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
