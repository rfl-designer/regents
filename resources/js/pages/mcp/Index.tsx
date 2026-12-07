import { Form, Head, router, usePage } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import RiskPicker, { type ToolRisk } from '@/components/RiskPicker';
import ShellLayout, { useShowChannelList } from '@/layouts/ShellLayout';
import type { Shell } from '@/types/shell';

type Tool = { name: string; description: string; read_only: boolean; risk: ToolRisk; overridden: boolean };

type Server = {
    id: number;
    name: string;
    url: string;
    has_credential: boolean;
    last_error: string | null;
    checked_at: string | null;
    /** The names of the `Agent`s that enable it. */
    agents: string[];
    tools: Tool[];
};

const field =
    'min-h-11 w-full min-w-0 rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';
const button =
    'min-h-11 shrink-0 rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas disabled:opacity-60';

export default function Index({ servers }: { servers: Server[] }) {
    const { shell } = usePage<{ shell: Shell }>().props;
    const base = `/workspaces/${shell.workspace.id}/mcp-servers`;
    const showChannelList = useShowChannelList();

    return (
        <>
            <Head title="Ferramentas MCP" />
            <header className="flex min-h-14 items-center gap-2 border-b border-line px-2 min-[821px]:px-4">
                <button
                    type="button"
                    onClick={showChannelList}
                    className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink min-[821px]:hidden"
                >
                    ← Voltar
                </button>
                <h1 className="truncate font-display text-lg font-semibold">Ferramentas MCP</h1>
            </header>
            <div className="flex flex-col gap-6 overflow-y-auto p-4">
                <p className="max-w-prose text-sm text-muted">
                    O Regents chama cada servidor em nome dos Agents que o ligam. O token fica aqui, cifrado: ele nunca
                    chega ao Device nem volta para esta tela.
                </p>
                {servers.length === 0 && (
                    <p className="rounded-xl border border-dashed border-line p-6 text-center text-sm text-muted">
                        Nenhum servidor no catálogo. Cadastre o primeiro abaixo e depois ligue-o na página de um Agent.
                    </p>
                )}
                <ul className="flex flex-col gap-3">
                    {servers.map((server) => (
                        <li key={server.id}>
                            <ServerCard server={server} base={`${base}/${server.id}`} />
                        </li>
                    ))}
                </ul>
                <AddServer action={base} />
            </div>
        </>
    );
}

function ServerCard({ server, base }: { server: Server; base: string }) {
    const [busy, setBusy] = useState(false);
    const users = server.agents.map((agent) => `@${agent}`).join(', ');
    const setRisk = (tool: string, risk: ToolRisk | null) =>
        router.put(
            `${base}/tool`,
            { tool, risk },
            { preserveScroll: true, onStart: () => setBusy(true), onFinish: () => setBusy(false) },
        );

    return (
        <article className="flex flex-col gap-3 rounded-xl border border-line bg-panel p-4">
            <header className="flex flex-wrap items-center gap-2">
                <div className="flex min-w-0 flex-1 basis-56 flex-col">
                    <h2 className="flex items-center gap-2 font-mono text-base font-semibold">
                        <span
                            aria-hidden="true"
                            className={`size-2 shrink-0 rounded-full ${server.last_error ? 'bg-danger' : server.checked_at ? 'bg-accent' : 'bg-line'}`}
                        />
                        <span className="truncate">{server.name}</span>
                    </h2>
                    <p className="text-sm text-muted">
                        <span className="break-all">{server.url}</span> ·{' '}
                        {server.has_credential ? 'com token' : 'sem token'}
                    </p>
                    <p className="truncate text-sm text-muted">
                        {users ? `Ligado em ${users}` : 'Nenhum Agent ligou este servidor'}
                    </p>
                </div>
                <Form action={`${base}/check`} method="post" options={{ preserveScroll: true }}>
                    {({ processing }) => (
                        <button type="submit" disabled={processing} className={button}>
                            {processing ? 'Consultando…' : 'Atualizar ferramentas'}
                        </button>
                    )}
                </Form>
                <Form
                    action={base}
                    method="delete"
                    onBefore={() =>
                        window.confirm(
                            users
                                ? `Remover ${server.name}? ${users} perde as ferramentas dele.`
                                : `Remover ${server.name}?`,
                        )
                    }
                >
                    {({ processing }) => (
                        <button type="submit" disabled={processing} className={`${button} text-danger`}>
                            Remover
                        </button>
                    )}
                </Form>
            </header>
            {!server.checked_at && <p className="text-sm text-muted">Ainda não consultado: atualize as ferramentas.</p>}
            {server.last_error && (
                <p role="alert" className="text-sm text-danger">
                    Última consulta falhou: {server.last_error}.
                </p>
            )}
            {server.tools.length > 0 && (
                <ul className="flex flex-col divide-y divide-line border-t border-line">
                    {server.tools.map((tool) => (
                        <li key={tool.name} className="flex flex-wrap items-center gap-2 py-2">
                            <div className="min-w-0 flex-1 basis-48">
                                <p className="truncate font-mono text-sm">{tool.name}</p>
                                <p className="line-clamp-2 text-xs break-words text-muted" title={tool.description}>
                                    {tool.read_only ? 'só leitura' : 'pode alterar dados'}
                                    {tool.description && ` · ${tool.description}`}
                                </p>
                            </div>
                            {tool.overridden && (
                                <button
                                    type="button"
                                    onClick={() => setRisk(tool.name, null)}
                                    disabled={busy}
                                    className="min-h-11 rounded-lg px-2 text-xs text-muted hover:text-ink"
                                >
                                    Voltar ao padrão
                                </button>
                            )}
                            <RiskPicker
                                name={`risk-${server.id}-${tool.name}`}
                                label={`Risco de ${tool.name}`}
                                value={tool.risk}
                                disabled={busy}
                                onChange={(risk) => setRisk(tool.name, risk)}
                            />
                        </li>
                    ))}
                </ul>
            )}
            <details>
                <summary className="flex min-h-11 cursor-pointer items-center text-sm text-muted">
                    {server.has_credential ? 'Trocar o token' : 'Informar um token'}
                </summary>
                <Form action={base} method="put" resetOnSuccess options={{ preserveScroll: true }}>
                    {({ errors, processing }) => (
                        <div className="flex flex-col gap-1">
                            <div className="flex gap-2">
                                <input
                                    name="credential"
                                    type="password"
                                    required
                                    autoComplete="off"
                                    aria-label={`Novo token de ${server.name}`}
                                    className={field}
                                />
                                <button type="submit" disabled={processing} className={button}>
                                    Salvar
                                </button>
                            </div>
                            {errors.credential && (
                                <p role="alert" className="text-sm text-danger">
                                    {errors.credential}
                                </p>
                            )}
                        </div>
                    )}
                </Form>
            </details>
        </article>
    );
}

function AddServer({ action }: { action: string }) {
    return (
        <Form
            action={action}
            method="post"
            resetOnSuccess
            className="flex flex-col gap-3 rounded-xl border border-line bg-panel p-4"
        >
            {({ errors, processing }) => (
                <>
                    <h2 className="font-display text-base font-semibold">Adicionar servidor</h2>
                    <label className="flex flex-col gap-1 text-sm">
                        Nome
                        <input name="name" required maxLength={32} placeholder="github" className={field} />
                        <span className="text-xs text-muted">
                            Vira o prefixo das ferramentas, como github__create_issue.
                        </span>
                        {errors.name && (
                            <span role="alert" className="text-danger">
                                {errors.name}
                            </span>
                        )}
                    </label>
                    <label className="flex flex-col gap-1 text-sm">
                        URL (Streamable HTTP)
                        <input
                            name="url"
                            type="url"
                            required
                            placeholder="https://api.githubcopilot.com/mcp/"
                            className={field}
                        />
                        {errors.url && (
                            <span role="alert" className="text-danger">
                                {errors.url}
                            </span>
                        )}
                    </label>
                    <label className="flex flex-col gap-1 text-sm">
                        Token (opcional)
                        <input name="credential" type="password" autoComplete="off" className={field} />
                        <span className="text-xs text-muted">
                            Enviado como Bearer. Depois de salvar, não é exibido. Servidores que pedem login OAuth ainda
                            não funcionam.
                        </span>
                        {errors.credential && (
                            <span role="alert" className="text-danger">
                                {errors.credential}
                            </span>
                        )}
                    </label>
                    <button
                        type="submit"
                        disabled={processing}
                        className="min-h-11 self-start rounded-lg bg-accent px-4 text-sm font-semibold text-on-accent disabled:opacity-60"
                    >
                        {processing ? 'Conectando…' : 'Adicionar'}
                    </button>
                </>
            )}
        </Form>
    );
}

Index.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
