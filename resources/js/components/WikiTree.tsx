import { Link } from '@inertiajs/react';
import { useState } from 'react';

import { SidebarIcon } from '@/components/Icons';
import { PageIcon } from '@/components/WikiBody';
import { LockIcon } from '@/layouts/ShellLayout';
import { useI18n } from '@/lib/i18n';
import type { WikiListed, WikiScope } from '@/types/wiki';

const TREE_KEY = 'regents:wiki-tree';

/** The pane of the tree and the pane of a page's details never show together, so this width fits one of them. */
export const PANES = 'min-[1100px]:flex';

export type ScopeGroup = { id: number | null; scope: WikiScope | undefined; name: string; pages: WikiListed[] };

/** The pages by scope: the chosen channel first, otherwise the Workspace first, then the channels by name. */
export function groupByScope(pages: WikiListed[], scopes: WikiScope[], chosen: number | null = null): ScopeGroup[] {
    const groups = new Map<number | null, WikiListed[]>(chosen === null ? [] : [[chosen, []]]);
    for (const page of pages) {
        groups.set(page.channel_id, [...(groups.get(page.channel_id) ?? []), page]);
    }

    return [...groups]
        .map(([id, entries]) => {
            const scope = scopes.find((candidate) => candidate.id === id);

            return {
                id,
                scope,
                name: id === null ? 'Workspace' : (scope?.name ?? entries[0]?.channel_name ?? ''),
                pages: entries,
            };
        })
        .sort((a, b) =>
            chosen === null
                ? Number(a.id !== null) - Number(b.id !== null)
                : Number(b.id === chosen) - Number(a.id === chosen),
        );
}

export function ScopeMark({ group }: { group: Pick<ScopeGroup, 'id' | 'scope'> }) {
    if (group.id === null) {
        return null;
    }

    return (
        <span aria-hidden="true" className="mr-0.5 font-mono">
            {group.scope?.visibility === 'private' ? <LockIcon /> : '#'}
        </span>
    );
}

/** The tree open or hidden, kept per browser. It starts open. */
export function useWikiTree(): [boolean, () => void] {
    const [open, setOpen] = useState(() => {
        try {
            return localStorage.getItem(TREE_KEY) !== 'hidden';
        } catch {
            return true;
        }
    });
    const toggle = () => {
        const next = !open;
        try {
            if (next) {
                localStorage.removeItem(TREE_KEY);
            } else {
                localStorage.setItem(TREE_KEY, 'hidden');
            }
        } catch {
            // Private mode: the choice lasts until the reload.
        }
        setOpen(next);
    };

    return [open, toggle];
}

export function TreeToggle({ open, onToggle }: { open: boolean; onToggle: () => void }) {
    const { t } = useI18n();
    const label = t(open ? 'wiki.hide_tree' : 'wiki.show_tree');

    return (
        <button
            type="button"
            onClick={onToggle}
            aria-label={label}
            aria-pressed={open}
            aria-controls="wiki-tree"
            title={label}
            className={`hidden size-11 shrink-0 items-center justify-center rounded-xl text-muted transition-colors duration-150 ease-ui hover:bg-panel hover:text-ink aria-pressed:text-ink ${PANES}`}
        >
            <SidebarIcon />
        </button>
    );
}

export default function WikiTree({
    pages,
    scopes,
    base,
    current,
    chosen = null,
}: {
    pages: WikiListed[];
    scopes: WikiScope[];
    base: string;
    current?: number;
    chosen?: number | null;
}) {
    const { t } = useI18n();
    const groups = groupByScope(pages, scopes, chosen);

    return (
        <nav
            id="wiki-tree"
            aria-label={t('wiki.tree')}
            className={`hidden w-64 shrink-0 flex-col overflow-y-auto overscroll-contain border-r border-line px-2 pt-3 pb-8 ${PANES}`}
        >
            {groups.map((group) => (
                <details key={group.id ?? 'workspace'} open className="group/scope">
                    <summary className="flex min-h-9 cursor-pointer list-none items-center gap-1.5 rounded-md px-2 text-xs font-semibold text-muted hover:text-ink [&::-webkit-details-marker]:hidden">
                        <span
                            aria-hidden="true"
                            className="transition-[rotate] duration-150 ease-ui motion-reduce:transition-none group-open/scope:rotate-90"
                        >
                            ›
                        </span>
                        <span className="min-w-0 truncate">
                            <ScopeMark group={group} />
                            {group.name}
                        </span>
                        <span className="ml-auto font-normal tabular-nums">{group.pages.length}</span>
                    </summary>
                    <ul className="flex flex-col pb-2">
                        {group.pages.map((page) => (
                            <li key={page.id}>
                                <Link
                                    href={`${base}/${page.id}`}
                                    title={page.title}
                                    aria-current={page.id === current ? 'page' : undefined}
                                    className="flex min-h-9 items-center gap-2 rounded-md pr-2 pl-5 text-[13.5px] text-muted hover:bg-ink/5 hover:text-ink aria-[current=page]:bg-panel aria-[current=page]:font-medium aria-[current=page]:text-ink aria-[current=page]:shadow-[0_0_0_1px_var(--color-line)]"
                                >
                                    <PageIcon />
                                    <span className="min-w-0 truncate">{page.title}</span>
                                </Link>
                            </li>
                        ))}
                    </ul>
                </details>
            ))}
        </nav>
    );
}
