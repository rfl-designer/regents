import { Form, Link, useForm } from '@inertiajs/react';
import { useState } from 'react';

import RiskPicker, { RISKS, type ToolRisk } from '@/components/RiskPicker';
import { useI18n } from '@/lib/i18n';

export type AgentToolsProps = {
    servers: {
        id: number;
        name: string;
        /** The last read of its tools failed. */
        down: boolean;
        enabled: boolean;
        tools: { name: string; risk: ToolRisk; restriction: ToolRisk | null }[];
    }[];
    device: { name: string; enabled: boolean; declared: boolean }[];
    secrets: { id: number; name: string }[];
};

const field =
    'min-h-11 w-full min-w-0 rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

const stricter = (a: ToolRisk, b: ToolRisk | null): ToolRisk => (b && RISKS.indexOf(b) > RISKS.indexOf(a) ? b : a);

/** What an `Owner` or `Admin` gives to an `Agent`: `McpServer`s, `DeviceMcpServer`s and `AgentSecret`s. */
export default function AgentTools({ base, workspaceId, tools }: Props) {
    return (
        <>
            <Tools base={base} workspaceId={workspaceId} tools={tools} />
            <Secrets base={base} secrets={tools.secrets} />
        </>
    );
}

type Props = { base: string; workspaceId: number; tools: AgentToolsProps };

function Tools({ base, workspaceId, tools }: Props) {
    const { t } = useI18n();
    const form = useForm({
        servers: tools.servers
            .filter((server) => server.enabled)
            .map((server) => ({
                id: server.id,
                restrictions: server.tools
                    .filter((tool) => tool.restriction !== null)
                    .map((tool) => ({ tool: tool.name, risk: tool.restriction as ToolRisk })),
            })),
        device_mcp: tools.device.filter((server) => server.enabled).map((server) => server.name),
    });

    const toggleServer = (id: number, on: boolean) =>
        form.setData(
            'servers',
            on
                ? [...form.data.servers, { id, restrictions: [] }]
                : form.data.servers.filter((server) => server.id !== id),
        );
    // Picking the catalog risk again removes the restriction, so the Agent keeps following the catalog.
    const restrict = (id: number, tool: string, base: ToolRisk, risk: ToolRisk) =>
        form.setData(
            'servers',
            form.data.servers.map((server) =>
                server.id !== id
                    ? server
                    : {
                          id,
                          restrictions: [
                              ...server.restrictions.filter((restriction) => restriction.tool !== tool),
                              ...(risk === base ? [] : [{ tool, risk }]),
                          ],
                      },
            ),
        );

    return (
        <section className="flex flex-col gap-2">
            <div className="flex items-center justify-between gap-2">
                <h2 className="font-display text-base font-semibold">{t('agent_tools.title')}</h2>
                <Link
                    href={`/workspaces/${workspaceId}/mcp-servers`}
                    className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink"
                >
                    {t('agent_tools.open_catalog')}
                </Link>
            </div>
            <p className="text-sm text-muted">{t('agent_tools.intro')}</p>
            {tools.servers.length === 0 && <p className="text-sm text-muted">{t('agent_tools.empty')}</p>}
            {tools.servers.map((server) => {
                const chosen = form.data.servers.find((choice) => choice.id === server.id);

                return (
                    <div key={server.id} className="rounded-xl border border-line bg-panel px-3">
                        <label className="flex min-h-11 items-center gap-2 text-sm font-medium">
                            <input
                                type="checkbox"
                                checked={chosen !== undefined}
                                onChange={(event) => toggleServer(server.id, event.target.checked)}
                                className="size-4 accent-accent"
                            />
                            <span className="font-mono">{server.name}</span>
                            {server.down ? (
                                <span className="font-normal text-danger">{t('agent_tools.down')}</span>
                            ) : (
                                <span className="font-normal text-muted">
                                    {t('agent_tools.count', { count: server.tools.length })}
                                </span>
                            )}
                        </label>
                        {chosen && server.tools.length > 0 && (
                            <ul className="flex flex-col divide-y divide-line border-t border-line">
                                {server.tools.map((tool) => {
                                    const own = chosen.restrictions.find((item) => item.tool === tool.name);

                                    return (
                                        <li key={tool.name} className="flex flex-wrap items-center gap-2 py-2">
                                            <span className="min-w-0 flex-1 basis-40 truncate font-mono text-sm">
                                                {tool.name}
                                            </span>
                                            {tool.risk === 'blocked' ? (
                                                <span className="flex min-h-11 items-center text-xs text-danger">
                                                    {t('agent_tools.blocked')}
                                                </span>
                                            ) : (
                                                <RiskPicker
                                                    name={`agent-risk-${server.id}-${tool.name}`}
                                                    label={t('agent_tools.risk_of', { name: tool.name })}
                                                    min={tool.risk}
                                                    value={stricter(tool.risk, own?.risk ?? null)}
                                                    onChange={(risk) => restrict(server.id, tool.name, tool.risk, risk)}
                                                />
                                            )}
                                        </li>
                                    );
                                })}
                            </ul>
                        )}
                    </div>
                );
            })}
            {tools.device.length > 0 && (
                <fieldset className="rounded-xl border border-line bg-panel px-3 py-1">
                    <legend className="px-1 text-xs font-medium tracking-wide text-muted uppercase">
                        {t('agent_tools.on_device')}
                    </legend>
                    {tools.device.map((server) => (
                        <label key={server.name} className="flex min-h-11 items-center gap-2 text-sm">
                            <input
                                type="checkbox"
                                checked={form.data.device_mcp.includes(server.name)}
                                onChange={(event) =>
                                    form.setData(
                                        'device_mcp',
                                        event.target.checked
                                            ? [...form.data.device_mcp, server.name]
                                            : form.data.device_mcp.filter((name) => name !== server.name),
                                    )
                                }
                                className="size-4 accent-accent"
                            />
                            <span className="font-mono">{server.name}</span>
                            {!server.declared && <span className="text-danger">{t('agent_tools.undeclared')}</span>}
                        </label>
                    ))}
                </fieldset>
            )}
            {tools.device.length === 0 && (
                <p className="text-sm text-muted">
                    {t('agent_tools.local_hint')} <code className="font-mono">{t('agent_tools.local_command')}</code>.
                </p>
            )}
            <div className="flex items-center gap-3">
                <button
                    type="button"
                    onClick={() =>
                        form.put(`${base}/tools`, { preserveScroll: true, onSuccess: () => form.setDefaults() })
                    }
                    disabled={form.processing || !form.isDirty}
                    className="min-h-11 rounded-lg bg-accent px-4 text-sm font-semibold text-on-accent press disabled:opacity-60"
                >
                    {t('agent_tools.save')}
                </button>
                {form.recentlySuccessful && (
                    <span role="status" className="text-sm text-muted">
                        {t('agent_tools.saved')}
                    </span>
                )}
            </div>
        </section>
    );
}

/** The daemon does not replace a shorter value with `***`: it would match common text. See `MIN_CHARS` in `device/src/redact.rs`. */
const MASKED_FROM = 8;

function Secrets({ base, secrets }: { base: string; secrets: AgentToolsProps['secrets'] }) {
    const { t } = useI18n();
    const [short, setShort] = useState(false);

    return (
        <section className="flex flex-col gap-2">
            <h2 className="font-display text-base font-semibold">{t('agent_tools.secrets')}</h2>
            <p className="text-sm text-muted">{t('agent_tools.secrets_intro')}</p>
            {secrets.length > 0 && (
                <ul className="flex flex-col">
                    {secrets.map((secret) => (
                        <li key={secret.id} className="flex items-center justify-between gap-2">
                            <span className="truncate font-mono text-sm">{secret.name}</span>
                            <Form
                                action={`${base}/secrets/${secret.id}`}
                                method="delete"
                                options={{ preserveScroll: true }}
                                onBefore={() => window.confirm(t('agent_tools.remove_confirm', { name: secret.name }))}
                            >
                                {({ processing }) => (
                                    <button
                                        type="submit"
                                        disabled={processing}
                                        aria-label={t('agent_tools.remove_named', { name: secret.name })}
                                        className="min-h-11 rounded-lg px-3 text-sm text-muted hover:text-danger"
                                    >
                                        {t('members.remove')}
                                    </button>
                                )}
                            </Form>
                        </li>
                    ))}
                </ul>
            )}
            <Form
                action={`${base}/secrets`}
                method="post"
                resetOnSuccess
                options={{ preserveScroll: true }}
                onSuccess={() => setShort(false)}
            >
                {({ errors, processing }) => (
                    <div className="flex flex-col gap-1">
                        <div className="flex flex-wrap gap-2">
                            <input
                                name="name"
                                required
                                maxLength={64}
                                placeholder="NPM_TOKEN"
                                aria-label={t('agent_tools.var_name')}
                                className={`${field} flex-1 basis-40 font-mono`}
                            />
                            <input
                                name="value"
                                type="password"
                                required
                                autoComplete="off"
                                placeholder={t('agent_tools.value_placeholder')}
                                aria-label={t('agent_tools.value')}
                                onChange={(event) => {
                                    const { length } = Array.from(event.target.value);
                                    setShort(length > 0 && length < MASKED_FROM);
                                }}
                                className={`${field} flex-2 basis-48`}
                            />
                            <button
                                type="submit"
                                disabled={processing}
                                className="min-h-11 rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas disabled:opacity-60"
                            >
                                {t('agent_tools.store')}
                            </button>
                        </div>
                        <p role="status" className="text-sm text-(--warn-fg) empty:hidden">
                            {short && t('agent_tools.value_short')}
                        </p>
                        {(errors.name ?? errors.value) && (
                            <p role="alert" className="text-sm text-danger">
                                {errors.name ?? errors.value}
                            </p>
                        )}
                    </div>
                )}
            </Form>
        </section>
    );
}
