import { useForm, useHttp } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';

import { drawerClass, fieldClass, Problem } from '@/components/AgentFormParts';
import BudgetBar from '@/components/BudgetBar';
import { useUnsavedGuard } from '@/hooks/useUnsavedGuard';
import { closeOnBackdrop } from '@/lib/dialogs';
import { useI18n } from '@/lib/i18n';
import { cronOf, type Preset, PRESETS, presetOf, whenIn } from '@/lib/routines';
import type { RoutineAgentOption, RoutineDestinationOption, RoutineDetail, SchedulePreview } from '@/types/routines';

const MAX_BYTES = 8192;

type Fields = {
    name: string;
    instruction: string;
    agent_id: number;
    channel_id: number;
    cron: string;
};

type Props = {
    workspaceId: number;
    timezone: string;
    agents: RoutineAgentOption[];
    destinations: RoutineDestinationOption[];
    /** The `Routine` being edited; absent when creating. */
    routine?: RoutineDetail;
    /** The `Routine` a new one starts from ("Duplicar"); the destination and the `Agent` stay only if the viewer has them. */
    copy?: RoutineDetail;
    /** The conversation the list is filtered by: the form opens with it as the destination. */
    channelId?: number | null;
    open: boolean;
    onClose: () => void;
};

/** The drawer of "Nova Routine" and "Editar", on the right, and a bottom sheet up to 430 px. */
export default function RoutineDrawer(props: Props) {
    const { t } = useI18n();
    const dialog = useRef<HTMLDialogElement>(null);
    const { open, onClose, routine, copy } = props;
    const title = t(routine ? 'routines.edit' : copy ? 'routines.duplicate' : 'routines.new');
    const dirty = useRef(false);
    const close = () => {
        if (!dirty.current || window.confirm(t('routines.close_confirm'))) {
            dirty.current = false;
            onClose();
        }
    };

    useEffect(() => {
        const element = dialog.current;
        if (open && element && !element.open) {
            element.showModal();
            element.querySelector<HTMLInputElement>('input[name="name"]')?.focus();
        } else if (!open && element?.open) {
            element.close();
        }
    }, [open]);

    return (
        <dialog
            ref={dialog}
            onCancel={(event) => {
                event.preventDefault();
                close();
            }}
            onClose={onClose}
            {...closeOnBackdrop}
            aria-labelledby="routine-drawer-title"
            className={drawerClass}
        >
            <div className="flex items-center justify-between gap-2 pb-4">
                <h2 id="routine-drawer-title" className="font-display text-lg font-semibold">
                    {title}
                </h2>
                <button
                    type="button"
                    onClick={close}
                    className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink"
                >
                    {t('common.close')}
                </button>
            </div>
            {open && <RoutineForm {...props} onCancel={close} onDirty={(value) => (dirty.current = value)} />}
        </dialog>
    );
}

type FormProps = Props & { onCancel: () => void; onDirty: (dirty: boolean) => void };

function RoutineForm(props: FormProps) {
    const { t, locale, number } = useI18n();
    const { workspaceId, timezone, agents, destinations, routine, copy, channelId, onClose, onCancel, onDirty } = props;
    const first =
        destinations.find((destination) => destination.id === (copy?.destination.id ?? channelId)) ?? destinations[0];
    const copiedAgent = copy && first?.agent_ids.includes(copy.agent.id) ? copy.agent.id : undefined;
    const copySuffix = ` ${t('routines.copy')}`;
    const form = useForm<Fields>({
        name: routine?.name ?? (copy ? `${copy.name.slice(0, 80 - copySuffix.length)}${copySuffix}` : ''),
        instruction: (routine ?? copy)?.instruction ?? '',
        agent_id: routine?.agent.id ?? copiedAgent ?? first?.agent_ids[0] ?? 0,
        channel_id: routine?.destination.id ?? first?.id ?? 0,
        cron: (routine ?? copy)?.cron ?? '0 9 * * 1-5',
    });
    const start = presetOf(form.data.cron);
    const [preset, setPreset] = useState<Preset>(start.preset);
    const [time, setTime] = useState(start.time);
    const [advanced, setAdvanced] = useState(start.preset === 'advanced' ? form.data.cron : '');
    const errors: Partial<Record<string, string>> = form.errors;

    const destination = destinations.find((candidate) => candidate.id === form.data.channel_id);
    const options = agents.filter((agent) => destination?.agent_ids.includes(agent.id));
    const target = agents.find((agent) => agent.id === form.data.agent_id);
    const bytes = new TextEncoder().encode(form.data.instruction).length;

    const schedule = (next: { preset?: Preset; time?: string; advanced?: string }) => {
        const values = { preset, time, advanced, ...next };
        setPreset(values.preset);
        setTime(values.time);
        setAdvanced(values.advanced);
        form.setData('cron', cronOf(values.preset, values.time, values.advanced));
    };
    const chooseDestination = (id: number) => {
        const next = destinations.find((candidate) => candidate.id === id);
        form.setData((current) => ({
            ...current,
            channel_id: id,
            agent_id: next?.agent_ids.includes(current.agent_id) ? current.agent_id : (next?.agent_ids[0] ?? 0),
        }));
    };
    const preview = useSchedulePreview(workspaceId, form.data.cron);
    const cronError = preview?.error ?? errors.cron;
    const missing =
        form.data.name.trim() === ''
            ? t('routines.missing_name')
            : options.length === 0
              ? t('routines.no_agent')
              : preview?.error
                ? t('routines.fix_schedule')
                : form.data.instruction.trim() === ''
                  ? t('routines.missing_instruction')
                  : bytes > MAX_BYTES
                    ? t('routines.instruction_over', { max: MAX_BYTES })
                    : null;
    const dirty = form.isDirty && !form.processing;
    useUnsavedGuard(dirty);
    useEffect(() => {
        onDirty(dirty);
    }, [dirty, onDirty]);

    const submit = (event: { preventDefault: () => void }) => {
        event.preventDefault();
        const base = `/workspaces/${workspaceId}/routines`;
        if (routine) {
            form.put(`${base}/${routine.id}`, { onSuccess: onClose });
        } else {
            form.post(base, { onSuccess: onClose });
        }
    };

    if (destinations.length === 0) {
        return <p className="text-sm text-muted">{t('routines.no_destinations')}</p>;
    }

    return (
        <form onSubmit={submit} className="flex flex-col gap-5">
            <label className="flex flex-col gap-1.5 text-sm font-medium">
                {t('common.name')}
                <input
                    name="name"
                    required
                    maxLength={80}
                    value={form.data.name}
                    onChange={(event) => form.setData('name', event.target.value)}
                    className={fieldClass}
                />
                <Problem text={errors.name} />
            </label>

            <label className="flex flex-col gap-1.5 text-sm font-medium">
                {t('routines.destination')}
                <select
                    name="channel_id"
                    value={form.data.channel_id}
                    onChange={(event) => chooseDestination(Number(event.target.value))}
                    className={fieldClass}
                >
                    {destinations.map((candidate) => (
                        <option key={candidate.id} value={candidate.id}>
                            {candidate.label}
                        </option>
                    ))}
                </select>
                <Problem text={errors.channel_id} />
            </label>

            <label className="flex flex-col gap-1.5 text-sm font-medium">
                Agent
                <select
                    name="agent_id"
                    value={form.data.agent_id}
                    onChange={(event) => form.setData('agent_id', Number(event.target.value))}
                    className={fieldClass}
                >
                    {options.map((agent) => (
                        <option key={agent.id} value={agent.id}>
                            @{agent.name}
                            {agent.paused ? ` (${t('shell.paused')})` : ''}
                        </option>
                    ))}
                </select>
                <Problem text={errors.agent_id} />
            </label>

            {target?.autonomy === 'supervised' && (
                <p
                    role="note"
                    className="rounded-lg border border-(--warn-border) bg-(--warn-bg) p-3 text-sm text-(--warn-fg)"
                >
                    {t('routines.supervised', { name: target.name })}
                </p>
            )}
            {target?.budget && (
                <BudgetBar budget={target.budget} label={t('routines.budget_of', { name: target.name })} />
            )}

            <fieldset className="flex flex-col gap-2">
                <legend className="pb-1 text-sm font-medium">{t('routines.schedule')}</legend>
                <div className="flex flex-wrap gap-1.5">
                    {PRESETS.map((item) => (
                        <button
                            key={item.value}
                            type="button"
                            aria-pressed={preset === item.value}
                            onClick={() => schedule({ preset: item.value })}
                            className="min-h-11 rounded-lg border border-line px-3 text-sm hover:bg-canvas aria-pressed:border-accent aria-pressed:font-semibold aria-pressed:text-accent focus-visible:ring-2 focus-visible:ring-accent/40 focus-visible:outline-none"
                        >
                            {t(item.label)}
                        </button>
                    ))}
                </div>
                {preset === 'advanced' ? (
                    <label className="flex flex-col gap-1.5 text-sm">
                        {t('routines.cron')}
                        <input
                            name="cron"
                            value={advanced}
                            onChange={(event) => schedule({ advanced: event.target.value })}
                            placeholder="*/20 * * * *"
                            spellCheck={false}
                            className={`${fieldClass} font-mono`}
                        />
                        <span className="text-muted">{t('routines.cron_fields')}</span>
                    </label>
                ) : (
                    preset !== 'hourly' && (
                        <label className="flex flex-col gap-1.5 text-sm">
                            {t('routines.time')}
                            <input
                                type="time"
                                name="time"
                                required
                                value={time}
                                onChange={(event) => schedule({ time: event.target.value })}
                                className={fieldClass}
                            />
                        </label>
                    )
                )}
                <div aria-live="polite" className="text-sm">
                    {cronError ? (
                        <p role="alert" className="text-danger">
                            {cronError}
                        </p>
                    ) : (
                        preview &&
                        preview.upcoming.length > 0 && (
                            <p className="text-muted">
                                <span className="font-medium text-ink">{preview.schedule}.</span>{' '}
                                {t('routines.upcoming')}{' '}
                                {preview.upcoming.map((moment) => whenIn(moment, timezone, locale)).join(', ')}
                            </p>
                        )
                    )}
                </div>
            </fieldset>

            <label className="flex flex-col gap-1.5 text-sm font-medium">
                {t('routines.instruction')}
                <textarea
                    name="instruction"
                    required
                    rows={7}
                    value={form.data.instruction}
                    onChange={(event) => form.setData('instruction', event.target.value)}
                    className={`${fieldClass} py-2 font-mono text-sm`}
                />
                <span className="flex flex-wrap justify-between gap-x-3 font-normal text-muted">
                    <span>{t('routines.instruction_hint')}</span>
                    <span className={bytes > MAX_BYTES ? 'text-danger' : undefined}>
                        {t('routines.bytes', { bytes: number(bytes), max: number(MAX_BYTES) })}
                    </span>
                </span>
                <Problem text={errors.instruction} />
            </label>

            <Problem text={errors.routine} />
            <div className="sticky -bottom-5 -mx-5 -mb-5 flex items-center justify-end gap-2 border-t border-line bg-panel px-5 py-3">
                {missing && (
                    <span id="routine-missing" className="mr-auto text-sm text-muted">
                        {missing}
                    </span>
                )}
                <button
                    type="button"
                    onClick={onCancel}
                    className="min-h-11 rounded-lg px-4 text-sm text-muted hover:text-ink"
                >
                    {t('common.cancel')}
                </button>
                <button
                    type="submit"
                    disabled={form.processing || missing !== null}
                    aria-describedby={missing ? 'routine-missing' : undefined}
                    className="min-h-11 rounded-lg bg-accent px-4 font-medium text-on-accent press disabled:opacity-60"
                >
                    {routine ? t('common.save') : t('common.create')}
                </button>
            </div>
        </form>
    );
}

/** The words, the next 3 hours and the refusal of a cron, from the server, 400 ms after the last keystroke. */
function useSchedulePreview(workspaceId: number, cron: string): SchedulePreview | null {
    const http = useHttp<object, SchedulePreview>();
    const [preview, setPreview] = useState<SchedulePreview | null>(null);
    const latest = useRef(0);

    useEffect(() => {
        const ticket = ++latest.current;
        if (cron.trim() === '') {
            setPreview(null);
            return;
        }
        const timer = setTimeout(() => {
            http.transform(() => ({ cron }));
            void http.get(`/workspaces/${workspaceId}/routines/schedule`).then(
                (answer) => ticket === latest.current && setPreview(answer),
                () => undefined,
            );
        }, 400);

        return () => clearTimeout(timer);
        // `http` changes on every render; the cron is what asks again.
    }, [workspaceId, cron]);

    return preview;
}
