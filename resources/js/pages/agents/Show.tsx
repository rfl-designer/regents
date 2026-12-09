import { Form, Head, Link, router, useHttp, usePage } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import CliChip from '@/components/CliChip';
import AgentAvatar from '@/components/AgentAvatar';
import AgentMemory, { type Memory } from '@/components/AgentMemory';
import BudgetBar from '@/components/BudgetBar';
import BudgetForm from '@/components/BudgetForm';
import AgentTools, { type AgentToolsProps } from '@/components/AgentTools';
import { AUTONOMY_LABEL } from '@/components/AgentFormParts';
import EditAgentDrawer from '@/components/EditAgentDrawer';
import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import ShellLayout, { LockIcon, ringOf, useShowChannelList } from '@/layouts/ShellLayout';
import type { BudgetUsage } from '@/types/budgets';
import type { AgentActivity, AgentUpdate, AutonomyLevel, Kit } from '@/types/agents';
import type { RunPayload } from '@/types/runs';
import { APPROVAL_NOTE, type Cli } from '@/lib/clis';
import type { DeviceState, Inventory } from '@/types/devices';
import type { ChannelVisibility, Shell } from '@/types/shell';

type Agent = {
    id: number;
    name: string;
    cli: Cli;
    model: string | null;
    kit: Kit;
    paused: boolean;
    paused_reason: string | null;
    root: string;
    autonomy: AutonomyLevel;
    effective: AutonomyLevel;
    autonomy_cap: AutonomyLevel;
    device: { name: string; state: DeviceState };
};

type AgentChannel = { id: number; name: string; visibility: ChannelVisibility };

type QueueRun = RunPayload & {
    conversation_label: string;
    root_id: number;
    thread_parent_message_id: number | null;
    task_id: number | null;
};

const WAITING: Record<NonNullable<RunPayload['wait_reason']>, string> = {
    device_offline: 'Aguardando o Device',
    agent_busy: 'Aguardando o Agent ficar livre',
    root_busy: 'Aguardando a pasta ficar livre',
};

function runState(run: QueueRun): string {
    if (run.status === 'running') {
        return run.stopping ? 'Parando…' : run.pending_approvals > 0 ? 'Aguardando aprovação' : 'Em execução';
    }

    return run.wait_reason ? WAITING[run.wait_reason] : 'Na fila';
}

const TRIGGERED = new Intl.DateTimeFormat('pt-BR', {
    dateStyle: 'short',
    timeStyle: 'short',
});

const DEVICE_STATES: Record<DeviceState, string> = {
    online: 'Online',
    offline: 'Offline',
    revoked: 'Revogado',
};

type Props = {
    agent: Agent;
    budget: BudgetUsage | null;
    /** Only for an `Owner` or `Admin`. */
    grant_budget: BudgetUsage | null;
    edit: { folders: string[]; inventory: Inventory | null } | null;
    tools: AgentToolsProps | null;
    memory: Memory | null;
    channels: AgentChannel[];
    queue: QueueRun[];
    hidden_count: number | null;
};

const QUEUE_PROPS = { only: ['queue', 'hidden_count', 'budget', 'grant_budget'], preserveScroll: true };

export default function Show({
    agent,
    budget,
    grant_budget,
    edit,
    tools,
    memory,
    channels,
    queue,
    hidden_count,
}: Props) {
    const { shell } = usePage<{ shell: Shell }>().props;
    const http = useHttp<object, unknown>();
    const canStopAll = shell.member.role !== 'member';
    const stop = (run: QueueRun) =>
        void http
            .delete(`/workspaces/${shell.workspace.id}/channels/${run.channel_id}/runs/${run.id}`)
            .then(() => router.reload(QUEUE_PROPS));
    useStreamEvent<RunPayload>('run.updated', (run) => {
        if (run.agent_id === agent.id) {
            router.reload(QUEUE_PROPS);
        }
    });
    const showChannelList = useShowChannelList();
    const [paused, setPaused] = useState(agent.paused);
    const [activity, setActivity] = useState<AgentActivity>('idle');
    const [editingBudget, setEditingBudget] = useState(false);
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
                {/* On a phone the text keeps the width and "Editar" goes below it. */}
                <section className="flex flex-wrap items-center gap-4">
                    <AgentAvatar kit={agent.kit} size={64} ring={ring} agentId={agent.id} />
                    <div className="flex min-w-0 flex-1 basis-56 flex-col gap-0.5">
                        <h2 className="truncate font-display text-xl font-semibold">
                            @{agent.name}
                            {paused && (
                                <span className="ml-2 rounded-full border border-line px-2 py-0.5 align-middle font-sans text-xs font-medium text-muted">
                                    Pausado
                                </span>
                            )}
                        </h2>
                        <p className="text-sm text-muted">
                            <CliChip cli={agent.cli} /> {agent.model ? `modelo ${agent.model}` : 'modelo padrão'}
                        </p>
                        <p className="text-sm text-muted">
                            Device {agent.device.name} · {DEVICE_STATES[agent.device.state]}
                        </p>
                        <p className="text-sm text-muted">
                            {AUTONOMY_LABEL[agent.autonomy]}
                            {agent.effective !== agent.autonomy &&
                                ` (limitado a ${AUTONOMY_LABEL[agent.effective]} pelo DeviceGrant)`}
                        </p>
                        {agent.effective === 'supervised' && (
                            <p className="text-sm text-muted">{APPROVAL_NOTE[agent.cli]}</p>
                        )}
                        <p className="break-all font-mono text-sm text-muted">{agent.root}</p>
                        {paused && agent.paused_reason && <p className="text-sm">{agent.paused_reason}</p>}
                    </div>
                    {edit && (
                        <EditAgentDrawer
                            workspaceId={shell.workspace.id}
                            agent={agent}
                            folders={edit.folders}
                            inventory={edit.inventory}
                            usedKits={shell.agents.filter((other) => other.id !== agent.id).map((other) => other.kit)}
                            className="ml-auto flex min-h-11 shrink-0 items-center rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas"
                        />
                    )}
                </section>
                <section className="flex max-w-3xl flex-col gap-3">
                    <div className="flex items-center justify-between gap-2">
                        <h2 className="font-display text-base font-semibold">Budget</h2>
                        {edit && (
                            <button
                                type="button"
                                aria-expanded={editingBudget}
                                onClick={() => setEditingBudget((open) => !open)}
                                className="flex min-h-11 items-center rounded-lg px-3 text-sm font-medium hover:bg-canvas"
                            >
                                {editingBudget ? 'Fechar' : budget ? 'Editar teto' : 'Definir Budget'}
                            </button>
                        )}
                    </div>
                    {budget ? (
                        <BudgetBar budget={budget} label={`@${agent.name}`} />
                    ) : (
                        <p className="text-sm text-muted">Sem Budget: @{agent.name} roda sem teto de tokens.</p>
                    )}
                    {grant_budget && <BudgetBar budget={grant_budget} label="DeviceGrant" />}
                    {edit && editingBudget && (
                        <BudgetForm
                            url={`/workspaces/${shell.workspace.id}/agents/${agent.id}/budget`}
                            budget={budget}
                            title={`Teto de @${agent.name}`}
                            onDone={() => setEditingBudget(false)}
                        />
                    )}
                </section>
                <section className="flex flex-col gap-1">
                    <div className="flex items-center justify-between gap-2">
                        <h2 className="font-display text-base font-semibold">Fila</h2>
                        {canStopAll && (queue.length > 0 || (hidden_count ?? 0) > 0) && (
                            <Form
                                action={`/workspaces/${shell.workspace.id}/agents/${agent.id}/runs`}
                                method="delete"
                                options={{ preserveScroll: true }}
                                onBefore={() =>
                                    window.confirm(`Parar todos os Runs de @${agent.name}, em todos os Channels?`)
                                }
                            >
                                {({ processing }) => (
                                    <button
                                        type="submit"
                                        disabled={processing}
                                        className="flex min-h-11 items-center rounded-lg px-3 text-sm font-medium text-danger hover:bg-canvas disabled:opacity-60"
                                    >
                                        Parar tudo
                                    </button>
                                )}
                            </Form>
                        )}
                    </div>
                    {queue.length === 0 ? (
                        <p className="text-sm text-muted">Nenhum Run na fila nem em execução.</p>
                    ) : (
                        <ul className="flex flex-col">
                            {queue.map((run) => (
                                <li key={run.id} className="flex items-center justify-between gap-2">
                                    <div className="flex min-w-0 flex-col py-1">
                                        <Link
                                            href={`/workspaces/${shell.workspace.id}/channels/${run.root_id}${run.task_id ? `?task=${run.task_id}` : run.thread_parent_message_id ? `?thread=${run.thread_parent_message_id}` : ''}`}
                                            className="truncate text-sm font-medium hover:underline"
                                        >
                                            {run.conversation_label}
                                        </Link>
                                        <span className="text-xs text-muted">
                                            {TRIGGERED.format(new Date(run.triggered_at))} · {runState(run)}
                                        </span>
                                    </div>
                                    <button
                                        type="button"
                                        onClick={() => stop(run)}
                                        disabled={http.processing || run.stopping}
                                        aria-label={`Parar o Run em ${run.conversation_label}`}
                                        className="min-h-11 shrink-0 rounded-lg px-3 text-sm text-muted hover:text-ink disabled:opacity-60"
                                    >
                                        Parar
                                    </button>
                                </li>
                            ))}
                        </ul>
                    )}
                    {hidden_count !== null && hidden_count > 0 && (
                        <p className="text-sm text-muted">
                            {hidden_count === 1
                                ? 'Mais 1 Run em um Channel de que você não participa.'
                                : `Mais ${hidden_count} Runs em Channels de que você não participa.`}
                        </p>
                    )}
                </section>
                {memory && (
                    <AgentMemory
                        key={`memory-${agent.id}`}
                        memory={memory}
                        url={`/workspaces/${shell.workspace.id}/agents/${agent.id}/memory`}
                        agentName={agent.name}
                    />
                )}
                {tools && (
                    <AgentTools
                        // Another Agent in the same page component starts its own form.
                        key={`tools-${agent.id}`}
                        base={`/workspaces/${shell.workspace.id}/agents/${agent.id}`}
                        workspaceId={shell.workspace.id}
                        tools={tools}
                    />
                )}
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
