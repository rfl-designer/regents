import { Form, Head, router, usePage } from '@inertiajs/react';
import { type ReactNode } from 'react';

import PairingNotice from '@/components/PairingNotice';
import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import ShellLayout, { useShowChannelList } from '@/layouts/ShellLayout';
import type { DeviceCard, DeviceState, Inventory } from '@/types/devices';
import type { Shell } from '@/types/shell';

type Props = { pair_command: string; devices: DeviceCard[] };

const PLATFORMS = { macos: 'macOS', linux: 'Linux' };

const STATES: Record<DeviceState, string> = { online: 'Online', offline: 'Offline', revoked: 'Revogado' };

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
                    <pre className="overflow-x-auto rounded-lg bg-canvas p-3 font-mono text-sm">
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
            <Form action={base} method="put" className="flex gap-2">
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
                            className={field}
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
                {device.last_connected_at && ` · última conexão ${formatRelative(device.last_connected_at)}`}
            </p>
            {device.outdated && (
                <p className="text-sm text-danger">
                    daemon desatualizado — atualize o <code className="font-mono">regents-device</code> na máquina e
                    rode <code className="font-mono">regents-device run</code> de novo
                </p>
            )}
            {!revoked && <InventoryLine inventory={device.inventory} />}
            {!revoked && <Roots roots={device.roots} />}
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
    const { installed, version, logged_in } = inventory.claude;

    return (
        <p className="text-sm text-muted">
            {!installed && 'claude não instalado'}
            {installed && logged_in && `claude ${version ?? ''} — com login`}
            {installed && !logged_in && (
                <>
                    claude sem login — rode <code className="font-mono">claude</code> e faça login na máquina
                </>
            )}
        </p>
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
