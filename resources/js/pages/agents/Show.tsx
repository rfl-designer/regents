import { Head, Link, usePage } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import AgentAvatar from '@/components/AgentAvatar';
import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import ShellLayout, { LockIcon, ringOf, useShowChannelList } from '@/layouts/ShellLayout';
import type { AgentActivity, AgentUpdate, Kit } from '@/types/agents';
import type { DeviceState } from '@/types/devices';
import type { ChannelVisibility, Shell } from '@/types/shell';

type Agent = {
    id: number;
    name: string;
    cli: 'claude';
    model: string | null;
    kit: Kit;
    paused: boolean;
    paused_reason: string | null;
    root: string;
    device: { name: string; state: DeviceState };
};

type AgentChannel = { id: number; name: string; visibility: ChannelVisibility };

const DEVICE_STATES: Record<DeviceState, string> = { online: 'Online', offline: 'Offline', revoked: 'Revogado' };

export default function Show({ agent, channels }: { agent: Agent; channels: AgentChannel[] }) {
    const { shell } = usePage<{ shell: Shell }>().props;
    const showChannelList = useShowChannelList();
    const [paused, setPaused] = useState(agent.paused);
    const [activity, setActivity] = useState<AgentActivity>('idle');
    const [source, setSource] = useState(agent);
    if (source !== agent) {
        setSource(agent);
        setPaused(agent.paused);
    }
    useStreamEvent<AgentUpdate>('agent.updated', (update) => {
        if (update.id === agent.id) {
            setPaused(update.paused);
            setActivity(update.activity);
        }
    });
    const ring = ringOf({ paused, activity, device: agent.device });

    return (
        <>
            <Head title={`@${agent.name}`} />
            <header className="flex min-h-14 items-center gap-2 border-b border-line px-2 min-[821px]:px-4">
                <button
                    type="button"
                    onClick={showChannelList}
                    className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink min-[821px]:hidden"
                >
                    ← Voltar
                </button>
                <h1 className="truncate font-display text-lg font-semibold">Agent</h1>
            </header>
            <div className="flex flex-col gap-6 overflow-y-auto p-4">
                <section className="flex items-center gap-4">
                    <AgentAvatar kit={agent.kit} size={64} ring={ring} agentId={agent.id} />
                    <div className="flex min-w-0 flex-col gap-0.5">
                        <h2 className="truncate font-display text-xl font-semibold">
                            @{agent.name}
                            {paused && (
                                <span className="ml-2 rounded-full border border-line px-2 py-0.5 align-middle font-sans text-xs font-medium text-muted">
                                    Pausado
                                </span>
                            )}
                        </h2>
                        <p className="text-sm text-muted">
                            {agent.cli} · {agent.model ?? 'padrão'}
                        </p>
                        <p className="text-sm text-muted">
                            Device {agent.device.name} · {DEVICE_STATES[agent.device.state]}
                        </p>
                        <p className="break-all font-mono text-sm text-muted">{agent.root}</p>
                        {paused && agent.paused_reason && <p className="text-sm">{agent.paused_reason}</p>}
                    </div>
                </section>
                <section className="flex flex-col gap-1">
                    <h2 className="font-display text-base font-semibold">Channels</h2>
                    {channels.length === 0 ? (
                        <p className="text-sm text-muted">Nenhum Channel que você veja.</p>
                    ) : (
                        <ul className="flex flex-col">
                            {channels.map((channel) => (
                                <li key={channel.id}>
                                    <Link
                                        href={`/workspaces/${shell.workspace.id}/channels/${channel.id}`}
                                        className="flex min-h-11 items-center rounded-lg px-2 text-sm hover:bg-canvas"
                                    >
                                        <span aria-hidden="true" className="mr-1 font-mono text-muted">
                                            {channel.visibility === 'private' ? <LockIcon /> : '#'}
                                        </span>
                                        {channel.name}
                                    </Link>
                                </li>
                            ))}
                        </ul>
                    )}
                </section>
            </div>
        </>
    );
}

Show.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
