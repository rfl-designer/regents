import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import AgentAvatar from '@/components/AgentAvatar';
import { fieldClass, Problem } from '@/components/AgentFormParts';
import RoutineDrawer from '@/components/RoutineDrawer';
import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import ShellLayout, { useShowChannelList } from '@/layouts/ShellLayout';
import { relativeIn, STATUS_CLASS, STATUS_LABEL, whenIn } from '@/lib/routines';
import type { RunPayload } from '@/types/runs';
import type { RoutineAgentOption, RoutineDestinationOption, RoutineItem } from '@/types/routines';
import type { Shell } from '@/types/shell';

type Props = {
    timezone: string;
    /** Only the `Owner` moves the `Workspace` to another timezone. */
    can_change_timezone: boolean;
    routines: RoutineItem[];
    agents: RoutineAgentOption[];
    destinations: RoutineDestinationOption[];
};

const badge = 'rounded-full border px-2 py-0.5 text-xs';

/** "Pausada por Ana" already says it is paused; an automatic reason gets the word in front. */
function pauseText(reason: string | null): string {
    const text = reason?.replace(/\.$/, '');

    return !text ? 'Pausada' : text.startsWith('Pausada') ? text : `Pausada · ${text}`;
}

export function PauseBadge({ routine }: { routine: RoutineItem }) {
    return (
        routine.paused && (
            <span className={`${badge} border-(--warn-border) bg-(--warn-badge-bg) text-(--warn-fg)`}>
                {pauseText(routine.pause_reason)}
            </span>
        )
    );
}

/** The timezone the schedules and the `Budget` windows turn in; a picker for the `Owner`. */
function TimezoneForm({
    workspaceId,
    timezone,
    canChange,
}: {
    workspaceId: number;
    timezone: string;
    canChange: boolean;
}) {
    const form = useForm({ timezone });
    if (!canChange) {
        return <p className="text-xs text-muted">Horários no fuso {timezone}.</p>;
    }
    const zones = Intl.supportedValuesOf('timeZone');

    return (
        <form
            onSubmit={(event) => {
                event.preventDefault();
                form.put(`/workspaces/${workspaceId}/timezone`, {
                    preserveScroll: true,
                });
            }}
            className="flex flex-col gap-1.5 text-sm"
        >
            <label htmlFor="workspace-timezone" className="font-medium">
                Fuso do Workspace
            </label>
            <div className="flex flex-wrap items-center gap-2">
                <select
                    id="workspace-timezone"
                    name="timezone"
                    value={form.data.timezone}
                    onChange={(event) => form.setData('timezone', event.target.value)}
                    className={`${fieldClass} min-w-0 max-w-full flex-1`}
                >
                    {!zones.includes(timezone) && <option value={timezone}>{timezone}</option>}
                    {zones.map((zone) => (
                        <option key={zone} value={zone}>
                            {zone}
                        </option>
                    ))}
                </select>
                <button
                    type="submit"
                    disabled={form.processing || form.data.timezone === timezone}
                    className="flex min-h-11 shrink-0 items-center rounded-lg border border-line px-4 font-medium hover:bg-canvas disabled:opacity-60"
                >
                    Salvar fuso
                </button>
            </div>
            <Problem text={form.errors.timezone} />
            <p className="text-xs text-muted">Vale para as agendas das Routines e para a virada dos Budgets.</p>
        </form>
    );
}

export default function Index({ timezone, can_change_timezone, routines, agents, destinations }: Props) {
    const page = usePage<{ shell: Shell }>();
    const { shell } = page.props;
    const base = `/workspaces/${shell.workspace.id}/routines`;
    const showChannelList = useShowChannelList();
    const [creating, setCreating] = useState(false);
    const filter = Number(new URLSearchParams(page.url.split('?')[1] ?? '').get('channel')) || null;
    const chosen = destinations.find((destination) => destination.id === filter);
    const shown = filter ? routines.filter((routine) => routine.destination.id === filter) : routines;
    useStreamEvent<RunPayload>('run.updated', (run) => {
        if (routines.some((routine) => routine.agent.id === run.agent_id)) {
            router.reload({ only: ['routines'] });
        }
    });

    return (
        <>
            <Head title="Routines" />
            <header className="flex min-h-14 items-center gap-2 border-b border-line px-2 min-[821px]:px-4">
                {chosen ? (
                    <Link
                        href={`/workspaces/${shell.workspace.id}/channels/${chosen.id}`}
                        className="flex min-h-11 min-w-0 items-center gap-1 rounded-lg px-2 text-sm text-muted hover:text-ink"
                    >
                        <span aria-hidden="true">←</span>
                        <span className="truncate">{chosen.label}</span>
                    </Link>
                ) : (
                    <button
                        type="button"
                        onClick={showChannelList}
                        className="flex min-h-11 items-center rounded-lg px-2 text-sm text-muted hover:text-ink min-[821px]:hidden"
                    >
                        ← Voltar
                    </button>
                )}
                <h1 className="truncate font-display text-lg font-semibold">Routines</h1>
                <button
                    type="button"
                    onClick={() => setCreating(true)}
                    className="ml-auto flex min-h-11 shrink-0 items-center rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas"
                >
                    Nova Routine
                </button>
            </header>
            <div className="flex max-w-3xl flex-col gap-4 overflow-y-auto p-4">
                <p className="max-w-prose text-sm text-muted">
                    Uma Routine manda uma instrução a um Agent num horário fixo. Cada disparo abre uma Thread nova.
                </p>
                {chosen && (
                    <p className="flex flex-wrap items-center gap-2 text-sm">
                        <span>
                            Só as de <span className="font-medium">{chosen.label}</span>.
                        </span>
                        <Link href={base} className="flex min-h-11 items-center rounded-lg px-2 text-accent underline">
                            Ver todas
                        </Link>
                    </p>
                )}
                {shown.length === 0 ? (
                    <div className="flex flex-col items-center gap-3 rounded-xl border border-dashed border-line p-6 text-center text-sm text-muted">
                        <p>
                            {chosen
                                ? 'Nenhuma Routine neste destino.'
                                : 'Nenhuma Routine ainda. Crie a primeira para um Agent rodar sozinho.'}
                        </p>
                        <button
                            type="button"
                            onClick={() => setCreating(true)}
                            className="min-h-11 rounded-lg bg-accent px-4 font-medium text-on-accent"
                        >
                            Nova Routine
                        </button>
                    </div>
                ) : (
                    <ul className="flex flex-col gap-2">
                        {shown.map((routine) => (
                            <li key={routine.id}>
                                <Link
                                    href={`${base}/${routine.id}`}
                                    className="flex min-h-11 items-start gap-3 rounded-xl border border-line bg-panel p-3 hover:bg-canvas"
                                >
                                    <AgentAvatar
                                        kit={routine.agent.kit}
                                        size={36}
                                        ring="idle"
                                        agentId={routine.agent.id}
                                    />
                                    <span className="flex min-w-0 flex-1 flex-col gap-1">
                                        <span className="break-words text-sm font-semibold">{routine.name}</span>
                                        <span className="break-words text-xs text-muted">
                                            @{routine.agent.name} · {routine.destination.label}
                                        </span>
                                        <span className="text-xs text-muted">
                                            {routine.schedule}
                                            {routine.next_at &&
                                                ` · próximo ${whenIn(routine.next_at, timezone)} (${relativeIn(routine.next_at)})`}
                                        </span>
                                        <span className="flex flex-wrap gap-1.5">
                                            <PauseBadge routine={routine} />
                                            {routine.last_status && (
                                                <span className="flex items-center gap-1 text-xs text-muted">
                                                    Último disparo:
                                                    <span className={`${badge} ${STATUS_CLASS[routine.last_status]}`}>
                                                        {STATUS_LABEL[routine.last_status]}
                                                    </span>
                                                </span>
                                            )}
                                        </span>
                                    </span>
                                </Link>
                            </li>
                        ))}
                    </ul>
                )}
                <div className="mt-4 border-t border-line pt-4">
                    <TimezoneForm
                        workspaceId={shell.workspace.id}
                        timezone={timezone}
                        canChange={can_change_timezone}
                    />
                </div>
            </div>
            <RoutineDrawer
                workspaceId={shell.workspace.id}
                timezone={timezone}
                agents={agents}
                destinations={destinations}
                channelId={filter}
                open={creating}
                onClose={() => setCreating(false)}
            />
        </>
    );
}

Index.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
