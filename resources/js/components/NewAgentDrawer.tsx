import { useForm, useHttp } from '@inertiajs/react';
import { useRef, useState } from 'react';

import {
    AutonomyPicker,
    CliPicker,
    drawerClass,
    fieldClass,
    joinRoot,
    KIT_TAKEN,
    KitPicker,
    normalizeName,
    Problem,
    RootPicker,
} from '@/components/AgentFormParts';
import { type Cli, CLIS, cliProblem, MODEL_EXAMPLE } from '@/lib/clis';
import { sameKit } from '@/lib/kit';
import type { AutonomyLevel, Kit } from '@/types/agents';
import type { DeviceState, Inventory } from '@/types/devices';

type FormGrant = {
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
    default_channel: { id: number; name: string } | null;
    grants: FormGrant[];
};

type Fields = {
    name: string;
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
function readyCli(inventory: Inventory | null, fallback: Cli): Cli {
    return CLIS.find((cli) => cliProblem(inventory, cli) === null) ?? fallback;
}

function usable(grant: FormGrant): boolean {
    return grant.device.state === 'online' && CLIS.some((cli) => cliProblem(grant.inventory, cli) === null);
}

/** The "Novo Agent" button and its drawer: on the right, and a bottom sheet up to 430 px. */
export default function NewAgentDrawer({ workspaceId, className }: { workspaceId: number; className: string }) {
    const dialog = useRef<HTMLDialogElement>(null);
    const [data, setData] = useState<FormData | null>(null);
    const [loadFailed, setLoadFailed] = useState(false);
    const http = useHttp<object, FormData>();

    const open = () => {
        dialog.current?.showModal();
        setLoadFailed(false);
        setData(null);
        void http.get(`/workspaces/${workspaceId}/agents/create`).then(setData, () => setLoadFailed(true));
    };

    return (
        <>
            <button type="button" onClick={open} className={className}>
                Novo Agent
            </button>
            <dialog ref={dialog} aria-labelledby="new-agent-title" className={drawerClass}>
                <div className="flex items-center justify-between gap-2 pb-4">
                    <h2 id="new-agent-title" className="font-display text-lg font-semibold">
                        Novo Agent
                    </h2>
                    <button
                        type="button"
                        onClick={() => dialog.current?.close()}
                        className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink"
                    >
                        Fechar
                    </button>
                </div>
                {loadFailed && (
                    <p role="alert" className="text-sm text-danger">
                        Não foi possível abrir o formulário. Feche e tente de novo.
                    </p>
                )}
                {data === null && !loadFailed && <p className="text-sm text-muted">Carregando…</p>}
                {data !== null && (
                    <AgentForm
                        key={data.form_id}
                        workspaceId={workspaceId}
                        data={data}
                        onCancel={() => dialog.current?.close()}
                    />
                )}
            </dialog>
        </>
    );
}

function AgentForm({ workspaceId, data, onCancel }: { workspaceId: number; data: FormData; onCancel: () => void }) {
    const [grants, setGrants] = useState(data.grants);
    const first = grants.find(usable) ?? grants[0];
    const form = useForm<Fields>({
        name: '',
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
        }));
        form.post(`/workspaces/${workspaceId}/agents`, { onSuccess: onCancel });
    };

    return (
        <form onSubmit={submit} className="flex flex-col gap-5">
            <label className="flex flex-col gap-1.5 text-sm font-medium">
                Nome
                <input
                    name="name"
                    required
                    maxLength={80}
                    value={form.data.name}
                    onChange={(event) => form.setData('name', event.target.value)}
                    className={fieldClass}
                />
                <span className="font-mono text-muted" aria-live="polite">
                    @{preview || 'nome'}
                </span>
                <Problem text={errors.name} />
            </label>

            <fieldset className="flex flex-col gap-2">
                <legend className="pb-1 text-sm font-medium">DeviceGrant</legend>
                {grants.length === 0 && (
                    <p className="text-sm text-muted">
                        Nenhum DeviceGrant ativo neste Workspace. Crie um em Meus Devices.
                    </p>
                )}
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
                                checked={candidate.id === form.data.device_grant_id}
                                disabled={offline}
                                onChange={() => choose(candidate)}
                                className="mt-1 size-4 accent-accent"
                            />
                            <span className="flex min-w-0 flex-col">
                                <span className="font-medium">
                                    {candidate.device.name} · {candidate.owner_name}
                                    <span className="ml-2 text-muted">{offline ? 'Offline' : 'Online'}</span>
                                </span>
                                <span className="break-all font-mono text-muted">{candidate.folders.join(', ')}</span>
                                {offline && (
                                    <span className="text-muted">
                                        inicie o daemon na máquina com{' '}
                                        <code className="font-mono">regents-device run</code>
                                    </span>
                                )}
                            </span>
                        </label>
                    );
                })}
            </fieldset>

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
                Modelo (opcional)
                <input
                    name="model"
                    maxLength={100}
                    value={form.data.model}
                    onChange={(event) => form.setData('model', event.target.value)}
                    placeholder={`ex.: ${MODEL_EXAMPLE[form.data.cli]}`}
                    className={`${fieldClass} font-mono`}
                />
                <span className="font-normal text-muted">vazio usa o modelo padrão do {form.data.cli}</span>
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

            <KitPicker
                kit={form.data.kit}
                used={data.used_kits}
                onChange={(kit) => form.setData('kit', kit)}
                error={kitTaken ? KIT_TAKEN : errors.kit}
            />

            {data.default_channel && (
                <label className="flex min-h-11 items-center gap-3 text-sm">
                    <input
                        type="checkbox"
                        checked={form.data.invite_default}
                        onChange={(event) => form.setData('invite_default', event.target.checked)}
                        className="size-4 accent-accent"
                    />
                    Convidar para #{data.default_channel.name}
                </label>
            )}

            <Problem text={errors.form} />
            <div className="flex justify-end gap-2">
                <button
                    type="button"
                    onClick={onCancel}
                    className="min-h-11 rounded-lg px-4 text-sm text-muted hover:text-ink"
                >
                    Cancelar
                </button>
                <button
                    type="submit"
                    disabled={form.processing || blocked || kitTaken || preview === ''}
                    className="min-h-11 rounded-lg bg-accent px-4 font-medium text-on-accent disabled:opacity-60"
                >
                    Criar
                </button>
            </div>
        </form>
    );
}

/** Asks the `Device` for its inventory again while a CLI is not ready. */
function CliCheck({
    workspaceId,
    grant,
    onChecked,
}: {
    workspaceId: number;
    grant: FormGrant;
    onChecked: (inventory: Inventory | null) => void;
}) {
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
            {!answered && <p className="text-muted">O Device não respondeu. Mostrando a última verificação.</p>}
            {someOff && (
                <button
                    type="button"
                    onClick={check}
                    disabled={http.processing}
                    className="min-h-11 self-start rounded-lg border border-line px-4 font-medium hover:bg-canvas disabled:opacity-60"
                >
                    {http.processing ? 'Verificando…' : 'Verificar de novo'}
                </button>
            )}
        </>
    );
}
