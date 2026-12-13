import { Form, Head, Link, router, useHttp, usePage } from '@inertiajs/react';
import { type ReactNode, useEffect, useRef, useState } from 'react';

import CliChip from '@/components/CliChip';
import AgentAvatar from '@/components/AgentAvatar';
import AgentInstructions, { type Instructions } from '@/components/AgentInstructions';
import AgentMemory, { type Memory } from '@/components/AgentMemory';
import BudgetBar from '@/components/BudgetBar';
import BudgetForm from '@/components/BudgetForm';
import AgentTools, { type AgentToolsProps } from '@/components/AgentTools';
import { AUTONOMY_LABEL } from '@/components/AgentFormParts';
import EditAgentDrawer from '@/components/EditAgentDrawer';
import MaestroBindingDrawer from '@/components/MaestroBindingDrawer';
import type { FormGrant } from '@/components/NewAgentDrawer';
import RunsTab from '@/components/RunsTab';
import TabBar, { tabPanel } from '@/components/TabBar';
import { useQuery } from '@/hooks/useQuery';
import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import ShellLayout, { BackToList, LockIcon, ringOf } from '@/layouts/ShellLayout';
import { type Key, useI18n } from '@/lib/i18n';
import type { BudgetUsage } from '@/types/budgets';
import type { AgentActivity, AgentUpdate, AutonomyLevel, Kit } from '@/types/agents';
import type { RunPayload } from '@/types/runs';
import { APPROVAL_NOTE, type Cli } from '@/lib/clis';
import type { DeviceState, Inventory } from '@/types/devices';
import type { ChannelVisibility, Shell } from '@/types/shell';

type Agent = {
    id: number;
    name: string;
    description: string | null;
    cli: Cli;
    model: string | null;
    kit: Kit;
    paused: boolean;
    paused_reason: string | null;
    archived: boolean;
    is_maestro: boolean;
    root: string;
    autonomy: AutonomyLevel;
    effective: AutonomyLevel;
    /** `null` with `device` for the `Maestro` before it is bound. */
    autonomy_cap: AutonomyLevel | null;
    device: { name: string; state: DeviceState } | null;
};

type AgentChannel = { id: number; name: string; visibility: ChannelVisibility };

type QueueRun = RunPayload & {
    conversation_label: string;
    root_id: number;
    thread_parent_message_id: number | null;
    task_id: number | null;
};

const WAITING: Record<NonNullable<RunPayload['wait_reason']>, Key> = {
    device_offline: 'agent.wait_device',
    session_busy: 'agent.wait_session',
    cap_reached: 'agent.wait_cap',
    root_busy: 'agent.wait_root',
};

function runState(run: QueueRun): Key {
    if (run.status === 'running') {
        return run.stopping ? 'run.stopping' : run.pending_approvals > 0 ? 'run.awaiting_approval' : 'run.running';
    }

    return run.wait_reason ? WAITING[run.wait_reason] : 'run.queued';
}

const DEVICE_STATES: Record<DeviceState, Key> = {
    online: 'agent.device_online',
    offline: 'agent.device_offline',
    revoked: 'agent.device_revoked',
};

type Props = {
    agent: Agent;
    budget: BudgetUsage | null;
    /** Only for an `Owner` or `Admin`. */
    grant_budget: BudgetUsage | null;
    edit: { folders: string[]; inventory: Inventory | null } | null;
    tools: AgentToolsProps | null;
    instructions: Instructions;
    memory: Memory | null;
    channels: AgentChannel[];
    queue: QueueRun[];
    hidden_count: number | null;
    /** The `DeviceGrant`s the `Maestro` can bind to: only for the `Maestro`, and only for an `Owner` or `Admin`. */
    binding_grants: FormGrant[] | null;
};

const QUEUE_PROPS = { only: ['queue', 'hidden_count', 'budget', 'grant_budget'], preserveScroll: true };

const primaryAction =
    'flex min-h-11 shrink-0 items-center justify-center rounded-lg bg-accent px-4 text-sm font-medium text-on-accent hover:opacity-90';

export default function Show({
    agent,
    budget,
    grant_budget,
    edit,
    tools,
    instructions,
    memory,
    channels,
    queue,
    hidden_count,
    binding_grants,
}: Props) {
    const { t, date } = useI18n();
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
    const [paused, setPaused] = useState(agent.paused);
    const [activity, setActivity] = useState<AgentActivity>('idle');
    const [editingBudget, setEditingBudget] = useState(false);
    const canEdit = edit !== null;
    const unboundMaestro = agent.is_maestro && agent.device === null;
    // An `Owner` or `Admin` edits the instructions of the `Maestro` before it has a `Device`.
    const canEditInstructions = canEdit || (agent.is_maestro && binding_grants !== null);
    const scroller = useRef<HTMLDivElement>(null);
    const budgetSection = useRef<HTMLElement>(null);
    // "Ajustar o Budget" of a `Run` that the `Budget` stopped ends in `#budget`: the form opens in view.
    useEffect(() => {
        if (window.location.hash !== '#budget') {
            return;
        }
        setEditingBudget(canEdit);
        // No `id="budget"`: Inertia would `scrollIntoView` it and move the shell, whose `main` clips but still scrolls.
        const box = scroller.current;
        const section = budgetSection.current;
        if (box && section) {
            box.scrollTop += section.getBoundingClientRect().top - box.getBoundingClientRect().top - 16;
            // The form renders on the next frame; its first field takes the focus without moving the shell.
            requestAnimationFrame(() => section.querySelector('input')?.focus({ preventScroll: true }));
        }
    }, [canEdit]);
    const { param, setParams } = useQuery();
    const tab = param('tab') === 'runs' ? 'runs' : 'overview';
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
                <BackToList className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink min-[821px]:hidden" />
                <h1 className="truncate font-display text-lg font-semibold">@{agent.name}</h1>
            </header>
            <div ref={scroller} className="flex flex-col gap-6 overflow-y-auto p-4">
                {agent.archived && (
                    <p role="status" className="rounded-lg border border-line px-4 py-3 text-sm">
                        {t('agent.archived_notice', { name: agent.name })}
                    </p>
                )}
                {unboundMaestro && (
                    <div
                        role="status"
                        className="flex flex-col gap-3 rounded-r-lg border border-l-4 border-line border-l-accent bg-canvas px-4 py-3 text-sm min-[821px]:flex-row min-[821px]:items-center"
                    >
                        <p className="flex-1">
                            <span className="font-medium">{t('maestro.unbound_title')}</span>{' '}
                            {t(
                                binding_grants === null
                                    ? 'maestro.unbound_notice'
                                    : binding_grants.length === 0
                                      ? 'maestro.unbound_no_grants'
                                      : 'maestro.unbound_notice_admin',
                            )}
                        </p>
                        {binding_grants !== null &&
                            (binding_grants.length === 0 ? (
                                <Link href={`/workspaces/${shell.workspace.id}/devices`} className={primaryAction}>
                                    {t('maestro.open_devices')}
                                </Link>
                            ) : (
                                <MaestroBindingDrawer
                                    workspaceId={shell.workspace.id}
                                    agentId={agent.id}
                                    bound={false}
                                    grants={binding_grants}
                                    className={primaryAction}
                                />
                            ))}
                    </div>
                )}
                <TabBar
                    label={t('agent.tabs_label')}
                    value={tab}
                    onChange={(id) => setParams({ tab: id === 'overview' ? null : id, status: null, page: null })}
                    tabs={[
                        { id: 'overview', label: t('agent.tab_overview') },
                        { id: 'runs', label: t('agent.tab_runs') },
                    ]}
                />
                {tab === 'runs' && (
                    <div {...tabPanel('runs')}>
                        <RunsTab
                            url={`/workspaces/${shell.workspace.id}/agents/${agent.id}/runs`}
                            timeZone={shell.workspace.timezone}
                            showAgent={false}
                        />
                    </div>
                )}
                {tab === 'overview' && (
                    <div {...tabPanel('overview')} className="flex flex-col gap-6">
                        {/* On a phone the text keeps the width and "Editar" goes below it. */}
                        <section className="flex flex-wrap items-start gap-4">
                            <AgentAvatar kit={agent.kit} size={64} ring={ring} agentId={agent.id} />
                            <div className="flex min-w-0 flex-1 basis-56 flex-col gap-0.5">
                                <h2 className="truncate font-display text-xl font-semibold">
                                    @{agent.name}
                                    {paused && (
                                        <span className="ml-2 rounded-full border border-line px-2 py-0.5 align-middle font-sans text-xs font-medium text-muted">
                                            {t('agent.paused')}
                                        </span>
                                    )}
                                </h2>
                                {agent.is_maestro && <p className="text-sm">{t('maestro.about')}</p>}
                                {/* The stored description of the `Maestro` is the same in every Workspace; the line above says it in words. */}
                                {agent.description && !agent.is_maestro && (
                                    <p className="text-sm break-words">{agent.description}</p>
                                )}
                                <p className="text-sm text-muted">
                                    <CliChip cli={agent.cli} />{' '}
                                    {agent.model
                                        ? t('agent.model_named', { model: agent.model })
                                        : t('agent.model_default')}
                                </p>
                                {!unboundMaestro && (
                                    <p className="text-sm text-muted">
                                        {agent.device === null
                                            ? t('agent.unbound')
                                            : t('agent.device_line', {
                                                  name: agent.device.name,
                                                  state: t(DEVICE_STATES[agent.device.state]),
                                              })}
                                    </p>
                                )}
                                <p className="text-sm text-muted">
                                    {agent.effective !== agent.autonomy
                                        ? t('agent.limited', {
                                              level: t(AUTONOMY_LABEL[agent.autonomy]),
                                              cap: t(AUTONOMY_LABEL[agent.effective]),
                                          })
                                        : t(AUTONOMY_LABEL[agent.autonomy])}
                                </p>
                                {agent.effective === 'supervised' && (
                                    <p className="text-sm text-muted">{t(APPROVAL_NOTE[agent.cli])}</p>
                                )}
                                <p className="break-all font-mono text-sm text-muted">{agent.root}</p>
                                {paused && agent.paused_reason && <p className="text-sm">{agent.paused_reason}</p>}
                            </div>
                            {binding_grants && !unboundMaestro && (
                                <MaestroBindingDrawer
                                    workspaceId={shell.workspace.id}
                                    agentId={agent.id}
                                    bound={agent.device !== null}
                                    grants={binding_grants}
                                    className="ml-auto flex min-h-11 shrink-0 items-center rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas"
                                />
                            )}
                            {edit && agent.autonomy_cap !== null && (
                                <EditAgentDrawer
                                    workspaceId={shell.workspace.id}
                                    agent={{ ...agent, autonomy_cap: agent.autonomy_cap }}
                                    folders={edit.folders}
                                    inventory={edit.inventory}
                                    usedKits={shell.agents
                                        .filter((other) => other.id !== agent.id)
                                        .map((other) => other.kit)}
                                    className="ml-auto flex min-h-11 shrink-0 items-center rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas"
                                />
                            )}
                            {edit && !agent.archived && !agent.is_maestro && (
                                <Form
                                    action={`/workspaces/${shell.workspace.id}/agents/${agent.id}/archive`}
                                    method="post"
                                    onBefore={() => window.confirm(t('agent.archive_confirm', { name: agent.name }))}
                                >
                                    {({ processing }) => (
                                        <button
                                            type="submit"
                                            disabled={processing}
                                            className="flex min-h-11 shrink-0 items-center rounded-lg px-4 text-sm font-medium text-danger hover:bg-canvas disabled:opacity-60"
                                        >
                                            {t('agent.archive')}
                                        </button>
                                    )}
                                </Form>
                            )}
                        </section>
                        <section ref={budgetSection} className="flex max-w-3xl flex-col gap-3">
                            <div className="flex items-center justify-between gap-2">
                                <h2 className="font-display text-base font-semibold">Budget</h2>
                                {edit && (
                                    <button
                                        type="button"
                                        aria-expanded={editingBudget}
                                        onClick={() => setEditingBudget((open) => !open)}
                                        className="flex min-h-11 items-center rounded-lg px-3 text-sm font-medium hover:bg-canvas"
                                    >
                                        {editingBudget
                                            ? t('agent.budget_close')
                                            : budget
                                              ? t('agent.budget_edit')
                                              : t('agent.budget_set')}
                                    </button>
                                )}
                            </div>
                            {budget ? (
                                <BudgetBar budget={budget} label={`@${agent.name}`} />
                            ) : (
                                <p className="text-sm text-muted">{t('agent.no_budget', { name: agent.name })}</p>
                            )}
                            {grant_budget && <BudgetBar budget={grant_budget} label="DeviceGrant" />}
                            {edit && editingBudget && (
                                <BudgetForm
                                    url={`/workspaces/${shell.workspace.id}/agents/${agent.id}/budget`}
                                    budget={budget}
                                    title={t('agent.budget_title', { name: agent.name })}
                                    onDone={() => setEditingBudget(false)}
                                />
                            )}
                        </section>
                        <section className="flex flex-col gap-1">
                            <div className="flex items-center justify-between gap-2">
                                <h2 className="font-display text-base font-semibold">{t('agent.queue')}</h2>
                                {canStopAll && (queue.length > 0 || (hidden_count ?? 0) > 0) && (
                                    <Form
                                        action={`/workspaces/${shell.workspace.id}/agents/${agent.id}/runs`}
                                        method="delete"
                                        options={{ preserveScroll: true }}
                                        onBefore={() =>
                                            window.confirm(t('agent.stop_all_confirm', { name: agent.name }))
                                        }
                                    >
                                        {({ processing }) => (
                                            <button
                                                type="submit"
                                                disabled={processing}
                                                className="flex min-h-11 items-center rounded-lg px-3 text-sm font-medium text-danger hover:bg-canvas disabled:opacity-60"
                                            >
                                                {t('agent.stop_all')}
                                            </button>
                                        )}
                                    </Form>
                                )}
                            </div>
                            {queue.length === 0 ? (
                                <p className="text-sm text-muted">{t('agent.queue_empty')}</p>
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
                                                    {date(run.triggered_at)} · {t(runState(run))}
                                                </span>
                                            </div>
                                            <button
                                                type="button"
                                                onClick={() => stop(run)}
                                                disabled={http.processing || run.stopping}
                                                aria-label={t('agent.stop_in', { label: run.conversation_label })}
                                                className="min-h-11 shrink-0 rounded-lg px-3 text-sm text-muted hover:text-ink disabled:opacity-60"
                                            >
                                                {t('run.stop')}
                                            </button>
                                        </li>
                                    ))}
                                </ul>
                            )}
                            {hidden_count !== null && hidden_count > 0 && (
                                <p className="text-sm text-muted">{t('agent.hidden', { count: hidden_count })}</p>
                            )}
                        </section>
                        <AgentInstructions
                            key={`instructions-${agent.id}`}
                            instructions={instructions}
                            url={`/workspaces/${shell.workspace.id}/agents/${agent.id}/instructions`}
                            agentName={agent.name}
                            canEdit={canEditInstructions}
                            defaultUrl={
                                agent.is_maestro
                                    ? `/workspaces/${shell.workspace.id}/agents/${agent.id}/instructions/default`
                                    : undefined
                            }
                        />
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
                                <p className="text-sm text-muted">{t('agent.no_channels')}</p>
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
                )}
            </div>
        </>
    );
}

Show.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
