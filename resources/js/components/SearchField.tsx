import { router, usePage } from '@inertiajs/react';
import { type FormEvent, useEffect, useRef, useState } from 'react';

import { SearchIcon } from '@/components/Icons';
import { useI18n } from '@/lib/i18n';
import { forgetSearches, recentSearches } from '@/lib/recentSearches';
import type { Shell } from '@/types/shell';

type SearchProps = { shell: Shell; q?: string; conversation?: { channel: { id: number } } };

/** The search field of the shell. `/` and ⌘K (Ctrl+K) take the focus; with the field out of view (a phone on a page), they open the search page. */
export default function SearchField({ onOpen }: { onOpen: () => void }) {
    const page = usePage<SearchProps>();
    const { t } = useI18n();
    const { shell } = page.props;
    const base = `/workspaces/${shell.workspace.id}/search`;
    const [query, setQuery] = useState(page.component === 'search/Index' ? (page.props.q ?? '') : '');
    const input = useRef<HTMLInputElement>(null);
    const [recent, setRecent] = useState<string[] | null>(null);
    // `in:aqui` means the conversation on the screen.
    const here = page.component === 'channels/Show' ? page.props.conversation?.channel.id : undefined;

    useEffect(() => {
        const listen = (event: KeyboardEvent) => {
            const target = event.target as HTMLElement | null;
            const typing = target?.matches('input, textarea, select, [contenteditable=""], [contenteditable="true"]');
            const shortcut = event.key === '/' ? !typing : event.key === 'k' && (event.metaKey || event.ctrlKey);
            if (!shortcut || event.altKey) {
                return;
            }
            event.preventDefault();
            if (input.current && input.current.offsetParent !== null) {
                input.current.focus();
                input.current.select();
            } else {
                router.visit(base);
            }
        };
        document.addEventListener('keydown', listen);

        return () => document.removeEventListener('keydown', listen);
    }, [base]);

    const go = (text: string) => {
        setRecent(null);
        onOpen();
        router.get(base, { q: text.trim() || undefined, here });
    };
    const submit = (event: FormEvent) => {
        event.preventDefault();
        go(query);
    };
    const shortcut = (token: string) => {
        setQuery(`${token} `);
        input.current?.focus();
    };

    return (
        <form
            onSubmit={submit}
            role="search"
            className="relative px-2 pt-2"
            onBlur={(event) => !event.currentTarget.contains(event.relatedTarget) && setRecent(null)}
            onKeyDown={(event) => event.key === 'Escape' && setRecent(null)}
        >
            <label htmlFor="shell-search" className="sr-only">
                {t('search.label')}
            </label>
            <div className="flex min-h-11 items-center gap-2 rounded-lg border border-line bg-canvas px-3 text-muted focus-within:border-accent focus-within:ring-2 focus-within:ring-accent/30">
                <SearchIcon />
                <input
                    ref={input}
                    id="shell-search"
                    type="search"
                    value={query}
                    onChange={(event) => setQuery(event.target.value)}
                    onFocus={() => shell.recent_searches && setRecent(recentSearches(shell.workspace.id))}
                    placeholder={t('search.placeholder')}
                    aria-keyshortcuts="/ Control+K Meta+K"
                    className="min-w-0 flex-1 bg-transparent text-base text-ink outline-none placeholder:text-muted"
                />
                <kbd aria-hidden="true" className="compact:hidden rounded border border-line px-1.5 font-mono text-xs">
                    /
                </kbd>
            </div>
            {recent && query === '' && (
                <div className="absolute inset-x-2 top-full z-30 mt-1 flex flex-col gap-2 rounded-lg border border-line bg-panel p-2 shadow-lg">
                    <section aria-label={t('search.shortcuts')} className="flex flex-col">
                        <h2 className="px-2 py-1 text-xs font-semibold text-muted">{t('search.shortcuts')}</h2>
                        <Shortcut token="from:me" label={t('search.shortcut_me')} onPick={shortcut} />
                        {here !== undefined && (
                            <Shortcut
                                token={t('search.example_here')}
                                label={t('search.shortcut_here')}
                                onPick={shortcut}
                            />
                        )}
                    </section>
                    {recent.length > 0 && (
                        <section aria-label={t('search.recent')} className="flex flex-col">
                            <div className="flex items-center justify-between px-2">
                                <h2 className="py-1 text-xs font-semibold text-muted">{t('search.recent')}</h2>
                                <button
                                    type="button"
                                    onClick={() => {
                                        forgetSearches(shell.workspace.id);
                                        setRecent([]);
                                        input.current?.focus();
                                    }}
                                    className="min-h-8 rounded px-1 text-xs text-muted hover:text-ink"
                                >
                                    {t('search.forget')}
                                </button>
                            </div>
                            {recent.map((text) => (
                                <button
                                    key={text}
                                    type="button"
                                    onClick={() => go(text)}
                                    className="flex min-h-11 items-center gap-2 rounded-md px-2 text-left text-sm text-ink hover:bg-canvas"
                                >
                                    <SearchIcon />
                                    <span className="min-w-0 truncate">{text}</span>
                                </button>
                            ))}
                        </section>
                    )}
                </div>
            )}
        </form>
    );
}

function Shortcut({ token, label, onPick }: { token: string; label: string; onPick: (token: string) => void }) {
    return (
        <button
            type="button"
            onClick={() => onPick(token)}
            className="flex min-h-11 items-center justify-between gap-2 rounded-md px-2 text-left text-sm hover:bg-canvas"
        >
            <code className="font-mono text-ink">{token}</code>
            <span className="truncate text-muted">{label}</span>
        </button>
    );
}
