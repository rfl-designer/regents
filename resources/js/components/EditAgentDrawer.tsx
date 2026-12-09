import { useForm } from '@inertiajs/react';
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
import BudgetForm from '@/components/BudgetForm';
import { type Cli, MODEL_EXAMPLE } from '@/lib/clis';
import { sameKit } from '@/lib/kit';
import type { AutonomyLevel, Kit } from '@/types/agents';
import type { BudgetUsage } from '@/types/budgets';
import type { Inventory } from '@/types/devices';

type EditableAgent = {
    id: number;
    name: string;
    cli: Cli;
    model: string | null;
    kit: Kit;
    root: string;
    autonomy: AutonomyLevel;
    autonomy_cap: AutonomyLevel;
};

type Fields = {
    name: string;
    cli: Cli;
    model: string;
    kit: Kit;
    folder: string;
    subfolder: string;
    autonomy: AutonomyLevel;
};

/** The folder of the `DeviceGrant` that holds `root` (the deepest one) and what is left of the path below it. */
function splitRoot(root: string, folders: string[]): { folder: string; subfolder: string } {
    const holders = folders.filter((folder) => root === folder || root.startsWith(`${folder.replace(/\/+$/, '')}/`));
    const folder = holders.sort((a, b) => b.length - a.length)[0] ?? folders[0] ?? '';

    return {
        folder,
        subfolder: root.slice(folder.replace(/\/+$/, '').length).replace(/^\/+/, ''),
    };
}

/** The "Editar" button and its drawer: on the right, and a bottom sheet up to 430 px. */
export default function EditAgentDrawer({
    workspaceId,
    agent,
    budget,
    folders,
    inventory,
    usedKits,
    className,
}: {
    workspaceId: number;
    agent: EditableAgent;
    budget: BudgetUsage | null;
    folders: string[];
    inventory: Inventory | null;
    usedKits: Kit[];
    className: string;
}) {
    const dialog = useRef<HTMLDialogElement>(null);
    const [opened, setOpened] = useState(0);

    const open = () => {
        setOpened((count) => count + 1);
        dialog.current?.showModal();
    };

    return (
        <>
            <button type="button" onClick={open} className={className}>
                Editar
            </button>
            <dialog ref={dialog} aria-labelledby="edit-agent-title" className={drawerClass}>
                <div className="flex items-center justify-between gap-2 pb-4">
                    <h2 id="edit-agent-title" className="font-display text-lg font-semibold">
                        Editar @{agent.name}
                    </h2>
                    <button
                        type="button"
                        onClick={() => dialog.current?.close()}
                        className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink"
                    >
                        Fechar
                    </button>
                </div>
                {opened > 0 && (
                    <>
                        <EditForm
                            key={opened}
                            workspaceId={workspaceId}
                            agent={agent}
                            folders={folders}
                            inventory={inventory}
                            usedKits={usedKits}
                            onDone={() => dialog.current?.close()}
                        />
                        <div className="mt-6 border-t border-line pt-5">
                            <BudgetForm
                                url={`/workspaces/${workspaceId}/agents/${agent.id}/budget`}
                                budget={budget}
                                title="Budget do Agent"
                                onDone={() => dialog.current?.close()}
                            />
                        </div>
                    </>
                )}
            </dialog>
        </>
    );
}

function EditForm({
    workspaceId,
    agent,
    folders,
    inventory,
    usedKits,
    onDone,
}: {
    workspaceId: number;
    agent: EditableAgent;
    folders: string[];
    inventory: Inventory | null;
    usedKits: Kit[];
    onDone: () => void;
}) {
    const form = useForm<Fields>({
        name: agent.name,
        cli: agent.cli,
        model: agent.model ?? '',
        kit: agent.kit,
        autonomy: agent.autonomy,
        ...splitRoot(agent.root, folders),
    });
    const root = joinRoot(form.data.folder, form.data.subfolder);
    const kitTaken = usedKits.some((used) => sameKit(used, form.data.kit));
    const preview = normalizeName(form.data.name);
    const errors: Partial<Record<string, string>> = form.errors;

    const submit = (event: { preventDefault: () => void }) => {
        event.preventDefault();
        form.transform(({ folder, subfolder, ...rest }) => ({
            ...rest,
            root: joinRoot(folder, subfolder),
        }));
        form.put(`/workspaces/${workspaceId}/agents/${agent.id}`, {
            onSuccess: onDone,
        });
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

            <RootPicker
                folders={folders}
                folder={form.data.folder}
                subfolder={form.data.subfolder}
                onFolder={(folder) => form.setData('folder', folder)}
                onSubfolder={(subfolder) => form.setData('subfolder', subfolder)}
                error={errors.root}
            />

            <CliPicker
                value={form.data.cli}
                kept={agent.cli}
                inventory={inventory}
                onChange={(cli) =>
                    form.setData({ ...form.data, cli, model: cli === agent.cli ? (agent.model ?? '') : '' })
                }
                error={errors.cli}
            />
            {(root !== agent.root || form.data.cli !== agent.cli) && (
                <p
                    role="status"
                    className="rounded-lg border border-(--warn-border) bg-(--warn-bg) p-3 text-sm text-(--warn-fg)"
                >
                    {form.data.cli !== agent.cli ? (
                        <>
                            Cada conversa recomeça no <code className="font-mono">{form.data.cli}</code>
                            {root !== agent.root && ', na pasta nova'}.
                        </>
                    ) : (
                        'Cada conversa recomeça na pasta nova.'
                    )}{' '}
                    A próxima resposta recebe o histórico da conversa como contexto.
                    {form.data.cli !== agent.cli && agent.model && (
                        <>
                            {' '}
                            O modelo <code className="font-mono">{agent.model}</code> sai: vazio usa o padrão do{' '}
                            <code className="font-mono">{form.data.cli}</code>.
                        </>
                    )}
                </p>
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

            <AutonomyPicker
                value={form.data.autonomy}
                cap={agent.autonomy_cap}
                cli={form.data.cli}
                onChange={(autonomy) => form.setData('autonomy', autonomy)}
                error={errors.autonomy}
            />

            <KitPicker
                kit={form.data.kit}
                used={usedKits}
                onChange={(kit) => form.setData('kit', kit)}
                error={kitTaken ? KIT_TAKEN : errors.kit}
            />

            <Problem text={errors.form} />
            <div className="flex justify-end gap-2">
                <button
                    type="button"
                    onClick={onDone}
                    className="min-h-11 rounded-lg px-4 text-sm text-muted hover:text-ink"
                >
                    Cancelar
                </button>
                <button
                    type="submit"
                    disabled={form.processing || kitTaken || preview === ''}
                    className="min-h-11 rounded-lg bg-accent px-4 font-medium text-on-accent disabled:opacity-60"
                >
                    Salvar
                </button>
            </div>
        </form>
    );
}
