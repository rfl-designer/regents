import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import type { FormEvent, ReactNode } from 'react';

import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import ShellLayout, { useShowChannelList } from '@/layouts/ShellLayout';
import type { Shell } from '@/types/shell';
import type { WikiPage, WikiScope, WikiUpdate } from '@/types/wiki';

type Props = { page: WikiPage | null; scopes: WikiScope[]; channel: number | null; title: string };

const field =
    'min-h-11 w-full min-w-0 rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';
const button =
    'flex min-h-11 shrink-0 items-center rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas disabled:opacity-60';

export default function Edit({ page, scopes, channel, title }: Props) {
    const { shell } = usePage<{ shell: Shell }>().props;
    const base = `/workspaces/${shell.workspace.id}/wiki`;
    const showChannelList = useShowChannelList();
    const form = useForm({
        title: page?.title ?? title,
        summary: page?.summary ?? '',
        content: page?.content ?? '',
        channel_id: page ? page.channel_id : channel,
        base_revision: page?.revision ?? 0,
    });
    useStreamEvent<WikiUpdate>('wiki.updated', (update) => {
        if (page && update.id === page.id) {
            router.reload({ only: ['page'] });
        }
    });
    const moved = page !== null && page.revision !== form.data.base_revision;
    const submit = (event: FormEvent) => {
        event.preventDefault();
        const options = { preserveScroll: true };
        if (page) {
            form.put(`${base}/${page.id}`, options);
        } else {
            form.post(base, options);
        }
    };
    const cancel = page ? `${base}/${page.id}` : channel ? `${base}?channel=${channel}` : base;

    return (
        <>
            <Head title={page ? `Editar ${page.title}` : 'Nova página'} />
            <header className="flex min-h-14 items-center gap-2 border-b border-line px-2 min-[821px]:px-4">
                <button
                    type="button"
                    onClick={showChannelList}
                    className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink min-[821px]:hidden"
                >
                    ← Voltar
                </button>
                <h1 className="truncate font-display text-lg font-semibold">
                    {page ? `Editar ${page.title}` : 'Nova página'}
                </h1>
            </header>
            <form onSubmit={submit} className="flex flex-col gap-4 overflow-y-auto p-4">
                {moved && (
                    <div role="alert" className="flex flex-col gap-2 rounded-lg border border-danger p-3 text-sm">
                        <p>
                            {form.errors.base_revision ??
                                `Alguém gravou a revisão ${page.revision} enquanto você edita. Seu texto continua aqui.`}
                        </p>
                        <details>
                            <summary className="min-h-11 cursor-pointer py-2 font-medium">
                                Ver o texto da revisão {page.revision}
                            </summary>
                            <p className="font-medium">{page.title}</p>
                            <p className="text-muted">{page.summary}</p>
                            <pre className="mt-2 max-h-64 overflow-auto whitespace-pre-wrap rounded-md border border-line p-2 font-mono text-xs">
                                {page.content}
                            </pre>
                        </details>
                        <p className="text-muted">
                            Junte as mudanças no seu texto e grave sobre a revisão {page.revision}. A revisão de outra
                            pessoa não se perde: ela fica no histórico.
                        </p>
                        <button
                            type="button"
                            onClick={() => {
                                form.setData('base_revision', page.revision);
                                form.clearErrors('base_revision');
                            }}
                            className={`${button} self-start`}
                        >
                            Usar a revisão {page.revision} como base
                        </button>
                    </div>
                )}
                <label className="flex flex-col gap-1 text-sm">
                    <span className="font-medium">Título</span>
                    <input
                        value={form.data.title}
                        onChange={(event) => form.setData('title', event.target.value)}
                        maxLength={120}
                        required
                        aria-invalid={form.errors.title ? true : undefined}
                        className={field}
                    />
                    <span className="text-muted">Outras páginas citam esta como [[Título]]. Sem colchetes.</span>
                    {form.errors.title && <span className="text-danger">{form.errors.title}</span>}
                </label>
                <label className="flex flex-col gap-1 text-sm">
                    <span className="font-medium">Resumo</span>
                    <input
                        value={form.data.summary}
                        onChange={(event) => form.setData('summary', event.target.value)}
                        maxLength={200}
                        required
                        aria-invalid={form.errors.summary ? true : undefined}
                        className={field}
                    />
                    <span className="text-muted">
                        Uma linha. O índice que os Agents recebem mostra só o título e o resumo.
                    </span>
                    {form.errors.summary && <span className="text-danger">{form.errors.summary}</span>}
                </label>
                {!page && (
                    <label className="flex flex-col gap-1 text-sm">
                        <span className="font-medium">Escopo</span>
                        <select
                            value={form.data.channel_id ?? ''}
                            onChange={(event) =>
                                form.setData('channel_id', event.target.value ? Number(event.target.value) : null)
                            }
                            className={field}
                        >
                            <option value="">Workspace: todos veem</option>
                            {scopes.map((scope) => (
                                <option key={scope.id} value={scope.id}>
                                    {scope.visibility === 'private' ? 'Canal privado ' : '#'}
                                    {scope.name}: quem vê o canal
                                </option>
                            ))}
                        </select>
                    </label>
                )}
                <label className="flex flex-col gap-1 text-sm">
                    <span className="font-medium">Conteúdo</span>
                    <textarea
                        value={form.data.content}
                        onChange={(event) => form.setData('content', event.target.value)}
                        rows={16}
                        aria-invalid={form.errors.content ? true : undefined}
                        className={`${field} py-2 font-mono text-sm`}
                    />
                    <span className="text-muted">Markdown. Cite outra página com [[Título]].</span>
                    {form.errors.content && <span className="text-danger">{form.errors.content}</span>}
                </label>
                <div className="flex flex-wrap gap-2">
                    <button
                        type="submit"
                        disabled={form.processing}
                        className="flex min-h-11 items-center rounded-lg bg-accent px-4 text-sm font-medium text-on-accent disabled:opacity-60"
                    >
                        {page ? 'Gravar' : 'Criar página'}
                    </button>
                    <Link href={cancel} className={button}>
                        Cancelar
                    </Link>
                </div>
            </form>
        </>
    );
}

Edit.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
