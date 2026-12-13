import { Form, Head, router, usePage } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import RiskPicker, { type ToolRisk } from '@/components/RiskPicker';
import ShellLayout, { BackToList } from '@/layouts/ShellLayout';
import { useI18n } from '@/lib/i18n';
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
    const { t } = useI18n();
    const { shell } = usePage<{ shell: Shell }>().props;
    const base = `/workspaces/${shell.workspace.id}/mcp-servers`;

    return (
        <>
            <Head title={t('shell.mcp_tools')} />
            <header className="flex min-h-14 items-center gap-2 border-b border-line px-2 min-[821px]:px-4">
                <BackToList className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink min-[821px]:hidden" />
                <h1 className="truncate font-display text-lg font-semibold">{t('shell.mcp_tools')}</h1>
            </header>
            <div className="flex flex-col gap-6 overflow-y-auto p-4">
                <p className="max-w-prose text-sm text-muted">{t('mcp.intro')}</p>
                {servers.length === 0 && (
                    <p className="rounded-xl border border-dashed border-line p-6 text-center text-sm text-muted">
                        {t('mcp.empty')}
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
    const { t } = useI18n();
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
                        {server.has_credential ? t('mcp.with_token') : t('mcp.without_token')}
                    </p>
                    <p className="truncate text-sm text-muted">
                        {users ? t('mcp.used_by', { users }) : t('mcp.unused')}
                    </p>
                </div>
                <Form action={`${base}/check`} method="post" options={{ preserveScroll: true }}>
                    {({ processing }) => (
                        <button type="submit" disabled={processing} className={button}>
                            {processing ? t('mcp.checking') : t('mcp.refresh')}
                        </button>
                    )}
                </Form>
                <Form
                    action={base}
                    method="delete"
                    onBefore={() =>
                        window.confirm(
                            users
                                ? t('mcp.remove_used', { name: server.name, users })
                                : t('mcp.remove', { name: server.name }),
                        )
                    }
                >
                    {({ processing }) => (
                        <button type="submit" disabled={processing} className={`${button} text-danger`}>
                            {t('members.remove')}
                        </button>
                    )}
                </Form>
            </header>
            {!server.checked_at && <p className="text-sm text-muted">{t('mcp.not_checked')}</p>}
            {server.last_error && (
                <p role="alert" className="text-sm text-danger">
                    {t('mcp.last_failed', { error: server.last_error })}
                </p>
            )}
            {server.tools.length > 0 && (
                <ul className="flex flex-col divide-y divide-line border-t border-line">
                    {server.tools.map((tool) => (
                        <li key={tool.name} className="flex flex-wrap items-center gap-2 py-2">
                            <div className="min-w-0 flex-1 basis-48">
                                <p className="truncate font-mono text-sm">{tool.name}</p>
                                <p className="line-clamp-2 text-xs break-words text-muted" title={tool.description}>
                                    {tool.read_only ? t('mcp.read_only') : t('mcp.writes')}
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
                                    {t('bell.reset')}
                                </button>
                            )}
                            <RiskPicker
                                name={`risk-${server.id}-${tool.name}`}
                                label={t('mcp.risk_of', { name: tool.name })}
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
                    {server.has_credential ? t('mcp.change_token') : t('mcp.add_token')}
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
                                    aria-label={t('mcp.new_token', { name: server.name })}
                                    className={field}
                                />
                                <button type="submit" disabled={processing} className={button}>
                                    {t('common.save')}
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
    const { t } = useI18n();

    return (
        <Form
            action={action}
            method="post"
            resetOnSuccess
            className="flex flex-col gap-3 rounded-xl border border-line bg-panel p-4"
        >
            {({ errors, processing }) => (
                <>
                    <h2 className="font-display text-base font-semibold">{t('mcp.add_title')}</h2>
                    <label className="flex flex-col gap-1 text-sm">
                        {t('common.name')}
                        <input name="name" required maxLength={32} placeholder="github" className={field} />
                        <span className="text-xs text-muted">{t('mcp.prefix_hint')}</span>
                        {errors.name && (
                            <span role="alert" className="text-danger">
                                {errors.name}
                            </span>
                        )}
                    </label>
                    <label className="flex flex-col gap-1 text-sm">
                        {t('mcp.url')}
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
                        {t('mcp.token_optional')}
                        <input name="credential" type="password" autoComplete="off" className={field} />
                        <span className="text-xs text-muted">{t('mcp.token_hint')}</span>
                        {errors.credential && (
                            <span role="alert" className="text-danger">
                                {errors.credential}
                            </span>
                        )}
                    </label>
                    <button
                        type="submit"
                        disabled={processing}
                        className="min-h-11 self-start rounded-lg bg-accent px-4 text-sm font-semibold text-on-accent press disabled:opacity-60"
                    >
                        {processing ? t('mcp.connecting') : t('mcp.add')}
                    </button>
                </>
            )}
        </Form>
    );
}

Index.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
