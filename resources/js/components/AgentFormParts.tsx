import CliChip from '@/components/CliChip';
import AgentAvatar from '@/components/AgentAvatar';
import { APPROVAL_NOTE, type Cli, CLIS, cliProblem, INSTALL_HINT, LOGIN_HINT } from '@/lib/clis';
import { type Key, useI18n } from '@/lib/i18n';
import { COLORS, EYES, randomFreeKit, SHAPES } from '@/lib/kit';
import type { AutonomyLevel, Kit } from '@/types/agents';
import type { Inventory } from '@/types/devices';

/** The drawer on the right, and a bottom sheet up to 430 px. `w-full max-w-full` beats the default `max-width` of `<dialog>`. */
export const drawerClass =
    'drawer m-0 mt-auto max-h-[92dvh] w-full max-w-full overflow-y-auto rounded-t-2xl border border-line bg-panel p-5 text-ink shadow-lg backdrop:bg-black/40 min-[431px]:mt-0 min-[431px]:mr-0 min-[431px]:ml-auto min-[431px]:h-dvh min-[431px]:max-h-dvh min-[431px]:w-[min(28rem,100vw)] min-[431px]:rounded-none min-[431px]:border-y-0 min-[431px]:border-r-0';

/** After a refusal, brings the first message to the screen and puts the keyboard on its field: the button that was pressed can be far away. */
export function showFirstProblem() {
    // Late on purpose: Inertia resets the scroll and React draws the messages after it calls onError.
    setTimeout(() => {
        const problem = document.querySelector('dialog[open] form [role="alert"]');
        problem?.scrollIntoView({ block: 'center' });
        problem
            ?.closest('label')
            ?.querySelector<HTMLElement>('input, textarea, select')
            ?.focus({ preventScroll: true });
    }, 150);
}

export const fieldClass =
    'min-h-11 w-full rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

export const AUTONOMY_LEVELS: {
    value: AutonomyLevel;
    label: Key;
    hint: Key;
}[] = [
    { value: 'supervised', label: 'autonomy.supervised', hint: 'autonomy.supervised_hint' },
    { value: 'edits_allowed', label: 'autonomy.edits_allowed', hint: 'autonomy.edits_allowed_hint' },
    { value: 'autonomous', label: 'autonomy.autonomous', hint: 'autonomy.autonomous_hint' },
];

export const AUTONOMY_LABEL: Record<AutonomyLevel, Key> = {
    supervised: 'autonomy.supervised',
    edits_allowed: 'autonomy.edits_allowed',
    autonomous: 'autonomy.autonomous',
};

/** The `@name` that the server stores: trimmed, lowercase, without accents, spaces as `-`. */
export function normalizeName(raw: string): string {
    return raw.trim().toLowerCase().normalize('NFD').replace(/\p{M}/gu, '').split(/\s+/).filter(Boolean).join('-');
}

export function Problem({ text }: { text: string | undefined }) {
    return (
        text && (
            <p role="alert" className="text-sm font-normal text-danger">
                {text}
            </p>
        )
    );
}

export function KitPicker({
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
    const { t } = useI18n();
    const axes = [
        { axis: 'shape', label: t('agent_form.shape'), options: SHAPES },
        { axis: 'color', label: t('agent_form.color'), options: COLORS },
        { axis: 'eyes', label: t('agent_form.eyes'), options: EYES },
    ] as const;

    return (
        <fieldset className="flex flex-col gap-3">
            <legend className="pb-1 text-sm font-medium">{t('agent_form.kit')}</legend>
            <div className="flex items-center gap-4">
                <AgentAvatar kit={kit} size={64} ring="idle" agentId={0} />
                <button
                    type="button"
                    onClick={() => onChange(randomFreeKit(used))}
                    className="min-h-11 rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas"
                >
                    {t('agent_form.shuffle')}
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
                                    aria-label={`${label}: ${t(option.label)}`}
                                    title={t(option.label)}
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

/** The root the server receives: a folder of the `DeviceGrant` plus an optional subfolder. */
export function joinRoot(folder: string, subfolder: string): string {
    const sub = subfolder.trim().replace(/^\/+|\/+$/g, '');

    return sub === '' ? folder : `${folder.replace(/\/+$/, '')}/${sub}`;
}

/** The folder of the `DeviceGrant` that holds `root` (the deepest one) and what is left of the path below it. */
export function splitRoot(root: string, folders: string[]): { folder: string; subfolder: string } {
    const holders = folders.filter((folder) => root === folder || root.startsWith(`${folder.replace(/\/+$/, '')}/`));
    const folder = holders.sort((a, b) => b.length - a.length)[0] ?? folders[0] ?? '';

    return {
        folder,
        subfolder: root.slice(folder.replace(/\/+$/, '').length).replace(/^\/+/, ''),
    };
}

/** The end of a long folder: it tells two folders apart, and the start does not fit a phone. */
export function folderLabel(folder: string): string {
    const parts = folder.split('/').filter(Boolean);
    return parts.length > 3 ? `…/${parts.slice(-2).join('/')}` : folder;
}

export function RootPicker({
    legend,
    folders,
    folder,
    subfolder,
    onFolder,
    onSubfolder,
    error,
}: {
    legend?: string;
    folders: string[];
    folder: string;
    subfolder: string;
    onFolder: (folder: string) => void;
    onSubfolder: (subfolder: string) => void;
    error: string | undefined;
}) {
    const { t } = useI18n();

    return (
        <fieldset className="flex flex-col gap-2">
            <legend className="pb-1 text-sm font-medium">{legend ?? t('agent_form.root')}</legend>
            <select
                aria-label={t('agent_form.grant_folder')}
                value={folder}
                title={folder}
                onChange={(event) => onFolder(event.target.value)}
                className={`${fieldClass} font-mono`}
            >
                {folder === '' && (
                    <option value="" disabled>
                        {t('agent_form.pick_folder')}
                    </option>
                )}
                {folders.map((option) => (
                    <option key={option} value={option}>
                        {folderLabel(option)}
                    </option>
                ))}
            </select>
            <label className="flex flex-col gap-1 text-sm text-muted">
                {t('agent_form.subfolder')}
                <input
                    placeholder={t('agent_form.subfolder_placeholder')}
                    value={subfolder}
                    onChange={(event) => onSubfolder(event.target.value)}
                    className={`${fieldClass} font-mono text-ink`}
                />
            </label>
            {/* The root with its subfolder, which the select alone does not show. */}
            {subfolder.trim() !== '' && (
                <p className="font-mono text-xs break-all text-muted">{joinRoot(folder, subfolder)}</p>
            )}
            <Problem text={error} />
        </fieldset>
    );
}

/** The levels above `cap` stay `disabled`. A saved level above the cap shows as checked, with a note. */
export function AutonomyPicker({
    value,
    cap,
    cli,
    onChange,
    error,
}: {
    value: AutonomyLevel;
    cap: AutonomyLevel;
    cli: Cli;
    onChange: (level: AutonomyLevel) => void;
    error: string | undefined;
}) {
    const { t } = useI18n();
    const rank = (level: AutonomyLevel) => AUTONOMY_LEVELS.findIndex((option) => option.value === level);

    return (
        <fieldset className="flex flex-col gap-2">
            <legend className="pb-1 text-sm font-medium">{t('autonomy.title')}</legend>
            {AUTONOMY_LEVELS.map((option) => {
                const above = rank(option.value) > rank(cap);

                return (
                    <label
                        key={option.value}
                        className={`flex min-h-11 items-start gap-3 rounded-lg border border-line p-3 text-sm ${above ? 'opacity-60' : ''}`}
                    >
                        <input
                            type="radio"
                            name="autonomy"
                            checked={option.value === value}
                            disabled={above && option.value !== value}
                            onChange={() => onChange(option.value)}
                            className="mt-1 size-4 shrink-0 accent-accent"
                        />
                        <span className="flex min-w-0 flex-col">
                            <span className="font-medium">{t(option.label)}</span>
                            <span className="text-muted">{t(option.hint)}</span>
                            {above && option.value === value && (
                                <span className="text-danger">{t('autonomy.above')}</span>
                            )}
                            {above && option.value !== value && (
                                <span className="text-muted">
                                    {t('autonomy.ceiling', { level: t(AUTONOMY_LABEL[cap]) })}
                                </span>
                            )}
                        </span>
                    </label>
                );
            })}
            {value === 'supervised' && <p className="text-sm text-muted">{t(APPROVAL_NOTE[cli])}</p>}
            <Problem text={error} />
        </fieldset>
    );
}

/** How to make the CLI ready on the `Device`. */
export function CliHint({ cli, problem }: { cli: Cli; problem: 'missing' | 'logged_out' }) {
    const { t } = useI18n();
    if (problem === 'missing') {
        return (
            <>
                {t('agent_form.cli_missing', { cli })} {t('agent_form.run_login')}{' '}
                <code className="font-mono break-all">{INSTALL_HINT[cli]}</code> {t('cli.login_on')}
            </>
        );
    }

    return (
        <>
            {t('agent_form.run_login')} <code className="font-mono">{LOGIN_HINT[cli].command}</code>{' '}
            {t(LOGIN_HINT[cli].tail)}
        </>
    );
}

/** The 3 CLIs side by side. A CLI that is not ready on the `Device` stays off, except the one the `Agent` already has. */
export function CliPicker({
    value,
    kept,
    inventory,
    onChange,
    error,
}: {
    value: Cli;
    kept?: Cli;
    inventory: Inventory | null;
    onChange: (cli: Cli) => void;
    error: string | undefined;
}) {
    const { t } = useI18n();
    const loggedOut = CLIS.filter((cli) => cliProblem(inventory, cli) === 'logged_out');

    return (
        <fieldset className="flex flex-col gap-2">
            <legend className="pb-1 text-sm font-medium">CLI</legend>
            <div className="grid grid-cols-3 gap-2">
                {CLIS.map((cli) => {
                    const problem = cliProblem(inventory, cli);
                    const off = problem !== null && cli !== kept && cli !== value;
                    const version = inventory?.[cli].version;

                    return (
                        <label
                            key={cli}
                            className={`flex min-h-11 cursor-pointer flex-col gap-0.5 rounded-lg border p-2.5 text-sm has-checked:border-accent has-checked:bg-accent/10 has-focus-visible:ring-2 has-focus-visible:ring-accent/30 ${off ? 'cursor-not-allowed border-line opacity-60' : 'border-line'}`}
                        >
                            <input
                                type="radio"
                                name="cli"
                                value={cli}
                                checked={cli === value}
                                disabled={off}
                                onChange={() => onChange(cli)}
                                className="sr-only"
                            />
                            <span>
                                <CliChip cli={cli} />
                            </span>
                            <span
                                className={`truncate text-xs ${problem && cli === value ? 'text-danger' : 'text-muted'}`}
                            >
                                {problem === 'missing' && t('agent_form.not_installed')}
                                {problem === 'logged_out' && t('agent_form.logged_out')}
                                {problem === null &&
                                    (version ? `v${version.replace(/^v/, '')}` : t('agent_form.ready'))}
                            </span>
                        </label>
                    );
                })}
            </div>
            {CLIS.filter((cli) => cliProblem(inventory, cli) === 'missing').map((cli) => (
                <p key={cli} className={`text-sm ${cli === value ? 'text-danger' : 'text-muted'}`}>
                    <CliHint cli={cli} problem="missing" />
                </p>
            ))}
            {loggedOut.map((cli) => (
                <p key={cli} className={`text-sm ${cli === value ? 'text-danger' : 'text-muted'}`}>
                    <CliHint cli={cli} problem="logged_out" />
                </p>
            ))}
            <Problem text={error} />
        </fieldset>
    );
}
