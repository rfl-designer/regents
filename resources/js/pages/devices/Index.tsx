import { Form, Head, usePage } from '@inertiajs/react';
import { type ReactNode } from 'react';

import PairingNotice from '@/components/PairingNotice';
import ShellLayout, { useShowChannelList } from '@/layouts/ShellLayout';
import type { DeviceCard, DeviceState } from '@/types/devices';
import type { Shell } from '@/types/shell';

type Props = { pair_command: string; devices: DeviceCard[] };

const PLATFORMS = { macos: 'macOS', linux: 'Linux' };

const STATES: Record<DeviceState, string> = { online: 'Online', offline: 'Offline', revoked: 'Revogado' };

const field =
    'min-h-11 min-w-0 flex-1 rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

export default function Index({ pair_command, devices }: Props) {
    const showChannelList = useShowChannelList();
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
                {device.last_connected_at && ` · última conexão ${formatDate(device.last_connected_at)}`}
            </p>
            {device.outdated && <p className="text-sm text-danger">Daemon desatualizado.</p>}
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

function formatDate(value: string): string {
    return new Date(value).toLocaleString('pt-BR');
}

Index.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
