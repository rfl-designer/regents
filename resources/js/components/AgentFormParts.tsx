import AgentAvatar from '@/components/AgentAvatar';
import { COLORS, EYES, randomFreeKit, SHAPES } from '@/lib/kit';
import type { Kit } from '@/types/agents';

/** The drawer on the right, and a bottom sheet up to 430 px. `w-full max-w-full` beats the default `max-width` of `<dialog>`. */
export const drawerClass =
    'm-0 mt-auto max-h-[92dvh] w-full max-w-full overflow-y-auto rounded-t-2xl border border-line bg-panel p-5 text-ink shadow-lg backdrop:bg-black/40 min-[431px]:mt-0 min-[431px]:mr-0 min-[431px]:ml-auto min-[431px]:h-dvh min-[431px]:max-h-dvh min-[431px]:w-[min(28rem,100vw)] min-[431px]:rounded-none min-[431px]:border-y-0 min-[431px]:border-r-0';

export const fieldClass =
    'min-h-11 w-full rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

export const KIT_TAKEN = 'Já existe um Agent com este visual.';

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

/** The root the server receives: a folder of the `DeviceGrant` plus an optional subfolder. */
export function joinRoot(folder: string, subfolder: string): string {
    const sub = subfolder.trim().replace(/^\/+|\/+$/g, '');

    return sub === '' ? folder : `${folder.replace(/\/+$/, '')}/${sub}`;
}

export function RootPicker({
    folders,
    folder,
    subfolder,
    onFolder,
    onSubfolder,
    error,
}: {
    folders: string[];
    folder: string;
    subfolder: string;
    onFolder: (folder: string) => void;
    onSubfolder: (subfolder: string) => void;
    error: string | undefined;
}) {
    return (
        <fieldset className="flex flex-col gap-2">
            <legend className="pb-1 text-sm font-medium">Raiz</legend>
            <select
                aria-label="Pasta do DeviceGrant"
                value={folder}
                onChange={(event) => onFolder(event.target.value)}
                className={`${fieldClass} font-mono`}
            >
                {folders.map((option) => (
                    <option key={option} value={option}>
                        {option}
                    </option>
                ))}
            </select>
            <input
                aria-label="Subpasta (opcional)"
                placeholder="subpasta (opcional)"
                value={subfolder}
                onChange={(event) => onSubfolder(event.target.value)}
                className={`${fieldClass} font-mono`}
            />
            <Problem text={error} />
        </fieldset>
    );
}
