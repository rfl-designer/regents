import { useForm } from '@inertiajs/react';
import { useRef, useState } from 'react';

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
import { type Cli, MODEL_EXAMPLE } from '@/lib/clis';
import { closeOnBackdrop } from '@/lib/dialogs';
import { useI18n } from '@/lib/i18n';
import { sameKit } from '@/lib/kit';
import type { AutonomyLevel, Kit } from '@/types/agents';
import type { Inventory } from '@/types/devices';

type EditableAgent = {
    id: number;
    name: string;
    description: string | null;
    cli: Cli;
    model: string | null;
    kit: Kit;
    root: string;
    autonomy: AutonomyLevel;
    autonomy_cap: AutonomyLevel;
    /** The name, the description and the kit of the `Maestro` are fixed: the form keeps sending them as they are. */
    is_maestro: boolean;
};

type Fields = {
    name: string;
    description: string;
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
    folders,
    inventory,
    usedKits,
    className,
}: {
    workspaceId: number;
    agent: EditableAgent;
    folders: string[];
    inventory: Inventory | null;
    usedKits: Kit[];
    className: string;
}) {
    const { t } = useI18n();
    const dialog = useRef<HTMLDialogElement>(null);
    const [opened, setOpened] = useState(0);

    const open = () => {
        setOpened((count) => count + 1);
        dialog.current?.showModal();
    };

    return (
        <>
            <button type="button" onClick={open} className={className}>
                {t('common.edit')}
            </button>
            <dialog ref={dialog} aria-labelledby="edit-agent-title" {...closeOnBackdrop} className={drawerClass}>
                <div className="flex items-center justify-between gap-2 pb-4">
                    <h2 id="edit-agent-title" className="font-display text-lg font-semibold">
                        {t('agent_edit.title', { name: agent.name })}
                    </h2>
                    <button
                        type="button"
                        onClick={() => dialog.current?.close()}
                        className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink"
                    >
                        {t('common.close')}
                    </button>
                </div>
                {opened > 0 && (
                    <EditForm
                        key={opened}
                        workspaceId={workspaceId}
                        agent={agent}
                        folders={folders}
                        inventory={inventory}
                        usedKits={usedKits}
                        onDone={() => dialog.current?.close()}
                    />
                )}
            </dialog>
        </>
    );
}

export function EditForm({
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
    const { t } = useI18n();
    const form = useForm<Fields>({
        name: agent.name,
        description: agent.description ?? '',
        cli: agent.cli,
        model: agent.model ?? '',
        kit: agent.kit,
        autonomy: agent.autonomy,
        ...splitRoot(agent.root, folders),
    });
    const root = joinRoot(form.data.folder, form.data.subfolder);
    const kitTaken = !agent.is_maestro && usedKits.some((used) => sameKit(used, form.data.kit));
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
            onError: showFirstProblem,
        });
    };

    return (
        <form onSubmit={submit} className="flex flex-col gap-5">
            {!agent.is_maestro && (
                <>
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
                </>
            )}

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
                            {t('agent_edit.restart_in')} <code className="font-mono">{form.data.cli}</code>
                            {root !== agent.root && t('agent_edit.new_folder_suffix')}.
                        </>
                    ) : (
                        t('agent_edit.restart_folder')
                    )}{' '}
                    {t('agent_edit.context')}
                    {form.data.cli !== agent.cli && agent.model && (
                        <>
                            {' '}
                            {t('agent_edit.model_before')} <code className="font-mono">{agent.model}</code>{' '}
                            {t('agent_edit.model_after')} <code className="font-mono">{form.data.cli}</code>.
                        </>
                    )}
                </p>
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

            <AutonomyPicker
                value={form.data.autonomy}
                cap={agent.autonomy_cap}
                cli={form.data.cli}
                onChange={(autonomy) => form.setData('autonomy', autonomy)}
                error={errors.autonomy}
            />

            {!agent.is_maestro && (
                <KitPicker
                    kit={form.data.kit}
                    used={usedKits}
                    onChange={(kit) => form.setData('kit', kit)}
                    error={kitTaken ? t('agent_form.kit_taken') : errors.kit}
                />
            )}

            <Problem text={errors.form} />
            <div className="flex justify-end gap-2">
                <button
                    type="button"
                    onClick={onDone}
                    className="min-h-11 rounded-lg px-4 text-sm text-muted hover:text-ink"
                >
                    {t('common.cancel')}
                </button>
                <button
                    type="submit"
                    disabled={form.processing || kitTaken || preview === ''}
                    className="min-h-11 rounded-lg bg-accent px-4 font-medium text-on-accent disabled:opacity-60"
                >
                    {t('common.save')}
                </button>
            </div>
        </form>
    );
}
