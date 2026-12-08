import { Head, Link, router, useForm, useHttp, usePage } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useState } from 'react';

import WikiBody, { type WikiLink } from '@/components/WikiBody';
import { useDraft, useUnsavedGuard } from '@/hooks/useUnsavedGuard';
import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import ShellLayout from '@/layouts/ShellLayout';
import type { Shell } from '@/types/shell';
import { authorName, type WikiPage, type WikiScope, type WikiUpdate } from '@/types/wiki';

type Props = {
    page: WikiPage | null;
    scopes: WikiScope[];
    channel: number | null;
    title: string;
    backlinks: number;
    missing: boolean;
};

/** `CONTENT_LIMIT` of src/actions/wiki.rs. */
const CONTENT_LIMIT = 100_000;

const field =
    'min-h-11 w-full min-w-0 rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';
const button =
    'flex min-h-11 shrink-0 items-center rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas disabled:opacity-60';

export default function Edit({ page, scopes, channel, title, backlinks, missing }: Props) {
    const { shell } = usePage<{ shell: Shell }>().props;
    const base = `/workspaces/${shell.workspace.id}/wiki`;
    const form = useForm({
        title: page?.title ?? title,
        summary: page?.summary ?? '',
        content: page?.content ?? '',
        channel_id: page ? page.channel_id : channel,
        base_revision: page?.revision ?? 0,
    });
    const [opened, setOpened] = useState({
        title: form.data.title,
        summary: form.data.summary,
        content: form.data.content,
    });
    // The text you opened goes with the draft, so "Continuar" after a recovery still tells your changes apart.
    const draft = useDraft(
        `wiki-draft:${shell.member.id}:${page?.id ?? `new:${channel ?? ''}:${title}`}`,
        { ...form.data, opened },
        form.isDirty,
        ({ opened: kept, ...saved }) => {
            form.setData(saved);
            if (kept) {
                setOpened(kept);
            }
        },
    );
    const discardDraft = () => {
        form.reset();
        draft.forget();
    };
    const contentBytes = new TextEncoder().encode(form.data.content).length;
    const [gone, setGone] = useState(false);
    useStreamEvent<WikiUpdate>('wiki.updated', (update) => {
        if (!page || update.id !== page.id) {
            return;
        }
        // A reload of a deleted page is a 404 that throws the text away: keep the form instead.
        if (update.deleted) {
            setGone(true);
        } else {
            router.reload({ only: ['page'] });
        }
    });
    useUnsavedGuard(form.isDirty && !form.processing, draft.forget);
    const preview = useHttp<{ content: string; channel_id: number | null }, { links: WikiLink[] }>({
        content: '',
        channel_id: null,
    });
    const [previewed, setPreviewed] = useState<{ content: string; links: WikiLink[] } | null>(null);
    const showPreview = () => {
        const content = form.data.content;
        preview.transform(() => ({ content, channel_id: form.data.channel_id }));
        void preview.post(`${base}/previews`).then((response) => setPreviewed({ content, links: response.links }));
    };
    const moved = page !== null && !gone && page.revision !== form.data.base_revision;
    const submit = (event: FormEvent) => {
        event.preventDefault();
        const options = { preserveScroll: true, onSuccess: draft.forget };
        if (page && !gone) {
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
                <Link
                    href={cancel}
                    className="flex min-h-11 shrink-0 items-center gap-1 rounded-lg px-2 text-sm text-muted hover:text-ink"
                >
                    <span aria-hidden="true">←</span>Voltar
                </Link>
                <h1 className="truncate font-display text-lg font-semibold">
                    {page ? 'Editar página' : 'Nova página'}
                </h1>
            </header>
            <form onSubmit={submit} className="flex max-w-3xl flex-col gap-4 overflow-y-auto px-4 pt-4">
                {draft.recovered && (
                    <div
                        role="status"
                        className="flex flex-wrap items-center gap-2 rounded-lg border border-line p-3 text-sm"
                    >
                        <p className="min-w-0 flex-1">Rascunho recuperado: o texto que você não gravou voltou.</p>
                        <button type="button" onClick={discardDraft} className={button}>
                            Descartar rascunho
                        </button>
                    </div>
                )}
                {!page && missing && (
                    <p className="text-sm text-muted">Não há página com o título “{title}”. Você pode criá-la.</p>
                )}
                {gone && (
                    <div role="alert" className="flex flex-col gap-2 rounded-lg border border-danger p-3 text-sm">
                        <p>
                            Outra pessoa apagou esta página agora. Seu texto continua aqui: “Criar a página de novo”
                            grava o texto como uma página nova.
                        </p>
                    </div>
                )}
                {moved && (
                    <div role="alert" className="flex flex-col gap-2 rounded-lg border border-danger p-3 text-sm">
                        <p>
                            {form.errors.base_revision ??
                                `${page.revised_by ? authorName(page.revised_by.name, page.revised_by.by_agent) : 'Outra pessoa'} gravou a revisão ${page.revision} enquanto você edita. Seu texto continua aqui.`}
                        </p>
                        <details>
                            <summary className="min-h-11 cursor-pointer py-2 font-medium">
                                Ver o texto da revisão {page.revision}
                            </summary>
                            <p className="break-words font-medium">{page.title}</p>
                            <p className="break-words text-muted">{page.summary}</p>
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
                                // A field you did not touch takes the new text; a field you changed keeps yours.
                                const take = (field: 'title' | 'summary' | 'content') =>
                                    form.data[field] === opened[field] ? page[field] : form.data[field];
                                form.setData({
                                    ...form.data,
                                    title: take('title'),
                                    summary: take('summary'),
                                    content: take('content'),
                                    base_revision: page.revision,
                                });
                                setOpened({ title: page.title, summary: page.summary, content: page.content });
                                form.clearErrors('base_revision');
                            }}
                            className={`${button} self-start`}
                        >
                            Continuar a partir da revisão {page.revision}
                        </button>
                    </div>
                )}
                <label className="flex flex-col gap-1 text-sm">
                    <span className="flex justify-between gap-2">
                        <span className="font-medium">Título</span>
                        <span className="text-muted">{form.data.title.length} de 120</span>
                    </span>
                    <input
                        value={form.data.title}
                        onChange={(event) => form.setData('title', event.target.value)}
                        maxLength={120}
                        required
                        aria-label="Título"
                        autoFocus={!page}
                        aria-invalid={form.errors.title ? true : undefined}
                        className={field}
                    />
                    <span className="text-muted">Outras páginas citam esta como [[Título]]. Sem colchetes.</span>
                    {page && backlinks > 0 && form.data.title.trim() !== page.title && (
                        <span role="status" className="text-danger">
                            {backlinks === 1
                                ? '1 página cita o título antigo; o link dela deixa de abrir esta página.'
                                : `${backlinks} páginas citam o título antigo; os links delas deixam de abrir esta página.`}
                        </span>
                    )}
                    {form.errors.title && <span className="text-danger">{form.errors.title}</span>}
                </label>
                <label className="flex flex-col gap-1 text-sm">
                    <span className="flex justify-between gap-2">
                        <span className="font-medium">Resumo</span>
                        <span className="text-muted">{form.data.summary.length} de 200</span>
                    </span>
                    {/* One line, so a line break of a paste becomes a space; the box wraps so the whole line shows. */}
                    <textarea
                        value={form.data.summary}
                        onChange={(event) => form.setData('summary', event.target.value.replace(/\s*\n\s*/g, ' '))}
                        onKeyDown={(event) => event.key === 'Enter' && event.preventDefault()}
                        maxLength={200}
                        rows={3}
                        required
                        aria-label="Resumo"
                        aria-invalid={form.errors.summary ? true : undefined}
                        className={`${field} resize-none py-2`}
                    />
                    <span className="text-muted">
                        Uma linha. O índice que os Agents recebem mostra só o título e o resumo.
                    </span>
                    {form.errors.summary && <span className="text-danger">{form.errors.summary}</span>}
                </label>
                {page && (
                    <p className="text-sm text-muted">
                        Escopo: {page.channel_name ? `#${page.channel_name}` : 'Workspace'}. Para mudar, crie a página
                        no outro escopo e apague esta; as revisões não vão junto.
                    </p>
                )}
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
                                    {scope.visibility === 'private' ? `${scope.name} (privado)` : `#${scope.name}`}:
                                    quem vê o canal
                                </option>
                            ))}
                        </select>
                    </label>
                )}
                <div className="flex flex-col gap-1 text-sm">
                    <div className="flex items-center justify-between gap-2">
                        <label htmlFor="wiki-content" className="font-medium">
                            Conteúdo
                        </label>
                        <button
                            type="button"
                            aria-pressed={previewed !== null}
                            disabled={preview.processing}
                            onClick={() => (previewed ? setPreviewed(null) : showPreview())}
                            className={button}
                        >
                            {previewed ? 'Voltar ao texto' : 'Ver como fica'}
                        </button>
                    </div>
                    {previewed ? (
                        <div className="min-h-44 rounded-lg border border-line p-3">
                            {previewed.content.trim() ? (
                                <WikiBody
                                    content={previewed.content}
                                    title={form.data.title}
                                    links={previewed.links}
                                    workspaceId={shell.workspace.id}
                                    channelId={form.data.channel_id}
                                />
                            ) : (
                                <p className="text-muted">Sem conteúdo, só o resumo.</p>
                            )}
                        </div>
                    ) : (
                        <textarea
                            id="wiki-content"
                            value={form.data.content}
                            onChange={(event) => form.setData('content', event.target.value)}
                            rows={14}
                            aria-invalid={form.errors.content ? true : undefined}
                            className={`${field} py-2 font-mono text-sm min-[821px]:min-h-96`}
                        />
                    )}
                    <span className="text-muted">
                        Markdown. Cite outra página com [[Título]]. O título já aparece no topo da página.
                    </span>
                    <span className={contentBytes > CONTENT_LIMIT ? 'text-danger' : 'text-muted'}>
                        {contentBytes.toLocaleString('pt-BR')} de {CONTENT_LIMIT.toLocaleString('pt-BR')} bytes
                        {contentBytes > CONTENT_LIMIT && '. Encurte o texto antes de gravar.'}
                    </span>
                    {form.errors.content && <span className="text-danger">{form.errors.content}</span>}
                </div>
                <div className="sticky bottom-0 flex flex-wrap gap-2 border-t border-line bg-canvas py-3">
                    <button
                        type="submit"
                        disabled={form.processing || contentBytes > CONTENT_LIMIT}
                        className="flex min-h-11 items-center rounded-lg bg-accent px-4 text-sm font-medium text-on-accent disabled:opacity-60"
                    >
                        {gone ? 'Criar a página de novo' : page ? 'Gravar' : 'Criar página'}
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
