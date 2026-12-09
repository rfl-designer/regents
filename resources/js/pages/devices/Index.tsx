import { Form, Head, router, useForm, usePage } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import { AUTONOMY_LABEL, AUTONOMY_LEVELS, CliHint } from '@/components/AgentFormParts';
import BudgetBar from '@/components/BudgetBar';
import BudgetForm from '@/components/BudgetForm';
import PairingNotice from '@/components/PairingNotice';
import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import ShellLayout, { useShowChannelList } from '@/layouts/ShellLayout';
import { CLIS } from '@/lib/clis';
import { contains, normalizeAbsolute } from '@/lib/paths';
import type { AutonomyLevel } from '@/types/agents';
import type { DeviceCard, DeviceState, GrantCard, Inventory } from '@/types/devices';
import type { Shell } from '@/types/shell';

type Props = { pair_command: string; devices: DeviceCard[] };

const PLATFORMS = { macos: 'macOS', linux: 'Linux' };

const STATES: Record<DeviceState, string> = {
    online: 'Online',
    offline: 'Offline',
    revoked: 'Revogado',
};

const field =
    'min-h-11 min-w-0 flex-1 rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

export default function Index({ pair_command, devices }: Props) {
    const showChannelList = useShowChannelList();
    useStreamEvent('device.updated', () => router.reload({ only: ['devices'] }));
    const active = devices.filter((device) => device.state !== 'revoked');
    const revoked = devices.filter((device) => device.state === 'revoked');

    return (
        <>
            <Head title="Meus Devices" />
            <header className="flex min-h-14 items-center gap-2 border-b border-line px-2 min-[821px]:px-4">
                <button
                    type="button"
                    onClick={showChannelList}
                    className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink min-[821px]:hidden"
                >
                    ← Voltar
                </button>
                <h1 className="truncate font-display text-lg font-semibold">Meus Devices</h1>
            </header>
            <div className="flex flex-col gap-6 overflow-y-auto p-4">
                <section className="flex flex-col gap-3 rounded-xl border border-line bg-panel p-4">
                    <h2 className="font-display text-base font-semibold">Parear Device</h2>
                    <p className="text-sm text-muted">Na máquina que vai rodar os Agents, execute os 2 comandos:</p>
                    <pre className="rounded-lg bg-canvas p-3 font-mono text-sm break-all whitespace-pre-wrap">
                        {pair_command}
                        {'\n'}regents-device run
                    </pre>
                    <PairingNotice />
                </section>
                {devices.length === 0 && <p className="text-muted">Nenhum Device pareado.</p>}
                <ul className="flex flex-col gap-3">
                    {active.map((device) => (
                        <li key={device.id}>
                            <Card device={device} />
                        </li>
                    ))}
                </ul>
                {revoked.length > 0 && (
                    <details>
                        <summary className="flex min-h-11 cursor-pointer items-center text-sm text-muted">
                            Revogados ({revoked.length})
                        </summary>
                        <ul className="flex flex-col gap-3">
                            {revoked.map((device) => (
                                <li key={device.id}>
                                    <Card device={device} />
                                </li>
                            ))}
                        </ul>
                    </details>
                )}
            </div>
        </>
    );
}

function Card({ device }: { device: DeviceCard }) {
    const { shell } = usePage<{ shell: Shell }>().props;
    const base = `/workspaces/${shell.workspace.id}/devices/${device.id}`;
    const revoked = device.state === 'revoked';

    return (
        <article className="flex flex-col gap-3 rounded-xl border border-line bg-panel p-4">
            <Form action={base} method="put" className="flex flex-wrap gap-2">
                {({ errors, processing }) => (
                    <>
                        <label className="sr-only" htmlFor={`name-${device.id}`}>
                            Nome do Device
                        </label>
                        <input
                            id={`name-${device.id}`}
                            name="name"
                            required
                            maxLength={80}
                            defaultValue={device.name}
                            disabled={revoked}
                            className={`${field} basis-64`}
                        />
                        {!revoked && (
                            <button
                                type="submit"
                                disabled={processing}
                                className="min-h-11 shrink-0 rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas disabled:opacity-60"
                            >
                                Renomear
                            </button>
                        )}
                        {errors.name && (
                            <p role="alert" className="text-sm text-danger">
                                {errors.name}
                            </p>
                        )}
                    </>
                )}
            </Form>
            <p className="text-sm text-muted">
                {PLATFORMS[device.platform]}
                {device.daemon_version && ` · daemon ${device.daemon_version}`}
                {' · '}
                <span className="font-medium text-ink">{STATES[device.state]}</span>
                {device.last_connected_at &&
                    `${device.state === 'online' ? ' · conectado' : ' · última conexão'} ${formatRelative(device.last_connected_at)}`}
            </p>
            {device.outdated && (
                <p className="text-sm text-danger">
                    daemon desatualizado — atualize o <code className="font-mono">regents-device</code> na máquina e
                    rode <code className="font-mono">regents-device run</code> de novo
                </p>
            )}
            {!revoked && <InventoryLine inventory={device.inventory} />}
            {!revoked && (
                <p className="text-sm text-muted">
                    Servidores MCP locais:{' '}
                    <span className="font-mono">{device.inventory?.mcp_servers?.join(', ') ?? 'nenhum'}</span>. Declare
                    na máquina com{' '}
                    <code className="font-mono">regents-device mcp add &lt;nome&gt; -- &lt;comando&gt;</code> e reinicie{' '}
                    <code className="font-mono">regents-device run</code>.
                </p>
            )}
            {!revoked && <Roots roots={device.roots} />}
            {!revoked && <Grants device={device} base={base} />}
            {!revoked && (
                <Form
                    action={base}
                    method="delete"
                    onBefore={() =>
                        window.confirm(
                            `Revogar ${device.name}? O token deixa de valer e o daemon precisa ser pareado de novo.`,
                        )
                    }
                >
                    {({ processing }) => (
                        <button
                            type="submit"
                            disabled={processing}
                            className="flex min-h-11 items-center rounded-lg px-4 text-sm font-medium text-danger hover:bg-canvas disabled:opacity-60"
                        >
                            Revogar Device
                        </button>
                    )}
                </Form>
            )}
        </article>
    );
}

function InventoryLine({ inventory }: { inventory: Inventory | null }) {
    if (!inventory) {
        return null;
    }

    return (
        <ul className="flex flex-col gap-1 text-sm text-muted" aria-label="CLIs no Device">
            {CLIS.map((cli) => {
                const { installed, version, logged_in } = inventory[cli];

                return (
                    <li key={cli} className="flex flex-wrap items-baseline gap-x-2">
                        <span
                            aria-hidden
                            className={`size-2 shrink-0 self-center rounded-full ${installed && logged_in ? 'bg-accent' : 'border border-line'}`}
                        />
                        <code className="font-mono text-ink">{cli}</code>
                        {!installed && (
                            <span>
                                não instalada — <CliHint cli={cli} problem="missing" />
                            </span>
                        )}
                        {installed && logged_in && <span>{version ?? ''} — com login</span>}
                        {installed && !logged_in && (
                            <span>
                                sem login — <CliHint cli={cli} problem="logged_out" />
                            </span>
                        )}
                    </li>
                );
            })}
        </ul>
    );
}

function Roots({ roots }: { roots: string[] }) {
    return (
        <div className="flex flex-col gap-1 text-sm">
            <p className="font-medium">DeviceRoots</p>
            {roots.length === 0 ? (
                <p className="text-muted">Nenhum DeviceRoot informado ainda.</p>
            ) : (
                <ul className="font-mono text-muted">
                    {roots.map((root) => (
                        <li key={root}>{root}</li>
                    ))}
                </ul>
            )}
            <p className="text-muted">
                edite na máquina com <code className="font-mono">regents-device roots add &lt;pasta&gt;</code> e
                reinicie <code className="font-mono">regents-device run</code>
            </p>
        </div>
    );
}

const MAX_FOLDERS = 20;

function checkFolders(roots: string[], folders: string[]): string | null {
    if (roots.length === 0) {
        return 'Defina um DeviceRoot na máquina com regents-device roots add <pasta>.';
    }
    if (folders.length < 1 || folders.length > MAX_FOLDERS) {
        return 'Use de 1 a 20 pastas.';
    }
    const seen = new Set<string>();
    for (const raw of folders) {
        const folder = normalizeAbsolute(raw);
        if (folder === null) {
            return `Caminho inválido: ${raw}`;
        }
        if (!roots.some((root) => contains(root, folder))) {
            return `${folder} está fora dos DeviceRoots do Device.`;
        }
        if (seen.has(folder)) {
            return `${folder} está repetida.`;
        }
        seen.add(folder);
    }

    return null;
}

function Grants({ device, base }: { device: DeviceCard; base: string }) {
    return (
        <section className="flex flex-col gap-3 text-sm">
            <h3 className="font-medium">DeviceGrants deste Workspace</h3>
            {device.grants.length === 0 ? (
                <p className="text-muted">Nenhum DeviceGrant neste Workspace.</p>
            ) : (
                <ul className="flex flex-col gap-2">
                    {device.grants.map((grant) => (
                        <GrantRow key={grant.id} grant={grant} base={base} />
                    ))}
                </ul>
            )}
            <NewGrant device={device} base={base} />
        </section>
    );
}

type Policy = { autonomy_cap: AutonomyLevel; approvals_locked: boolean };

const ORDER: AutonomyLevel[] = ['supervised', 'edits_allowed', 'autonomous'];

function PolicyFields({ policy, onChange }: { policy: Policy; onChange: (policy: Policy) => void }) {
    return (
        <fieldset className="flex flex-col gap-2">
            <legend className="pb-1 font-medium">Teto de autonomia</legend>
            {AUTONOMY_LEVELS.map((option) => (
                <label key={option.value} className="flex min-h-11 items-start gap-3 rounded-lg border border-line p-3">
                    <input
                        type="radio"
                        name="autonomy_cap"
                        checked={policy.autonomy_cap === option.value}
                        onChange={() => onChange({ ...policy, autonomy_cap: option.value })}
                        className="mt-1 size-4 shrink-0 accent-accent"
                    />
                    <span className="flex min-w-0 flex-col">
                        <span className="font-medium">{option.label}</span>
                        <span className="text-muted">{option.hint}</span>
                    </span>
                </label>
            ))}
            <label className="flex min-h-11 items-center gap-3">
                <input
                    type="checkbox"
                    checked={policy.approvals_locked}
                    onChange={(event) => onChange({ ...policy, approvals_locked: event.target.checked })}
                    className="size-4 accent-accent"
                />
                Só eu aprovo ações neste Device
            </label>
        </fieldset>
    );
}

function GrantRow({ grant, base }: { grant: GrantCard; base: string }) {
    const [editing, setEditing] = useState(false);
    const revoke = () => {
        const agents = grant.agents.map((agent) => agent.name).join(', ');
        if (window.confirm(`Os Agents abaixo serão pausados: ${agents || 'nenhum'}`)) {
            router.delete(`${base}/grants/${grant.id}`);
        }
    };

    return (
        <li className="flex flex-col gap-2 rounded-lg border border-line p-3">
            <div className="flex flex-wrap items-start justify-between gap-2">
                <div className="flex min-w-60 flex-1 flex-col gap-1">
                    <ul className="font-mono text-muted">
                        {grant.folders.map((folder) => (
                            <li key={folder} className="break-all">
                                {folder}
                            </li>
                        ))}
                    </ul>
                    <p className="text-muted">
                        Teto: {AUTONOMY_LABEL[grant.autonomy_cap]}
                        {grant.approvals_locked && ' · Só eu aprovo ações neste Device'}
                    </p>
                    {grant.budget ? (
                        <BudgetBar budget={grant.budget} label="Budget do DeviceGrant" />
                    ) : (
                        <p className="text-muted">Budget: sem teto</p>
                    )}
                </div>
                <div className="flex shrink-0 flex-wrap justify-end">
                    <button
                        type="button"
                        onClick={() => setEditing((open) => !open)}
                        aria-expanded={editing}
                        className="flex min-h-11 items-center rounded-lg px-3 text-sm font-medium hover:bg-canvas"
                    >
                        Editar
                    </button>
                    <button
                        type="button"
                        onClick={revoke}
                        className="flex min-h-11 items-center rounded-lg px-3 text-sm font-medium text-danger hover:bg-canvas"
                    >
                        Revogar
                    </button>
                </div>
            </div>
            {editing && (
                <>
                    <EditGrant grant={grant} base={base} onDone={() => setEditing(false)} />
                    <div className="border-t border-line pt-3">
                        <BudgetForm
                            url={`${base}/grants/${grant.id}/budget`}
                            budget={grant.budget}
                            title="Budget do DeviceGrant"
                            onDone={() => setEditing(false)}
                        />
                    </div>
                </>
            )}
        </li>
    );
}

function EditGrant({ grant, base, onDone }: { grant: GrantCard; base: string; onDone: () => void }) {
    const form = useForm<Policy>({
        autonomy_cap: grant.autonomy_cap,
        approvals_locked: grant.approvals_locked,
    });
    const above = grant.agents.filter((agent) => ORDER.indexOf(agent.autonomy) > ORDER.indexOf(form.data.autonomy_cap));
    const submit = (event: { preventDefault: () => void }) => {
        event.preventDefault();
        form.put(`${base}/grants/${grant.id}`, {
            onSuccess: onDone,
            preserveScroll: true,
        });
    };

    return (
        <form onSubmit={submit} className="flex flex-col gap-2">
            <PolicyFields policy={form.data} onChange={(policy) => form.setData(policy)} />
            {above.length > 0 && (
                <p role="status" className="text-muted">
                    os Agents acima do teto descem no próximo Run: {above.map((agent) => agent.name).join(', ')}
                </p>
            )}
            <div className="flex justify-end gap-2">
                <button type="button" onClick={onDone} className="min-h-11 rounded-lg px-4 text-muted hover:text-ink">
                    Cancelar
                </button>
                <button
                    type="submit"
                    disabled={form.processing}
                    className="min-h-11 rounded-lg border border-line px-4 font-medium hover:bg-canvas disabled:opacity-60"
                >
                    Salvar autonomia
                </button>
            </div>
        </form>
    );
}

function NewGrant({ device, base }: { device: DeviceCard; base: string }) {
    const form = useForm<{ folders: string[] } & Policy>({
        folders: [''],
        autonomy_cap: 'edits_allowed',
        approvals_locked: true,
    });
    const [refusal, setRefusal] = useState<string | null>(null);
    const listId = `roots-${device.id}`;
    const setFolder = (index: number, value: string) => {
        setRefusal(null);
        form.setData(
            'folders',
            form.data.folders.map((folder, at) => (at === index ? value : folder)),
        );
    };
    const submit = (event: { preventDefault: () => void }) => {
        event.preventDefault();
        const folders = form.data.folders.map((folder) => folder.trim()).filter((folder) => folder !== '');
        const problem = checkFolders(device.roots, folders);
        setRefusal(problem);
        if (problem === null) {
            form.transform((data) => ({ ...data, folders }));
            form.post(`${base}/grants`, {
                onSuccess: () => form.setData('folders', ['']),
            });
        }
    };
    const error = refusal ?? form.errors.folders;

    return (
        <form onSubmit={submit} className="flex flex-col gap-2">
            <h3 className="font-medium">Novo DeviceGrant neste Workspace</h3>
            <datalist id={listId}>
                {device.roots.map((root) => (
                    <option key={root} value={root} />
                ))}
            </datalist>
            {form.data.folders.map((folder, index) => (
                <input
                    key={index}
                    aria-label={`Pasta ${index + 1}`}
                    list={listId}
                    value={folder}
                    onChange={(event) => setFolder(index, event.target.value)}
                    placeholder="/caminho/absoluto"
                    className={`${field} font-mono`}
                />
            ))}
            {error && (
                <p role="alert" className="text-danger">
                    {error}
                </p>
            )}
            <PolicyFields
                policy={form.data}
                onChange={(policy) => form.setData((current) => ({ ...current, ...policy }))}
            />
            <div className="flex gap-2">
                <button
                    type="button"
                    disabled={form.data.folders.length >= MAX_FOLDERS}
                    onClick={() => form.setData('folders', [...form.data.folders, ''])}
                    className="min-h-11 rounded-lg border border-line px-4 font-medium hover:bg-canvas disabled:opacity-60"
                >
                    Adicionar pasta
                </button>
                <button
                    type="submit"
                    disabled={form.processing}
                    className="min-h-11 rounded-lg border border-line px-4 font-medium hover:bg-canvas disabled:opacity-60"
                >
                    Criar DeviceGrant
                </button>
            </div>
        </form>
    );
}

const UNITS: [Intl.RelativeTimeFormatUnit, number][] = [
    ['day', 86_400],
    ['hour', 3_600],
    ['minute', 60],
];

function formatRelative(value: string): string {
    const seconds = Math.round((new Date(value).getTime() - Date.now()) / 1000);
    const formatter = new Intl.RelativeTimeFormat('pt-BR', { numeric: 'auto' });
    const [unit, size] = UNITS.find(([, size]) => Math.abs(seconds) >= size) ?? ['second', 1];

    return formatter.format(Math.round(seconds / size), unit);
}

Index.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
