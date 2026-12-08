import { router, useForm, usePage } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { useDraft, useUnsavedGuard } from '@/hooks/useUnsavedGuard';
import type { Shell } from '@/types/shell';
import { WHEN } from '@/types/wiki';

/** The server sends the first 600 characters of each revision. */
const PREVIEW = 600;

export type MemoryRevision = {
    revision: number;
    content: string;
    author: string | null;
    by_agent: boolean;
    created_at: string;
};

export type Memory = { content: string; revision: number; limit: number; revisions: MemoryRevision[] };

const button =
    'flex min-h-11 shrink-0 items-center rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas disabled:opacity-60';

/** The one document the `Agent` keeps across its conversations. Only an `Owner` or `Admin` gets it. */
export default function AgentMemory({ memory, url, agentName }: { memory: Memory; url: string; agentName: string }) {
    const form = useForm({ content: memory.content, base_revision: memory.revision });
    const [restoring, setRestoring] = useState(false);
    const { shell } = usePage<{ shell: Shell }>().props;
    const draft = useDraft(`memory-draft:${shell.member.id}:${url}`, form.data, form.isDirty, (saved) =>
        form.setData(saved),
    );
    useUnsavedGuard(form.isDirty && !form.processing, draft.forget);
    const [whole, setWhole] = useState<Record<number, string>>({});
    const [unread, setUnread] = useState<number | null>(null);
    const readWhole = async (revision: number) => {
        setUnread(null);
        try {
            const response = await fetch(`${url}/revisions/${revision}`, { headers: { Accept: 'application/json' } });
            if (!response.ok) {
                throw new Error(String(response.status));
            }
            const read = (await response.json()) as { content: string };
            setWhole((shown) => ({ ...shown, [revision]: read.content }));
        } catch {
            setUnread(revision);
        }
    };
    const bytes = new TextEncoder().encode(form.data.content).length;
    const over = bytes > memory.limit;
    const moved = memory.revision !== form.data.base_revision;
    // A write that lands moves the base to the revision it made. `reset()` here would read the defaults of this render.
    const settle = (page: { props: unknown }) => {
        const saved = (page.props as { memory: Memory }).memory;
        const next = { content: saved.content, base_revision: saved.revision };
        form.setDefaults(next);
        form.setData(next);
        draft.forget();
    };
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.put(url, { preserveScroll: true, onSuccess: settle });
    };
    const restore = (revision: number) =>
        window.confirm(
            `Trocar a memória de @${agentName} pelo texto da revisão ${revision}? O texto gravado fica no histórico.${form.isDirty ? ' O texto que você não gravou se perde.' : ''}`,
        ) &&
        router.post(
            `${url}/restorations`,
            { revision, base_revision: memory.revision },
            {
                preserveScroll: true,
                onStart: () => setRestoring(true),
                onFinish: () => setRestoring(false),
                onSuccess: settle,
            },
        );

    return (
        <section className="flex max-w-3xl flex-col gap-2">
            <h2 className="font-display text-base font-semibold">Memória</h2>
            <p className="max-w-prose text-sm text-muted">
                O que @{agentName} guarda entre todas as conversas. Uma sessão nova recebe o texto inteiro; uma sessão
                retomada recebe o texto só quando ele muda. O próprio Agent a reescreve com memory_write.
            </p>
            <form onSubmit={submit} className="flex flex-col gap-2">
                {draft.recovered && (
                    <div
                        role="status"
                        className="flex flex-wrap items-center gap-2 rounded-lg border border-line p-3 text-sm"
                    >
                        <p className="min-w-0 flex-1">Rascunho recuperado: o texto que você não gravou voltou.</p>
                        <button
                            type="button"
                            onClick={() => {
                                form.reset();
                                draft.forget();
                            }}
                            className={button}
                        >
                            Descartar rascunho
                        </button>
                    </div>
                )}
                {moved && (
                    <div role="alert" className="flex flex-col gap-2 rounded-lg border border-danger p-3 text-sm">
                        <p>
                            {form.errors.base_revision ??
                                `A memória está agora na revisão ${memory.revision}. Seu texto continua aqui.`}
                        </p>
                        <details>
                            <summary className="min-h-11 cursor-pointer py-2 font-medium">
                                Ver o texto da revisão {memory.revision}
                            </summary>
                            <pre className="max-h-64 overflow-auto whitespace-pre-wrap rounded-md border border-line p-2 font-mono text-xs">
                                {memory.content}
                            </pre>
                        </details>
                        <button
                            type="button"
                            onClick={() => {
                                form.setData('base_revision', memory.revision);
                                form.clearErrors('base_revision');
                            }}
                            className={`${button} self-start`}
                        >
                            Usar a revisão {memory.revision} como base
                        </button>
                    </div>
                )}
                <label className="flex flex-col gap-1 text-sm">
                    <span className="sr-only">Texto da memória</span>
                    <textarea
                        value={form.data.content}
                        onChange={(event) => form.setData('content', event.target.value)}
                        rows={10}
                        placeholder="Vazia. O Agent escreve aqui o que quer lembrar."
                        aria-invalid={over || form.errors.content ? true : undefined}
                        aria-describedby="memory-bytes"
                        className="min-h-11 w-full min-w-0 rounded-lg border border-line bg-canvas px-3 py-2 font-mono text-sm text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30"
                    />
                </label>
                <p id="memory-bytes" className={`text-sm ${over ? 'text-danger' : 'text-muted'}`}>
                    {bytes.toLocaleString('pt-BR')} de {memory.limit.toLocaleString('pt-BR')} bytes · revisão{' '}
                    {memory.revision}
                    {over && '. Condense o texto antes de gravar.'}
                </p>
                {form.errors.content && <p className="text-sm text-danger">{form.errors.content}</p>}
                <button
                    type="submit"
                    disabled={form.processing || over || !form.isDirty}
                    className="flex min-h-11 items-center self-start rounded-lg bg-accent px-4 text-sm font-medium text-on-accent disabled:opacity-60"
                >
                    Gravar memória
                </button>
            </form>
            {memory.revisions.length > 0 && (
                <details className="text-sm">
                    <summary className="min-h-11 cursor-pointer py-2 font-medium">
                        Revisões ({memory.revisions.length})
                    </summary>
                    {memory.revision > memory.revisions.length && (
                        <p className="py-1 text-muted">
                            Mostrando as {memory.revisions.length} revisões mais novas de {memory.revision}.
                        </p>
                    )}
                    <ul className="flex flex-col gap-2">
                        {memory.revisions.map((revision) => (
                            <li
                                key={revision.revision}
                                className="flex flex-col gap-1 rounded-lg border border-line p-2"
                            >
                                <div className="flex flex-wrap items-center gap-2">
                                    <span className="min-w-0 flex-1">
                                        <span className="font-medium">Revisão {revision.revision}</span>
                                        {revision.revision === memory.revision && ' (atual)'} ·{' '}
                                        {revision.by_agent ? `@${revision.author ?? agentName}` : revision.author} ·{' '}
                                        {WHEN.format(new Date(revision.created_at))}
                                    </span>
                                    {revision.content.length >= PREVIEW && (
                                        <button
                                            type="button"
                                            aria-expanded={whole[revision.revision] !== undefined}
                                            onClick={() =>
                                                whole[revision.revision] === undefined
                                                    ? void readWhole(revision.revision)
                                                    : setWhole((shown) => {
                                                          const rest = { ...shown };
                                                          delete rest[revision.revision];

                                                          return rest;
                                                      })
                                            }
                                            className={button}
                                        >
                                            {whole[revision.revision] === undefined ? 'Ver inteira' : 'Recolher'}
                                        </button>
                                    )}
                                    {revision.revision !== memory.revision && (
                                        <button
                                            type="button"
                                            disabled={restoring}
                                            onClick={() => restore(revision.revision)}
                                            className={button}
                                        >
                                            Restaurar
                                        </button>
                                    )}
                                </div>
                                {unread === revision.revision && (
                                    <p role="alert" className="text-danger">
                                        Não foi possível ler a revisão {revision.revision}. Tente de novo.
                                    </p>
                                )}
                                <pre
                                    className={`${whole[revision.revision] === undefined ? 'max-h-32' : 'max-h-[60vh]'} overflow-auto whitespace-pre-wrap font-mono text-xs text-muted`}
                                >
                                    {whole[revision.revision] ??
                                        (revision.content
                                            ? `${revision.content}${revision.content.length >= PREVIEW ? '…' : ''}`
                                            : '(vazia)')}
                                </pre>
                            </li>
                        ))}
                    </ul>
                </details>
            )}
        </section>
    );
}
