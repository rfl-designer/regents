import { router, usePage } from '@inertiajs/react';
import { type FormEvent, useEffect, useRef, useState } from 'react';

import { SearchIcon } from '@/components/Icons';
import { useI18n } from '@/lib/i18n';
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

    const submit = (event: FormEvent) => {
        event.preventDefault();
        onOpen();
        router.get(base, { q: query.trim() || undefined, here });
    };

    return (
        <form onSubmit={submit} role="search" className="px-2 pt-2">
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
                    placeholder={t('search.placeholder')}
                    aria-keyshortcuts="/ Control+K Meta+K"
                    className="min-w-0 flex-1 bg-transparent text-base text-ink outline-none placeholder:text-muted"
                />
                <kbd aria-hidden="true" className="compact:hidden rounded border border-line px-1.5 font-mono text-xs">
                    /
                </kbd>
            </div>
        </form>
    );
}
