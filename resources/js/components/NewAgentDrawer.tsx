import { useForm, useHttp } from '@inertiajs/react';
import { useRef, useState } from 'react';

import AgentAvatar from '@/components/AgentAvatar';
import { COLORS, EYES, randomFreeKit, sameKit, SHAPES } from '@/lib/kit';
import type { Kit } from '@/types/agents';
import type { DeviceState, Inventory } from '@/types/devices';

type FormGrant = {
    id: number;
    owner_name: string;
    folders: string[];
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
    model: string;
    kit: Kit;
    invite_default: boolean;
};

const input =
    'min-h-11 w-full rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

const KIT_TAKEN = 'Já existe um Agent com este visual.';

/** The `@name` that the server stores: trimmed, lowercase, without accents, spaces as `-`. */
function normalizeName(raw: string): string {
    return raw.trim().toLowerCase().normalize('NFD').replace(/\p{M}/gu, '').split(/\s+/).filter(Boolean).join('-');
}

function cliProblem(inventory: Inventory | null): 'missing' | 'logged_out' | null {
    if (!inventory?.claude.installed) {
        return 'missing';
    }

    return inventory.claude.logged_in ? null : 'logged_out';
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
            <dialog
                ref={dialog}
                aria-labelledby="new-agent-title"
                className="m-0 mt-auto max-h-[92dvh] w-full max-w-full overflow-y-auto rounded-t-2xl border border-line bg-panel p-5 text-ink shadow-lg backdrop:bg-black/40 min-[431px]:mt-0 min-[431px]:mr-0 min-[431px]:ml-auto min-[431px]:h-dvh min-[431px]:max-h-dvh min-[431px]:w-[min(28rem,100vw)] min-[431px]:rounded-none min-[431px]:border-y-0 min-[431px]:border-r-0"
            >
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
    const firstUsable = grants.find((grant) => grant.device.state === 'online' && cliProblem(grant.inventory) === null);
    const form = useForm<Fields>({
        name: '',
        device_grant_id: (firstUsable ?? grants[0])?.id ?? null,
        folder: (firstUsable ?? grants[0])?.folders[0] ?? '',
        subfolder: '',
        model: '',
        kit: data.suggested_kit,
        invite_default: data.default_channel !== null,
    });
    const grant = grants.find((candidate) => candidate.id === form.data.device_grant_id);
    const blocked = grant === undefined || grant.device.state !== 'online' || cliProblem(grant.inventory) !== null;
    const kitTaken = data.used_kits.some((used) => sameKit(used, form.data.kit));
    const preview = normalizeName(form.data.name);
    const errors: Partial<Record<string, string>> = form.errors;

    const choose = (next: FormGrant) => {
        form.setData((current) => ({ ...current, device_grant_id: next.id, folder: next.folders[0] ?? '' }));
    };
    const submit = (event: { preventDefault: () => void }) => {
        event.preventDefault();
        const subfolder = form.data.subfolder.trim().replace(/^\/+|\/+$/g, '');
        form.transform(({ folder, subfolder: _subfolder, ...rest }) => ({
            ...rest,
            root: subfolder === '' ? folder : `${folder.replace(/\/+$/, '')}/${subfolder}`,
        }));
        form.post(`/workspaces/${workspaceId}/agents`);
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
                    className={input}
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
                <fieldset className="flex flex-col gap-2">
                    <legend className="pb-1 text-sm font-medium">Raiz</legend>
                    <select
                        aria-label="Pasta do DeviceGrant"
                        value={form.data.folder}
                        onChange={(event) => form.setData('folder', event.target.value)}
                        className={`${input} font-mono`}
                    >
                        {grant.folders.map((folder) => (
                            <option key={folder} value={folder}>
                                {folder}
                            </option>
                        ))}
                    </select>
                    <input
                        aria-label="Subpasta (opcional)"
                        placeholder="subpasta (opcional)"
                        value={form.data.subfolder}
                        onChange={(event) => form.setData('subfolder', event.target.value)}
                        className={`${input} font-mono`}
                    />
                    <Problem text={errors.root} />
                </fieldset>
            )}

            <section className="flex flex-col gap-2 text-sm">
                <h3 className="font-medium">CLI</h3>
                <p className="flex min-h-11 items-center rounded-lg border border-line px-3 font-mono">claude</p>
                {grant && (
                    <CliCheck
                        workspaceId={workspaceId}
                        grant={grant}
                        onChecked={(inventory) =>
                            setGrants((current) =>
                                current.map((candidate) =>
                                    candidate.id === grant.id ? { ...candidate, inventory } : candidate,
                                ),
                            )
                        }
                    />
                )}
            </section>

            <label className="flex flex-col gap-1.5 text-sm font-medium">
                Modelo (opcional)
                <input
                    name="model"
                    maxLength={100}
                    value={form.data.model}
                    onChange={(event) => form.setData('model', event.target.value)}
                    className={`${input} font-mono`}
                />
                <span className="font-normal text-muted">vazio usa o padrão da CLI</span>
                <Problem text={errors.model} />
            </label>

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

function Problem({ text }: { text: string | undefined }) {
    return (
        text && (
            <p role="alert" className="text-sm font-normal text-danger">
                {text}
            </p>
        )
    );
}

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
    const problem = cliProblem(grant.inventory);
    const check = () =>
        void http.post(`/workspaces/${workspaceId}/device-grants/${grant.id}/inventory`).then((result) => {
            setAnswered(result.answered);
            onChecked(result.inventory);
        });

    return (
        <>
            {problem === 'missing' && <p className="text-danger">O claude não está instalado no Device.</p>}
            {problem === 'logged_out' && (
                <p className="text-danger">
                    Rode <code className="font-mono">claude</code> e faça login na máquina.
                </p>
            )}
            {!answered && <p className="text-muted">O Device não respondeu. Mostrando a última verificação.</p>}
            {problem !== null && (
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

function KitPicker({
    kit,
    used,
    onChange,
    error,
}: {
    kit: Kit;
    used: Kit[];
    onChange: (kit: Kit) => void;
    error: string | undefined;
}) {
    const axes = [
        { axis: 'shape', label: 'Forma', options: SHAPES },
        { axis: 'color', label: 'Cor', options: COLORS },
        { axis: 'eyes', label: 'Olhos', options: EYES },
    ] as const;

    return (
        <fieldset className="flex flex-col gap-3">
            <legend className="pb-1 text-sm font-medium">Kit Aro</legend>
            <div className="flex items-center gap-4">
                <AgentAvatar kit={kit} size={64} ring="idle" agentId={0} />
                <button
                    type="button"
                    onClick={() => onChange(randomFreeKit(used))}
                    className="min-h-11 rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas"
                >
                    Sortear
                </button>
            </div>
            {axes.map(({ axis, label, options }) => (
                <div key={axis} role="radiogroup" aria-label={label} className="flex flex-col gap-1">
                    <span className="text-sm text-muted">{label}</span>
                    <div className="flex flex-wrap gap-1.5">
                        {options.map((option) => {
                            const next = { ...kit, [axis]: option.value };

                            return (
                                <button
                                    key={option.value}
                                    type="button"
                                    role="radio"
                                    aria-checked={kit[axis] === option.value}
                                    aria-label={`${label}: ${option.label}`}
                                    title={option.label}
                                    onClick={() => onChange(next)}
                                    className="flex size-11 items-center justify-center rounded-lg border border-line hover:bg-canvas aria-checked:border-accent aria-checked:ring-2 aria-checked:ring-accent/30"
                                >
                                    <AgentAvatar kit={next} size={24} ring="idle" agentId={0} />
                                </button>
                            );
                        })}
                    </div>
                </div>
            ))}
            <Problem text={error} />
        </fieldset>
    );
}
