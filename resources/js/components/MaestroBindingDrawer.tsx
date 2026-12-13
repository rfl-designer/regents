import { Link, useForm } from '@inertiajs/react';
import { useRef, useState } from 'react';

import {
    CliPicker,
    drawerClass,
    fieldClass,
    joinRoot,
    Problem,
    RootPicker,
    showFirstProblem,
} from '@/components/AgentFormParts';
import { CliCheck, type FormGrant, GrantPicker, readyCli, usable } from '@/components/NewAgentDrawer';
import { type Cli, cliProblem, MODEL_EXAMPLE } from '@/lib/clis';
import { closeOnBackdrop } from '@/lib/dialogs';
import { useI18n } from '@/lib/i18n';

type Fields = {
    device_grant_id: number | null;
    folder: string;
    subfolder: string;
    cli: Cli;
    model: string;
};

/**
 * "Ligar a um Device" (or "Trocar o Device" when the `Maestro` has one) and its drawer: the `DeviceGrant`, the folder,
 * the CLI and the model, with the fields and the errors of the form of a new `Agent`.
 */
export default function MaestroBindingDrawer({
    workspaceId,
    agentId,
    bound,
    grants,
    className,
}: {
    workspaceId: number;
    agentId: number;
    bound: boolean;
    grants: FormGrant[];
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
                {bound ? t('maestro.rebind') : t('maestro.bind')}
            </button>
            <dialog ref={dialog} aria-labelledby="maestro-binding-title" {...closeOnBackdrop} className={drawerClass}>
                <div className="flex items-center justify-between gap-2 pb-4">
                    <h2 id="maestro-binding-title" className="font-display text-lg font-semibold">
                        {t('maestro.bind_title')}
                    </h2>
                    <button
                        type="button"
                        onClick={() => dialog.current?.close()}
                        className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink"
                    >
                        {t('common.close')}
                    </button>
                </div>
                {opened > 0 && grants.length === 0 && (
                    <div className="flex flex-col items-start gap-4 text-sm">
                        <p>{t('maestro.no_grants')}</p>
                        <Link
                            href={`/workspaces/${workspaceId}/devices`}
                            className="flex min-h-11 items-center rounded-lg bg-accent px-4 font-medium text-on-accent"
                        >
                            {t('maestro.open_devices')}
                        </Link>
                    </div>
                )}
                {opened > 0 && grants.length > 0 && (
                    <BindingForm
                        key={opened}
                        workspaceId={workspaceId}
                        agentId={agentId}
                        grants={grants}
                        onDone={() => dialog.current?.close()}
                    />
                )}
            </dialog>
        </>
    );
}

export function BindingForm({
    workspaceId,
    agentId,
    grants: initial,
    onDone,
}: {
    workspaceId: number;
    agentId: number;
    grants: FormGrant[];
    onDone: () => void;
}) {
    const { t } = useI18n();
    const [grants, setGrants] = useState(initial);
    const first = grants.find(usable) ?? grants[0];
    const form = useForm<Fields>({
        device_grant_id: first?.id ?? null,
        folder: first?.folders[0] ?? '',
        subfolder: '',
        cli: readyCli(first?.inventory ?? null, 'claude'),
        model: '',
    });
    const grant = grants.find((candidate) => candidate.id === form.data.device_grant_id);
    const blocked =
        grant === undefined || grant.device.state !== 'online' || cliProblem(grant.inventory, form.data.cli) !== null;
    const errors: Partial<Record<string, string>> = form.errors;

    const choose = (next: FormGrant) => {
        form.setData((current) => ({
            ...current,
            device_grant_id: next.id,
            folder: next.folders[0] ?? '',
            cli: cliProblem(next.inventory, current.cli) === null ? current.cli : readyCli(next.inventory, current.cli),
        }));
    };
    const submit = (event: { preventDefault: () => void }) => {
        event.preventDefault();
        form.transform(({ folder, subfolder, ...rest }) => ({ ...rest, root: joinRoot(folder, subfolder) }));
        form.put(`/workspaces/${workspaceId}/agents/${agentId}/binding`, {
            onSuccess: onDone,
            onError: showFirstProblem,
        });
    };

    return (
        <form onSubmit={submit} className="flex flex-col gap-5">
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
                    disabled={form.processing || blocked}
                    className="min-h-11 rounded-lg bg-accent px-4 font-medium text-on-accent disabled:opacity-60"
                >
                    {t('common.save')}
                </button>
            </div>
        </form>
    );
}
