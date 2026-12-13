import { useForm, useHttp } from '@inertiajs/react';
import { useEffect, useId, useRef, useState } from 'react';

import {
    AutonomyPicker,
    CliPicker,
    drawerClass,
    fieldClass,
    joinRoot,
    KitPicker,
    normalizeName,
    Problem,
    RootPicker,
    showFirstProblem,
} from '@/components/AgentFormParts';
import InstructionsField from '@/components/InstructionsField';
import { type Cli, CLIS, cliProblem, MODEL_EXAMPLE } from '@/lib/clis';
import { closeOnBackdrop } from '@/lib/dialogs';
import { useI18n } from '@/lib/i18n';
import { instructionsBytes } from '@/lib/instructions';
import { sameKit } from '@/lib/kit';
import type { AutonomyLevel, Kit } from '@/types/agents';
import type { DeviceState, Inventory } from '@/types/devices';

export type FormGrant = {
    id: number;
    owner_name: string;
    folders: string[];
    autonomy_cap: AutonomyLevel;
    device: { id: number; name: string; state: DeviceState };
    inventory: Inventory | null;
};

type FormData = {
    form_id: string;
    suggested_kit: Kit;
    used_kits: Kit[];
    instructions_limit: number;
    default_channel: { id: number; name: string } | null;
    grants: FormGrant[];
};

type Fields = {
    name: string;
    description: string;
    instructions: string;
    device_grant_id: number | null;
    folder: string;
    subfolder: string;
    cli: Cli;
    model: string;
    kit: Kit;
    invite_default: boolean;
    autonomy: AutonomyLevel;
};

const ORDER: AutonomyLevel[] = ['supervised', 'edits_allowed', 'autonomous'];

/** The lower of the 2 levels. */
function lowered(level: AutonomyLevel, cap: AutonomyLevel): AutonomyLevel {
    return ORDER[Math.min(ORDER.indexOf(level), ORDER.indexOf(cap))];
}

/** The first ready CLI of the `Device`, `claude` first; `fallback` when none is ready. */
export function readyCli(inventory: Inventory | null, fallback: Cli): Cli {
    return CLIS.find((cli) => cliProblem(inventory, cli) === null) ?? fallback;
}

export function usable(grant: FormGrant): boolean {
    return grant.device.state === 'online' && CLIS.some((cli) => cliProblem(grant.inventory, cli) === null);
}

/** The "Novo Agent" button and its drawer: on the right, and a bottom sheet up to 430 px. */
export default function NewAgentDrawer({ workspaceId, className }: { workspaceId: number; className: string }) {
    const { t } = useI18n();
    const dialog = useRef<HTMLDialogElement>(null);
    const [opening, setOpening] = useState(0);
    const open = () => {
        dialog.current?.showModal();
        setOpening((times) => times + 1);
    };
    const close = () => dialog.current?.close();

    return (
        <>
            <button type="button" onClick={open} className={className}>
                {t('agent_new.title')}
            </button>
            <dialog ref={dialog} aria-labelledby="new-agent-title" {...closeOnBackdrop} className={drawerClass}>
                <div className="flex items-center justify-between gap-2 pb-4">
                    <h2 id="new-agent-title" className="font-display text-lg font-semibold">
                        {t('agent_new.title')}
                    </h2>
                    <button
                        type="button"
                        onClick={() => dialog.current?.close()}
                        className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink"
                    >
                        {t('common.close')}
                    </button>
                </div>
                {opening > 0 && (
                    <NewAgentForm key={opening} workspaceId={workspaceId} onCancel={close} onCreated={close} />
                )}
            </dialog>
        </>
    );
}

type FormProps = {
    workspaceId: number;
    /** The guide creates the first `Agent`: the answer is the general `Channel`, not the page of the `Agent`. */
    firstRun?: boolean;
    onCancel: () => void;
    onCreated: (invited: boolean) => void;
};

/** Loads what the form offers now: the free looks, and the `DeviceGrant`s with the inventory of each `Device`. */
export function NewAgentForm(props: FormProps) {
    const { workspaceId } = props;
    const { t } = useI18n();
    const [data, setData] = useState<FormData | null>(null);
    const [failed, setFailed] = useState(false);
    const { get } = useHttp<object, FormData>();
    const load = useRef(get);
    useEffect(() => {
        void load.current(`/workspaces/${workspaceId}/agents/create`).then(setData, () => setFailed(true));
    }, [workspaceId]);

    if (failed) {
        return (
            <p role="alert" className="text-sm text-danger">
                {t('agent_new.load_failed')}
            </p>
        );
    }

    return data === null ? (
        <p className="text-sm text-muted">{t('messages.loading')}</p>
    ) : (
        <AgentForm key={data.form_id} {...props} data={data} />
    );
}

export function AgentForm({
    workspaceId,
    firstRun = false,
    data,
    onCancel,
    onCreated,
}: FormProps & { data: FormData }) {
    const { t } = useI18n();
    // The drawer and the guide may both keep a form mounted.
    const instructionsId = useId();
    const [grants, setGrants] = useState(data.grants);
    const first = grants.find(usable) ?? grants[0];
    const form = useForm<Fields>({
        name: '',
        description: '',
        instructions: '',
        device_grant_id: first?.id ?? null,
        folder: first?.folders[0] ?? '',
        subfolder: '',
        cli: readyCli(first?.inventory ?? null, 'claude'),
        model: '',
        kit: data.suggested_kit,
        invite_default: data.default_channel !== null,
        autonomy: lowered('edits_allowed', first?.autonomy_cap ?? 'edits_allowed'),
    });
    const grant = grants.find((candidate) => candidate.id === form.data.device_grant_id);
    const blocked =
        grant === undefined || grant.device.state !== 'online' || cliProblem(grant.inventory, form.data.cli) !== null;
    const kitTaken = data.used_kits.some((used) => sameKit(used, form.data.kit));
    const instructionsOver = instructionsBytes(form.data.instructions) > data.instructions_limit;
    const preview = normalizeName(form.data.name);
    const errors: Partial<Record<string, string>> = form.errors;

    const choose = (next: FormGrant) => {
        form.setData((current) => ({
            ...current,
            device_grant_id: next.id,
            folder: next.folders[0] ?? '',
            cli: cliProblem(next.inventory, current.cli) === null ? current.cli : readyCli(next.inventory, current.cli),
            autonomy: lowered(current.autonomy, next.autonomy_cap),
        }));
    };
    const submit = (event: { preventDefault: () => void }) => {
        event.preventDefault();
        form.transform(({ folder, subfolder, ...rest }) => ({
            ...rest,
            root: joinRoot(folder, subfolder),
            first_run: firstRun,
        }));
        form.post(`/workspaces/${workspaceId}/agents`, {
            onSuccess: () => onCreated(form.data.invite_default),
            onError: showFirstProblem,
        });
    };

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
                <span className="font-mono text-muted" aria-live="polite">
                    @{preview || t('agent_form.name_fallback')}
                </span>
                <Problem text={errors.name} />
            </label>

            <label className="flex flex-col gap-1.5 text-sm font-medium">
                {t('agent_form.description')}
                <input
                    name="description"
                    value={form.data.description}
                    onChange={(event) => form.setData('description', event.target.value)}
                    className={fieldClass}
                />
                <span className="font-normal text-muted">{t('agent_form.description_hint')}</span>
                <Problem text={errors.description} />
            </label>

            <GrantPicker
                grants={grants}
                value={form.data.device_grant_id}
                onChoose={choose}
                error={errors.device_grant_id}
            />

            {grant && (
                <RootPicker
                    folders={grant.folders}
                    folder={form.data.folder}
                    subfolder={form.data.subfolder}
                    onFolder={(folder) => form.setData('folder', folder)}
                    onSubfolder={(subfolder) => form.setData('subfolder', subfolder)}
                    error={errors.root}
                />
            )}

            {grant && (
                <section className="flex flex-col gap-2 text-sm">
                    <CliPicker
                        value={form.data.cli}
                        inventory={grant.inventory}
                        onChange={(cli) => form.setData('cli', cli)}
                        error={errors.cli}
                    />
                    <CliCheck
                        workspaceId={workspaceId}
                        grant={grant}
                        onChecked={(inventory) => {
                            setGrants((current) =>
                                current.map((candidate) =>
                                    candidate.id === grant.id ? { ...candidate, inventory } : candidate,
                                ),
                            );
                            if (cliProblem(inventory, form.data.cli) !== null) {
                                form.setData('cli', readyCli(inventory, form.data.cli));
                            }
                        }}
                    />
                </section>
            )}

            <label className="flex flex-col gap-1.5 text-sm font-medium">
                {t('agent_form.model')}
                <input
                    name="model"
                    maxLength={100}
                    value={form.data.model}
                    onChange={(event) => form.setData('model', event.target.value)}
                    placeholder={t('agent_form.model_example', { model: MODEL_EXAMPLE[form.data.cli] })}
                    className={`${fieldClass} font-mono`}
                />
                <span className="font-normal text-muted">{t('agent_form.model_default', { cli: form.data.cli })}</span>
                <Problem text={errors.model} />
            </label>

            {grant && (
                <AutonomyPicker
                    value={form.data.autonomy}
                    cap={grant.autonomy_cap}
                    cli={form.data.cli}
                    onChange={(autonomy) => form.setData('autonomy', autonomy)}
                    error={errors.autonomy}
                />
            )}

            <InstructionsField
                id={instructionsId}
                label={t('agent_form.instructions')}
                value={form.data.instructions}
                limit={data.instructions_limit}
                error={errors.instructions}
                onChange={(instructions) => form.setData('instructions', instructions)}
            />

            <KitPicker
                kit={form.data.kit}
                used={data.used_kits}
                onChange={(kit) => form.setData('kit', kit)}
                error={kitTaken ? t('agent_form.kit_taken') : errors.kit}
            />

            {data.default_channel && (
                <label className="flex min-h-11 items-center gap-3 text-sm">
                    <input
                        type="checkbox"
                        checked={form.data.invite_default}
                        onChange={(event) => form.setData('invite_default', event.target.checked)}
                        className="size-4 accent-accent"
                    />
                    {t('agent_new.invite', { name: data.default_channel.name })}
                </label>
            )}

            <Problem text={errors.form} />
            <div className="flex justify-end gap-2">
                <button
                    type="button"
                    onClick={onCancel}
                    className="min-h-11 rounded-lg px-4 text-sm text-muted hover:text-ink"
                >
                    {t('common.cancel')}
                </button>
                <button
                    type="submit"
                    disabled={form.processing || blocked || kitTaken || instructionsOver || preview === ''}
                    className="min-h-11 rounded-lg bg-accent px-4 font-medium text-on-accent press disabled:opacity-60"
                >
                    {t('common.create')}
                </button>
            </div>
        </form>
    );
}

/** Asks the `Device` for its inventory again while a CLI is not ready. */
export function CliCheck({
    workspaceId,
    grant,
    onChecked,
}: {
    workspaceId: number;
    grant: FormGrant;
    onChecked: (inventory: Inventory | null) => void;
}) {
    const { t } = useI18n();
    const http = useHttp<object, { inventory: Inventory | null; answered: boolean }>();
    const [answered, setAnswered] = useState(true);
    const someOff = CLIS.some((cli) => cliProblem(grant.inventory, cli) !== null);
    const check = () =>
        void http.post(`/workspaces/${workspaceId}/device-grants/${grant.id}/inventory`).then((result) => {
            setAnswered(result.answered);
            onChecked(result.inventory);
        });

    return (
        <>
            {!answered && <p className="text-muted">{t('agent_new.unanswered')}</p>}
            {someOff && (
                <button
                    type="button"
                    onClick={check}
                    disabled={http.processing}
                    className="min-h-11 self-start rounded-lg border border-line px-4 font-medium hover:bg-canvas disabled:opacity-60"
                >
                    {http.processing ? t('agent_new.checking') : t('agent_new.check_again')}
                </button>
            )}
        </>
    );
}

/** The active `DeviceGrant`s to run on, each with its `Device`, its owner and its folders. An offline one is off. */
export function GrantPicker({
    grants,
    value,
    onChoose,
    error,
}: {
    grants: FormGrant[];
    value: number | null;
    onChoose: (grant: FormGrant) => void;
    error?: string;
}) {
    const { t } = useI18n();

    return (
        <fieldset className="flex flex-col gap-2">
            <legend className="pb-1 text-sm font-medium">DeviceGrant</legend>
            {grants.length === 0 && <p className="text-sm text-muted">{t('agent_new.no_grants')}</p>}
            {grants.map((candidate) => {
                const offline = candidate.device.state !== 'online';

                return (
                    <label
                        key={candidate.id}
                        className={`flex min-h-11 items-start gap-3 rounded-lg border border-line p-3 text-sm ${offline ? 'opacity-60' : ''}`}
                    >
                        <input
                            type="radio"
                            name="device_grant_id"
                            checked={candidate.id === value}
                            disabled={offline}
                            onChange={() => onChoose(candidate)}
                            className="mt-1 size-4 accent-accent"
                        />
                        <span className="flex min-w-0 flex-col">
                            <span className="font-medium">
                                {candidate.device.name} · {candidate.owner_name}
                                <span className="ml-2 text-muted">
                                    {offline ? t('agent_new.offline') : t('agent_new.online')}
                                </span>
                            </span>
                            <span className="break-all font-mono text-muted">{candidate.folders.join(', ')}</span>
                            {offline && (
                                <span className="text-muted">
                                    {t('agent_new.start_daemon')}{' '}
                                    <code className="font-mono">regents-device service</code>
                                </span>
                            )}
                        </span>
                    </label>
                );
            })}
            <Problem text={error} />
        </fieldset>
    );
}
