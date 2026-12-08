import { Head, Link, router, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import ShellLayout, { LockIcon, useShowChannelList } from '@/layouts/ShellLayout';
import type { Shell } from '@/types/shell';
import type { WikiEntry, WikiScope } from '@/types/wiki';

type Props = { pages: WikiEntry[]; scopes: WikiScope[]; channel: number | null };

export default function Index({ pages, scopes, channel }: Props) {
    const { shell } = usePage<{ shell: Shell }>().props;
    const base = `/workspaces/${shell.workspace.id}/wiki`;
    const showChannelList = useShowChannelList();
    useStreamEvent('wiki.updated', () => router.reload({ only: ['pages'] }));
    const groups = new Map<number | null, WikiEntry[]>();
    for (const page of pages) {
        groups.set(page.channel_id, [...(groups.get(page.channel_id) ?? []), page]);
    }
    const scopeOf = (id: number | null) => scopes.find((scope) => scope.id === id);

    return (
        <>
            <Head title="Wiki" />
            <header className="flex min-h-14 items-center gap-2 border-b border-line px-2 min-[821px]:px-4">
                <button
                    type="button"
                    onClick={showChannelList}
                    className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink min-[821px]:hidden"
                >
                    ← Voltar
                </button>
                <h1 className="truncate font-display text-lg font-semibold">Wiki</h1>
                <Link
                    href={`${base}/create${channel ? `?channel=${channel}` : ''}`}
                    className="ml-auto flex min-h-11 shrink-0 items-center rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas"
                >
                    Nova página
                </Link>
            </header>
            <div className="flex flex-col gap-6 overflow-y-auto p-4">
                <p className="max-w-prose text-sm text-muted">
                    O que o time e os Agents aprenderam, em páginas. Uma página do Workspace vale para todos; uma página
                    de canal fica com quem vê o canal. Os Agents leem e escrevem aqui pelas ferramentas wiki_*.
                </p>
                <label className="flex max-w-sm flex-col gap-1 text-sm">
                    <span className="font-medium">Escopo</span>
                    <select
                        value={channel ?? ''}
                        onChange={(event) =>
                            router.get(base, event.target.value ? { channel: event.target.value } : {}, {
                                preserveScroll: true,
                            })
                        }
                        className="min-h-11 rounded-lg border border-line bg-canvas px-3 text-base text-ink"
                    >
                        <option value="">Todos os escopos</option>
                        {scopes.map((scope) => (
                            <option key={scope.id} value={scope.id}>
                                Workspace e {scope.visibility === 'private' ? '' : '#'}
                                {scope.name}
                            </option>
                        ))}
                    </select>
                </label>
                {pages.length === 0 ? (
                    <p className="rounded-xl border border-dashed border-line p-6 text-center text-sm text-muted">
                        Nenhuma página ainda. Crie a primeira, ou peça a um Agent que registre aqui o que descobriu.
                    </p>
                ) : (
                    [...groups].map(([id, entries]) => {
                        const scope = scopeOf(id);

                        return (
                            <section key={id ?? 'workspace'} className="flex flex-col gap-1">
                                <h2 className="font-display text-base font-semibold">
                                    {id === null ? (
                                        'Workspace'
                                    ) : (
                                        <>
                                            <span aria-hidden="true" className="mr-1 font-mono text-muted">
                                                {scope?.visibility === 'private' ? <LockIcon /> : '#'}
                                            </span>
                                            {entries[0].channel_name}
                                        </>
                                    )}
                                </h2>
                                <ul className="flex flex-col">
                                    {entries.map((entry) => (
                                        <li key={entry.id}>
                                            <Link
                                                href={`${base}/${entry.id}`}
                                                className="flex min-h-11 flex-col justify-center rounded-lg px-2 py-1 hover:bg-canvas"
                                            >
                                                <span className="truncate text-sm font-medium">{entry.title}</span>
                                                <span className="line-clamp-2 text-xs text-muted">{entry.summary}</span>
                                            </Link>
                                        </li>
                                    ))}
                                </ul>
                            </section>
                        );
                    })
                )}
            </div>
        </>
    );
}

Index.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
